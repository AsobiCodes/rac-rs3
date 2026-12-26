//! The finer picture for a GS of its own that never draws in main memory (gsfull/beside.rs): at the player's fineness, 1x too.
use super::draw::Fine;
use super::glue::{BEHIND, Made, WINDOW, shared};
use super::{FinePic, Shown, choice};
use crate::gsfull::gs::Gs;
use std::time::Duration;

/// The pipelines, kept as long as this is.
#[derive(Clone)]
pub struct Warm {
	dev: wgpu::Device,
	q: wgpu::Queue,
	kit: Made,
}

impl Warm {
	/// Begins to make them at the first call (`slot` empty); Some once they are there.
	pub fn ready(slot: &mut Option<Warm>) -> Option<Warm> {
		if crate::viewer::gpu_lost::gone().is_some() {
			return None;
		}
		let (dev, q) = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
		if slot.as_ref().is_none_or(|w| w.dev != dev) {
			*slot = Some(Warm { kit: shared(&dev), dev, q });
		}
		slot.clone().filter(|w| w.kit.lock().unwrap_or_else(|e| e.into_inner()).is_some())
	}
}

pub struct Beside {
	fine: Fine,
	warm: Warm,
	asked: u32,
	sent: std::collections::VecDeque<wgpu::SubmissionIndex>,
}

/// A field's stream on its way to the card's thread and back.
pub type Work = Box<super::stream::Stream>;

impl Beside {
	/// `mem`: `g`'s local memory. From here on `g` writes its draws down and draws nothing.
	pub fn new(warm: &Warm, g: &mut Gs, mem: Vec<u8>) -> Option<Beside> {
		let kit = warm.kit.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
		let asked = choice::scale().max(1);
		g.fine_stream(true, true);
		eprintln!("ps2 fine: a picture beside ours, x{asked}");
		Some(Beside { fine: Fine::new(warm.dev.clone(), warm.q.clone(), kit, mem, choice::fit(asked)), warm: warm.clone(), asked, sent: Default::default() })
	}

	/// One field's stream drawn; `shown`: the buffer to hand out. None: begin anew (another fineness, the card is gone).
	pub fn field(&mut self, s: &Work, shown: Option<Shown>) -> Option<Option<FinePic>> {
		if choice::scale().max(1) != self.asked || crate::viewer::gpu_lost::gone().is_some() {
			return None;
		}
		let (pic, cmd) = self.fine.field(s, shown);
		let at = {
			let _lock = crate::gscap::gpu_submit_lock();
			self.warm.q.submit(cmd)
		};
		self.sent.push_back(at);
		while self.sent.len() > BEHIND {
			let at = self.sent.pop_front();
			let _ = crate::viewer::gpu_lost::poll(&self.warm.dev, wgpu::PollType::Wait { submission_index: at, timeout: Some(Duration::from_secs(1)) });
		}
		Some(pic)
	}
}
