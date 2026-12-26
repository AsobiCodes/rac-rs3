//! The Win32 event loop owns the HWND and the CPU loading card. All GPU
//! construction, lazy pipeline requests and presentation stay on one render
//! thread. A cold driver cannot hold the event loop or its close handler.
use super::*;
use rac_engine::viewer::{compile_card::Card,compile_progress as progress};
use std::sync::{atomic::{AtomicBool,AtomicUsize},mpsc::{channel,Sender}};
use std::time::{Duration,Instant};

#[path="gone.rs"]
mod gone;

enum Event { Window(WindowEvent), Device(DeviceEvent), Frame }
impl Event {
    fn motion(&self)->bool {
        matches!(self, Self::Device(DeviceEvent::MouseMotion{..}) |
            Self::Window(WindowEvent::CursorMoved{..}))
    }
}
#[derive(Default)]
struct Signal {
	queued:AtomicBool,
	frames:AtomicUsize,
    motions:AtomicUsize,
}
struct Host {
    surface_requests:Option<std::sync::mpsc::Receiver<Box<dyn FnOnce()+Send>>>,
	exit:rac_engine::viewer::worker_exit::Exit,
	app:Option<Box<App>>,
	shared:Arc<Shared>,
	gs:Arc<GsPipe>,
	window:Option<Arc<Window>>,
	card:Option<Card>,
	tx:Option<Sender<Event>>,
	signal:Arc<Signal>,
	worker:Option<std::thread::JoinHandle<()>>,
	hidden:bool,
	closing:Option<Instant>,
	last:Instant,
	frames:usize,
	retry:Instant,
	/// The graphics card is gone (gone.rs), and the player was told.
	lost:Option<gone::Lost>,
	told:bool,
}

