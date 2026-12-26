//! F1's picture in two threads: while the console's GS thread still reads a field, what it has read so far is already being turned into draws
//! here, so a field costs the longer of the two and not their sum. The picture is the same and comes in the same field: the GS thread
//! waits for the rest at the field's end. `Fine` lives here only from `begin` to `end`, everything else finds it where it was.
use super::draw::Fine;
use super::stream::Stream;
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Msg {
	Begin(Box<Fine>, usize),
	Part(Box<Stream>),
	End,
}

/// What the GS thread keeps to hand parts over (gsfull/gs_fine.rs).
pub struct Tap {
	tx: Sender<Msg>,
	spare: Vec<Box<Stream>>,
	/// Ops handed over in this field.
	ops: usize,
}

/// Prims worth a part of their own.
const PART: usize = 1500;

impl Tap {
	/// The stream so far goes over when it is worth it.
	pub fn pump(&mut self, s: &mut Box<Stream>) {
		if s.prims.len() < PART {
			return;
		}
		let next = self.spare.pop().unwrap_or_else(|| Box::new(Stream { fresh: true, ..Default::default() }));
		self.ops += s.ops.len();
		let _ = self.tx.send(Msg::Part(std::mem::replace(s, next)));
	}
}

pub(super) struct Side {
	tx: Sender<Msg>,
	back: Receiver<(Box<Fine>, Vec<Box<Stream>>)>,
	spare: Vec<Box<Stream>>,
	/// The ops of the field before: room for this one's parameters is made after them.
	ops: usize,
}

impl Side {
	pub fn new() -> Option<Side> {
		let (tx, rx) = channel::<Msg>();
		let (btx, back) = channel();
		std::thread::Builder::new().name("ps2-fine-side".into()).stack_size(16 << 20).spawn(move || {
			let (mut fine, mut used) = (None, Vec::new());
			while let Ok(m) = rx.recv() {
				match m {
					Msg::Begin(mut f, ops) => {
						f.begin(ops);
						fine = Some(f);
					}
					Msg::Part(mut s) => {
						if let Some(f) = fine.as_mut() {
							f.part(&s);
						}
						s.clear();
						used.push(s);
					}
					Msg::End => {
						let Some(f) = fine.take() else { return };
						if btx.send((f, std::mem::take(&mut used))).is_err() {
							return;
						}
					}
				}
			}
		}).ok()?;
		Some(Side { tx, back, spare: Vec::new(), ops: 0 })
	}

	/// The field begins: what the GS thread needs to hand parts over; the fine picture is here until `end`.
	pub fn begin(&mut self, f: Fine) -> Tap {
		let _ = self.tx.send(Msg::Begin(Box::new(f), self.ops * 2 + 2048));
		Tap { tx: self.tx.clone(), spare: std::mem::take(&mut self.spare), ops: 0 }
	}

	/// The last part; gives the fine picture back when all is drawn up. None: the thread is gone.
	pub fn end(&mut self, tap: Tap, rest: Box<Stream>) -> Option<Fine> {
		self.ops = tap.ops + rest.ops.len();
		self.tx.send(Msg::Part(rest)).ok()?;
		self.tx.send(Msg::End).ok()?;
		drop(tap.tx);
		let (f, used) = self.back.recv().ok()?;
		(self.spare, _) = (used, tap.spare);
		self.spare.truncate(24);
		Some(*f)
	}
}
