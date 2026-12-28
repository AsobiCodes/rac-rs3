//! A late, byte-for-byte window copy for the ordinary wgpu mailbox.
//! The existing presenter is the sole acquirer. The optional second
//! submission copies only the final image. Reuse the same private target
//! only after the previous target's copy is already ordered on the queue.
use super::{Acquired, FrameImage, Present, Screen};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}, mpsc};
use wgpu::{CurrentSurfaceTexture as Current, SurfaceTexture, TextureUsages as Use};

#[derive(Default)]
pub(super) struct Target {
    pub(super) after:bool,
    pub(super) allow_after:bool,
    image: Option<Arc<wgpu::Texture>>,
    spare: Option<Arc<wgpu::Texture>>,
    outdated: Arc<AtomicBool>,
}

enum Request {
    Early(mpsc::Receiver<Current>),
    After(Arc<wgpu::Surface<'static>>),
}

pub(crate) struct Buffered {
    pub(super) image: Arc<wgpu::Texture>,
    device: wgpu::Device,
    request: Mutex<Option<Request>>,
    actual: Mutex<Option<SurfaceTexture>>,
    outdated: Arc<AtomicBool>,
}

impl Screen {
    // At most the previously submitted frame can own a target. A frame
    // dropped before submit releases its reference too. Never record over
    // a texture still awaiting a copy, even after an interrupted frame.
    pub(in crate::viewer) fn pair_window(&self, config:&wgpu::SurfaceConfiguration, win:(u32,u32))->bool {
        #[cfg(windows)]
        if self.native.is_some() || self.sl().is_some() {return false;}
        if !self.target.after || self.ready.is_some() || !matches!(self.kind,Present::Wgpu(_))
            || crate::devtune::f32("window_pair",0.)<=0.5
            || crate::devtune::f32("window_release",0.)<=0.5
            || config.present_mode!=wgpu::PresentMode::Mailbox || config.desired_maximum_frame_latency!=1
            || !config.usage.contains(Use::COPY_DST) || win.0==0 || win.1==0 {return false;}
        let free=|t:&Option<Arc<wgpu::Texture>>| t.as_ref().is_none_or(|v|Arc::strong_count(v)==1);
        [&self.target.image,&self.target.spare].iter().all(|t|t.as_ref().is_none_or(|v|
            (v.width(),v.height())==win && v.format()==config.format))
            && (free(&self.target.image)||free(&self.target.spare))
    }

    pub(crate) fn window_image(&mut self, device: &wgpu::Device, config: &wgpu::SurfaceConfiguration,
        win: (u32, u32), late: bool) -> Acquired {
        if self.target.outdated.load(Ordering::Acquire) {
            self.cancel_early();
            return Acquired::Outdated;
        }
        // On startup the surface may have been configured before Screen.
        self.target.allow_after=config.usage.contains(Use::COPY_DST)
            && config.present_mode==wgpu::PresentMode::Mailbox && config.desired_maximum_frame_latency==1;
        let after=self.target.after && self.target.allow_after;
        let mode = if after {2.} else {crate::devtune::f32("window_copy", 0.)};
        if !late || mode < 0.5 || !config.usage.contains(Use::COPY_DST)
            || config.present_mode != wgpu::PresentMode::Mailbox || !matches!(self.kind, Present::Wgpu(_))
            || (!after && self.ready.is_none()) || win.0 == 0 || win.1 == 0
        { return self.acquire(); }
        // No extra copy on frames where the real image is available.
        if mode < 1.5 {
            match self.ready.as_ref().unwrap().try_recv() {
                Ok(image) => {
                    self.ready.take();
                    return match image {
                        Current::Success(f) | Current::Suboptimal(f) => Acquired::Frame(FrameImage::Surface(f)),
                        Current::Outdated | Current::Lost => Acquired::Outdated,
                        _ => Acquired::Skip,
                    };
                }
                Err(mpsc::TryRecvError::Disconnected) => return self.acquire(),
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        let size = wgpu::Extent3d { width: win.0, height: win.1, depth_or_array_layers: 1 };
        if after && late && self.pair_window(config,win)
            && self.target.image.as_ref().is_some_and(|v|Arc::strong_count(v)>1) {
            std::mem::swap(&mut self.target.image,&mut self.target.spare);
        }
        let image = self.target.image.get_or_insert_with(|| {
            eprintln!("present: late window copy {} x {} after={after}", size.width, size.height);
            Arc::new(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("window copy"), size, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format: config.format,
                usage: Use::RENDER_ATTACHMENT | Use::COPY_SRC | Use::COPY_DST,
                view_formats: &config.view_formats,
            }))
        });
        if image.size() != size || image.format() != config.format { return self.acquire(); }
        let request=if after {
            self.target.after=false;
            let Present::Wgpu(surface)=&self.kind else{unreachable!()};
            Request::After(surface.clone())
        } else {
            Request::Early(self.ready.take().unwrap())
        };
        Acquired::Frame(FrameImage::Buffered(Box::new(Buffered {
            image: image.clone(), device: device.clone(), request: Mutex::new(Some(request)),
            actual: Mutex::new(None), outdated: self.target.outdated.clone(),
        })))
    }
}

impl Buffered {
    // Capture on the render thread can reach this before the worker
    // completes its acquire. In either case the request precedes the job.
    pub(super) fn submit(&self, q: &wgpu::Queue, cmds: Vec<wgpu::CommandBuffer>) {
        self.finish_copy(q, cmds, false);
    }