impl Host {
	fn send(&self,event:Event) {
        let Some(tx)=&self.tx else{return;};
        let motion=event.motion();
        if motion && self.signal.motions.fetch_update(Ordering::Relaxed,Ordering::Relaxed,
            |n|(n<256).then_some(n+1)).is_err(){
            static WARN:std::sync::Once=std::sync::Once::new();
            WARN.call_once(||eprintln!("rac3: render queue full, discarding excess mouse motion"));
            return;
        }
        if tx.send(event).is_err() && motion {self.signal.motions.fetch_sub(1,Ordering::Relaxed);}
	}
	fn frame(&self) {
		if self.lost.is_some() {return}
		if self.tx.is_some() && !self.signal.queued.swap(true,Ordering::AcqRel) { self.send(Event::Frame); }
	}
	fn close(&mut self) {
		if self.closing.is_some() {return}
		crate::movie::abort();
		self.shared.quit_req.store(true,Ordering::Relaxed);
		self.closing=Some(Instant::now());
		// [P88] The window goes at once; the program ends within seconds whatever hangs (closing.rs).
		if let Some(w)=&self.window {w.set_visible(false);}
		let over=self.shared.clone();
		rac_engine::closing::begin(move||over.over.load(Ordering::Acquire) && !crate::states::saving());
		progress::closing(false);
	}
	fn finish(&mut self,el:&ActiveEventLoop) {
		self.tx=None;
		self.card=None;
		progress::closing(false);
		if self.worker.is_some() && !self.exit.drain(el,crate::quit::HOST_WAIT) {return;}
		if self.closing.is_some() {rac_engine::quit::quit_app(||el.exit());}
		else {el.exit();}
	}
	fn tick(&mut self,el:&ActiveEventLoop) {
        if let Some(rx)=&self.surface_requests {
            for request in rx.try_iter() {request();}
        }
		if self.exit.pending() {self.finish(el);return;}
		if self.lost(el) {return;}
		if rac_engine::quit::take() { self.close(); }
		let over=self.shared.over.load(Ordering::Relaxed);
		if let Some(since)=self.closing {
			if crate::quit::host_done(over,since.elapsed()) {
				self.shared.quit.store(true,Ordering::Relaxed);
				self.finish(el);
				return;
			}
		} else if over || self.shared.quit.load(Ordering::Relaxed) || self.gs.dead.load(Ordering::Relaxed) && !rac_engine::serve::on() // the test server gives each save a pipe of its own
			|| self.worker.as_ref().is_some_and(|h|h.is_finished()) {
			self.finish(el);
			return;
		}
		let Some(win)=self.window.as_ref() else { return };
        self.shared.first_world.minimized.store(!self.hidden && win.is_minimized()==Some(true),Ordering::Relaxed);
		let now=Instant::now();
		let frames=self.signal.frames.load(Ordering::Acquire);
		if frames!=self.frames {self.frames=frames;self.last=now;self.card=None;}
		let (done,total)=progress::counts();
		static CARD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let world = *CARD.get_or_init(|| std::env::var("RAC_R8_CARD").is_ok_and(|v| v == "1"))
            && frames != 0 && (self.shared.arriving.load(Ordering::Acquire)
                || self.shared.first_world.waiting(self.shared.field.load(Ordering::Relaxed)));
        // World arrivals are independent of shader preparation. After
        // startup the responsive host must never re-open the shader card.
        let preparing = !rac_engine::viewer::registry::ready();
        let legacy = !rac_engine::viewer::registry::enabled() && done < total;
        let waiting=frames==0 || preparing || ((world || legacy) && self.last.elapsed()>Duration::from_millis(600));
		if !self.hidden && waiting && win.is_minimized()!=Some(true) {
			if self.card.is_none() { self.card=Card::new(win,rac_engine::viewer::registry::enabled() && crate::modern2_style::style().modern()); }
			if let Some(card)=self.card.as_mut() {card.paint_stage(win, world);}
		}
		if now>=self.retry {
			self.retry=now+Duration::from_millis(120);
			if win.is_minimized()!=Some(true) {self.frame();}
		}
		el.set_control_flow(ControlFlow::WaitUntil(if waiting {now+Duration::from_millis(45)}else{self.retry}));
	}
}
impl ApplicationHandler for Host {
	fn resumed(&mut self,el:&ActiveEventLoop) {
		let Some(app)=self.app.take() else {self.frame();return};
		progress::start();
		let win=app.open_window(el,self.hidden);
		if !self.hidden {
			self.card=Card::new(&win,rac_engine::viewer::registry::enabled() && crate::modern2_style::style().modern());
			win.set_visible(true);
			if let Some(card)=self.card.as_mut(){card.paint(&win);}
		}
		let (send,recv)=channel();
        self.surface_requests=Some(recv);
        let build=Gpu::begin_loading(win.clone(),send);
		self.window=Some(win.clone());
		let (tx,rx)=channel();
		self.tx=Some(tx);
		let signal=self.signal.clone();
		let wake=self.exit.notify();
		let outer=self.shared.clone(); // the test server's own; else the same as app.shared
		self.worker=std::thread::Builder::new().name("studio-render".into()).stack_size(24<<20).spawn(move || {
			// Reverse local drop order keeps the wake after App, including its
			// renderer, presentation queues, upscaler and surface.
			let _wake=wake;
			let mut app=app;
			let gpu=build();
			if app.shared.quit.load(Ordering::Relaxed) {return}
			assert!(rac_engine::viewer::registry::ready(), "renderer published before shader preparation completed");
			app.attach(gpu);
			crate::serve::READY.store(true,Ordering::Release);
            let attached = rac_engine::viewer::registry::enabled().then(Instant::now);
            let _render_pool=rac_engine::viewer::bgpool::render_workers();
			while let Ok(event)=rx.recv() {
                if event.motion(){signal.motions.fetch_sub(1,Ordering::Relaxed);}
				if app.shared.quit.load(Ordering::Relaxed) || app.shared.over.load(Ordering::Relaxed) {if !rac_engine::serve::on() || outer.quit.load(Ordering::Relaxed) {break}}
				match event {
					Event::Frame=>{
						signal.queued.store(false,Ordering::Release);
                        let prior = attached.filter(|_| signal.frames.load(Ordering::Acquire) == 0)
                            .map(|start| (start, app.gpu.as_ref().unwrap().settled_presents()));
                        app.paint();
                        if prior.is_none_or(|(start, n)| {
                            let g = app.gpu.as_ref().unwrap();
                            let content = app.field != 0 || rac_engine::level_gate::shown() || g.movie.active || app.world_on
                                || app.shared.arriving.load(Ordering::Acquire)
                                || start.elapsed() >= Duration::from_secs(3);
                            content && g.settled_presents() != n
                        }) {
                            signal.frames.fetch_add(1,Ordering::Release);
                        }
					}
					Event::Window(e)=>if !app.pause.blocks_press(&e) {app.dispatch(None,e)},
					Event::Device(e)=>app.device_input(e),
				}
			}
			// [P88] Never taken apart: the process ends right after (closing.rs), and here the driver can hang.
			std::mem::forget(app);
        }).map_err(|e|eprintln!("rac3: could not start renderer ({e}), closing normally")).ok();
        if self.worker.is_none(){self.close();return;}
		self.frame();
	}
	fn window_event(&mut self,_:&ActiveEventLoop,_:WindowId,mut e:WindowEvent) {
		rac_engine::display_res::window_event(&mut e);
		match e {
			WindowEvent::CloseRequested=>self.close(),
			WindowEvent::RedrawRequested=>self.frame(),
			WindowEvent::Focused(_) | WindowEvent::Resized(_) | WindowEvent::Occluded(_)=>self.send(Event::Window(e)),
			_ if self.frames!=0 && self.closing.is_none()=>self.send(Event::Window(e)),
			_=>{}
		}
	}
	fn device_event(&mut self,_:&ActiveEventLoop,_:DeviceId,e:DeviceEvent) {
		if self.frames!=0 && self.closing.is_none() && matches!(e,DeviceEvent::MouseMotion{..}) {self.send(Event::Device(e));}
	}
	fn about_to_wait(&mut self,el:&ActiveEventLoop){self.tick(el);}
}

pub(super) fn run(el:EventLoop<()>,app:App)->Result<(),String> {
	let mut host=Host{surface_requests:None,exit:rac_engine::viewer::worker_exit::Exit::new(el.create_proxy()),hidden:app.hidden,gs:app.gs.clone(),shared:app.shared.clone(),app:Some(Box::new(app)),
		window:None,card:None,tx:None,signal:Arc::default(),worker:None,closing:None,last:Instant::now(),frames:0,retry:Instant::now(),lost:None,told:false};
	rac_engine::viewer::gpu_lost::host_tells();
	let mut r=el.run_app(&mut host).map_err(|e|e.to_string());
	host.tx=None;
	host.card=None;
	progress::closing(true);
	if let Some(worker)=host.worker.take().filter(|w|host.exit.ready() || w.is_finished()) {
		// Not passed on: the game thread and a save being written end in order (lib.rs `run`), then the program with this error.
		if worker.join().is_err() && !host.told {r=Err("the render thread ended with an error (above)".into());}
	}
	r
}
