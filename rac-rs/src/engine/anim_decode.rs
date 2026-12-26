//! A field owns all decoded streams. Only byte-validated skeletons survive one boundary.
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub enum FrameSource {
	Plain { at: usize, joints: usize },
	Compressed { seq: usize, word: u32, joints: usize },
}

pub struct Inputs<'a> {
	pub header: [u32; 4],
	pub skeleton: &'a [u8],
	pub bones: &'a [u8],
}

struct Saved<R> {
	header: [u32; 4],
	skeleton: Box<[u8]>,
	bones: Box<[u8]>,
	rig: Arc<R>,
}

impl<R> Saved<R> {
	fn matches(&self, src: &Inputs<'_>) -> bool {
		self.header == src.header && &*self.skeleton == src.skeleton && &*self.bones == src.bones
	}
}

pub struct History<R>(HashMap<u32, Saved<R>>);
impl<R> Default for History<R> {
	fn default() -> Self {
		Self(HashMap::new())
	}
}

pub struct FieldDecode<'a, R, F> {
	pub ram: &'a [u8],
	previous: History<R>,
	current: History<R>,
	transient: HashMap<u32, Arc<R>>,
	frames: HashMap<FrameSource, Arc<F>>,
	bytes: usize,
}

impl<'a, R, F> FieldDecode<'a, R, F> {
	pub fn new(ram: &'a [u8], previous: History<R>) -> Self {
		Self {
			ram,
			previous,
			current: History::default(),
			transient: HashMap::new(),
			frames: HashMap::new(),
			bytes: 0,
		}
	}

	pub fn finish(self) -> History<R> {
		self.current
	}

	pub fn rig<E>(
		&mut self,
		class: u32,
		inputs: fn(&[u8], u32) -> Option<Inputs<'_>>,
		decode: fn(&[u8], u32) -> Result<R, E>,
	) -> Result<Arc<R>, E> {
		if let Some(s) = self.current.0.get(&class) {
			return Ok(s.rig.clone());
		}
		if let Some(r) = self.transient.get(&class) {
			return Ok(r.clone());
		}
		if let Some(src) = inputs(self.ram, class) {
			let cost = src.skeleton.len() + src.bones.len() + 16;
			if cost <= 2 * 1024 * 1024 - self.bytes {
				let entry = match self.previous.0.remove(&class) {
					Some(old) if old.matches(&src) => old,
					_ => {
						let rig = Arc::new(decode(self.ram, class)?);
						Saved {
							rig,
							header: src.header,
							skeleton: src.skeleton.into(),
							bones: src.bones.into(),
						}
					}
				};
				self.bytes += cost;
				let found = entry.rig.clone();
				self.current.0.insert(class, entry);
				return Ok(found);
			}
		}
		let r = Arc::new(decode(self.ram, class)?);
		self.transient.insert(class, r.clone());
		Ok(r)
	}

	pub fn frame<E>(&mut self, key: FrameSource, decode: fn(&[u8], FrameSource) -> Result<F, E>) -> Result<Arc<F>, E> {
		if let Some(f) = self.frames.get(&key) {
			return Ok(f.clone());
		}
		let f = Arc::new(decode(self.ram, key)?);
		self.frames.insert(key, f.clone());
		Ok(f)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn one_actor_in_place_edits() {
		let mut ram = [0; 80];
		let mut history = History::default();
		let mut prior = Arc::new(Vec::new());
		for (byte, hit) in [(None, false), (Some(78), false), (Some(4), false), (None, true)] {
			if let Some(i) = byte {
				ram[i] = 1;
			}
			let mut field = FieldDecode::<_, ()>::new(&ram, history);
			let mut get = || {
				field
					.rig(
						1,
						|r, _| {
							Some(Inputs {
								header: [1, 0, 64, 1],
								skeleton: &r[..64],
								bones: &r[64..],
							})
						},
						|r, _| Ok::<_, ()>(r.to_vec()),
					)
					.unwrap()
			};
			let now = get();
			assert_eq!(Arc::ptr_eq(&prior, &now), hit);
			assert!(Arc::ptr_eq(&get(), &now));
			assert_eq!(now.as_slice(), &ram);
			prior = now;
			history = field.finish();
		}
	}

	#[test]
	fn separate_streams_and_failure() {
		let mut f = FieldDecode::<(), u32>::new(&[], History::default());
		let a = FrameSource::Compressed {
			seq: 1,
			word: 0xf0000010,
			joints: 3,
		};
		let b = FrameSource::Compressed {
			seq: 2,
			word: 0xf0000010,
			joints: 3,
		};
		assert!(f.frame(a, |_, _| Err(())).is_err());
		let x = f.frame(a, |_, _| Ok::<_, ()>(1)).unwrap();
		assert!(Arc::ptr_eq(&x, &f.frame(a, |_, _| Err(())).unwrap()));
		assert!(!Arc::ptr_eq(&x, &f.frame(b, |_, _| Ok::<_, ()>(1)).unwrap()));
	}
}