    fn finish_copy(&self, q:&wgpu::Queue, mut cmds:Vec<wgpu::CommandBuffer>, sent:bool) {
        let request = self.request.lock().unwrap().take().expect("one submit per window image");
        let image=match request {
            Request::Early(rx)=>rx.recv(),
            Request::After(surface)=>{
                // These commands refer only to our private target. In
                // release mode the presenter submitted them before opening
                // the write gate. Either way, only the surface copy is left.
                if !sent {q.submit(std::mem::take(&mut cmds));}
                // This host wait is nested inside V on the buffered path.
                // Keep it separate from queue submission in the CSV.
                let start=std::time::Instant::now();
                let result=surface.get_current_texture();
                crate::viewer::framecsv::present_step('I',start,start.elapsed().as_secs_f32()*1000.);
                Ok(result)
            }
        };
        match image {
            Ok(Current::Success(f) | Current::Suboptimal(f))
                if f.texture.size() == self.image.size() && f.texture.format() == self.image.format() => {
                let mut enc = self.device.create_command_encoder(&Default::default());
                enc.copy_texture_to_texture(self.image.as_image_copy(), f.texture.as_image_copy(), self.image.size());
                cmds.push(enc.finish());
                *self.actual.lock().unwrap() = Some(f);
            }
            Ok(Current::Lost | Current::Outdated | Current::Success(_) | Current::Suboptimal(_)) | Err(_) => {
                self.outdated.store(true, Ordering::Release);
            }
            _ => (),
        }
        // A lost image must never discard the unsubmitted world work.
        if !cmds.is_empty(){q.submit(cmds);}
    }

    pub(super) fn take(&mut self) -> Option<SurfaceTexture> {
        self.actual.get_mut().unwrap().take()
    }
}

impl Drop for Buffered {
    fn drop(&mut self) {
        // A size disagreement or other early return may discard an
        // unsubmitted target immediately before a surface reconfigure.
        if let Some(Request::Early(rx)) = self.request.get_mut().unwrap().take() { drop(rx.recv()); }
    }
}

impl FrameImage {
    pub(in crate::viewer) fn separate_copy(&self) -> bool {
        matches!(self, Self::Buffered(b) if crate::devtune::f32("window_release", 0.) > 0.5
            && matches!(b.request.lock().unwrap().as_ref(),Some(Request::After(_))))
    }

    pub(in crate::viewer) fn complete_copy(&self, q:&wgpu::Queue) {
        let Self::Buffered(b)=self else { unreachable!() };
        b.finish_copy(q, Vec::new(), true);
    }

    /// A failed acquire has no present call and cannot count as a frame.
    pub(crate) fn submitted(self) -> Option<Self> {
        match self {
            FrameImage::Buffered(mut b) => b.take().map(FrameImage::Surface),
            frame => Some(frame),
        }
    }
}
