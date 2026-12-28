//! For a live upscaled frame, the first consumer of the window view is
//! the post pass. Record the world and particles while the existing one
//! outstanding acquisition is in progress. Do not add a frame to the queue.
use super::*;
use crate::viewer::{fgen::present::FrameImage, presenter::Cuts};

impl Gpu {
    pub(super) fn pre_window_scene(&self) -> Option<wgpu::TextureView> {
        if crate::devtune::f32("late_window",0.)<=0.5 || !self.upscale.slot_on()
            || self.abox_on() || self.rscale.scaled() || crate::splitview::active()
            || self.screen.fg_wants() || self.post.scene().is_none()
            || crate::devtune::f32("body_ready",0.)>0.5
            || std::env::var_os("RAC_E28_TAP").is_some()
            || std::env::var_os("RAC_GPU_PASSES").is_some()
            || super::sample_probe::active()
        {return None;}
        // Validate every size already known before recording. The acquired
        // image itself is checked normally before anyone can reference it.
        let size=|v:&wgpu::TextureView| (v.texture().width(),v.texture().height());
        let plan=super::super::frame_sizes::Sizes {
            frame:self.real_size(),real:self.real_size(),config:(self.config.width,self.config.height),
            msaa:size(&self.msaa),depth:size(&self.depth),win:self.win_size(),
            view:self.real_size(),slot:self.upscale.slot_sizes(),
        };
        if super::super::frame_sizes::disagree(&plan).is_some() {return None;}
        self.upscale.scene_view().cloned()
    }

    pub(super) fn settle_head(&self, head:&mut Option<wgpu::CommandEncoder>) -> bool {
        let Some(enc)=head.take() else { return false; };
        self.queue.sync().submit(Some(enc.finish()));
        true
    }

    // The prefix contains no window image or external upscaler/overlay
    // hook. Preserve the order of every cut on a skipped frame as well,
    // including the BLAS, simulation and depth updates, before resizing.
    fn submit_prefix(&self, enc:&mut wgpu::CommandEncoder, cuts:&mut Cuts) -> bool {
        debug_assert!(!cuts.has_hook());
        let tail=std::mem::replace(enc,self.device.create_command_encoder(&Default::default()));
        std::mem::replace(cuts,Cuts::new()).submit(self.queue.sync(),tail.finish());
        true
    }

    pub(super) fn attach_window(&mut self, enc:&mut wgpu::CommandEncoder, cuts:&mut Cuts,
        frame:&mut Option<FrameImage>, target:&mut wgpu::TextureView) -> Option<()> {
        if crate::devtune::f32("window_send",0.)>0.5 && !cuts.has_hook() {
            // Complete the queue writes before any image-dependent work.
            let _span=super::profile::span("window_send");
            self.submit_prefix(enc,cuts);
        }
        let _span=super::profile::span("late_image");
        let image=self.take_window(true,true,|g|g.submit_prefix(enc,cuts))?;
        let view=image.texture().create_view(&Default::default());
        let checked=self.check_window(Some(image),view,|g|{g.submit_prefix(enc,cuts);})?;
        *frame=checked.0;
        *target=checked.1;
        Some(())
    }
}
