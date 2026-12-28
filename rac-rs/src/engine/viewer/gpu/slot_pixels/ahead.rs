//! Only a live render owner can offer replacement pixels. Never enqueue the
//! initial scene, private snapshots or a borrowed pointer to mutable storage.
use super::{Arc, LEVELS, Texture, cold, pixels};
use std::cell::RefCell;
use std::sync::{OnceLock, Weak, mpsc};

const MIN: usize = 256 * 256;
const MAX: usize = 1024 * 2048;
const PER_FRAME: usize = 2 * MAX;
type Job = (pixels::Epoch, Weak<Texture>);
static LINE: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
#[derive(Default)]
struct Budget {
	at: pixels::Epoch,
	room: usize,
	tickets: bool,
	sent: Vec<Weak<Texture>>,
}
thread_local! {
	static ROOM: RefCell<Option<Budget>> = const { RefCell::new(None) };
}

// Invoked at the end of the body frame, including frames with no new slots.
pub(in crate::viewer::gpu) fn next_frame() {
	let on = pixels::local() && crate::devtune::f32("slot_ahead", 0.) > 0.5 && super::enabled() && super::fast();
	ROOM.with_borrow_mut(|slot| {
		if !on { *slot = None; return; }
		let budget = slot.get_or_insert_with(Budget::default);
		budget.sent.clear();
		budget.at = pixels::epoch();
		budget.room = PER_FRAME;
		budget.tickets = crate::devtune::f32("slot_ticket", 0.) > 0.5;
	});
	if on {
		LINE.get_or_init(|| {
			let (tx, rx) = mpsc::sync_channel::<Job>(4);
			std::thread::Builder::new().name("slot-ahead".into()).stack_size(1 << 20).spawn(move || {
				crate::hot::idle();
				for (at, image) in rx {
					if at != pixels::epoch() { continue; }
					let Some(t) = image.upgrade() else { continue };
					let _ = pixels::attempt(|| {
						#[cfg(feature = "scene-winner")]
						if t.rgba.len() > MAX {
							// Large one-off pages must not displace the ordinary
							// slot store or copy a whole source just to pin it.
							let parts = cold::Parts::default();
							parts.speculate(at, &t);
							if let Some(base) = parts.ready() {
								crate::viewer::studio::winner::pages::early::flight::prepare(at, &t, base);
							}
							return;
						}
						// Store checks every byte and only reserves empty cells.
						// No pixel work or Rayon joins inside its pending section.
						let item = LEVELS.get(at, t.w, t.h, &t.rgba, || cold::reserve(&t));
						item.value.speculate(at, &t);
						#[cfg(feature = "scene-winner")]
						if crate::devtune::f32("page_flight", 0.) > 0.5 && let Some(base) = item.value.ready() {
							crate::viewer::studio::winner::pages::early::flight::prepare(at, &t, base);
						}
					});
				}
			}).ok().map(|_| tx)
		});
	}
}

pub(in crate::viewer::gpu) fn offer(t: &Arc<Texture>) {
	let n = t.rgba.len();
	if n < MIN || t.w.checked_mul(t.h) != Some(n) { return; }
	if n > MAX || t.rgba.capacity() > MAX {
		// At most one large square in the same per-frame budget.
		if !cfg!(feature = "scene-winner") || n <= MAX || t.w != t.h || t.rgba.capacity() > PER_FRAME
			|| !(crate::devtune::f32("page_flight", 0.) > 0.5) { return; }
	}
	let Some(Some(tx)) = LINE.get() else { return };
	ROOM.with_borrow_mut(|slot| {
		let Some(budget) = slot else { return };
		if n > budget.room || budget.at != pixels::epoch() { return; }
		let image = Arc::downgrade(t);
		if !budget.tickets {
			budget.room -= n;
			let _ = tx.try_send((budget.at, image));
			return;
		}
		// A weak ticket prevents address reuse without retaining pixel storage.
		// No more than PER_FRAME / MIN distinct images can pass this gate.
		if budget.sent.iter().any(|old| old.ptr_eq(&image)) { return; }
		if tx.try_send((budget.at, image.clone())).is_ok() {
			budget.room -= n;
			budget.sent.push(image);
		}
	});
}
