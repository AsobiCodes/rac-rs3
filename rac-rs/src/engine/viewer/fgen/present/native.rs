//! With the built-in generation-free Vulkan swapchain, move its exclusive
//! owner to the presenter to acquire behind the previous real present.
//! The mailbox has one request. Configuration and destruction drain it.
use super::{Acquired, Own, OwnSwap, Present, Screen};
use std::sync::mpsc::Receiver;

pub(super) struct Request(Option<Receiver<(Own,Acquired)>>);

impl Request {
    fn join(mut self) -> (Own,Acquired) {
        self.0.take().unwrap().recv().expect("Vulkan acquire worker stopped")
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(rx) = self.0.take() && let Ok((swap, image)) = rx.recv() {
            // An unpresented VkFrame returns its index to the owner.
            drop(image);
            drop(swap);
        }
    }
}

impl Screen {
    pub(super) fn ask_native(&mut self, owner: &crate::viewer::presenter::Presenter) {
        if self.native.is_some() || self.fg.is_some() || self.sl.is_some() ||
            !matches!(&self.kind, Present::Own(Own { swap: OwnSwap::Vk(_), no_area:false, .. })) ||
            super::super::mode() != super::super::Mode::Null ||
            crate::devtune::f32("window_native",0.) < 0.5 {
            return;
        }
        let Present::Own(mut swap) = std::mem::replace(&mut self.kind,Present::Gone) else { unreachable!() };
        let (tx,rx) = std::sync::mpsc::channel();
        self.native = Some(Request(Some(rx)));
        owner.acquire_native(Box::new(move || {
            let frame = swap.acquire();
            let _ = tx.send((swap,frame));
        }));
    }

    pub(super) fn resolve_native(&mut self) -> Option<Acquired> {
        let (swap, image) = self.native.take()?.join();
        self.kind = Present::Own(swap);
        Some(image)
    }
}
