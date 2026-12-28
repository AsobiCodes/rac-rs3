//! Only live slots retain their input Arcs. A token describes local vertices, never placement.
use super::{PoseKey, PoseTokens, Posed, profile, studio::trace::Trace};
mod large;
pub mod lean;
pub mod rays;
mod schedule;
use rac_formats::mobies::MobyClass;
use std::collections::HashMap;
use std::sync::{
	Arc,
	atomic::{AtomicU64, Ordering},
};

pub fn new_token() -> u64 {
	static NEXT: AtomicU64 = AtomicU64::new(1);
	NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
		.unwrap_or(0)
}

#[derive(Clone, Default, Debug)]
pub struct SlotTokens(Vec<u64>);
impl SlotTokens {
	pub fn invalidate(&mut self, slot: usize) {
		if let Some(t) = self.0.get_mut(slot) {
			*t = 0;
		}
	}
	fn set(&mut self, slot: usize, token: u64) {
		if self.0.len() <= slot {
			self.0.resize(slot + 1, 0);
		}
		self.0[slot] = token;
	}
}
impl PoseTokens for SlotTokens {
	fn of(&self, in_fx: bool, slot: usize, _: &dyn Fn() -> PoseKey) -> u64 {
		if in_fx { self.0.get(slot).copied().unwrap_or(0) } else { 0 }
	}
}

type Palette = Arc<Vec<[f32; 12]>>;
pub type Job = (usize, Arc<MobyClass>, Palette);
type Form = Option<Arc<lean::Form>>;
type Shell = Option<(Arc<lean::Form>, Arc<lean::Shell>)>;
type Done = (Arc<Posed>, Shell);
#[derive(Clone)]
struct Kept {
	class: Arc<MobyClass>,
	mats: Palette,
	posed: Arc<Posed>,
	token: u64,
	/// Bent in full on the card, here only the corners (lean.rs).
	lean: Shell,
}

#[derive(Default)]
pub struct PoseSkins {
	kept: HashMap<usize, Kept>,
	next: HashMap<usize, Kept>,
	hits: Vec<(usize, Kept)>,
	unique: Vec<Job>,
	recycled: Vec<Option<Posed>>,
	// Moved from an exclusively owned previous shell for this evaluation only.
	shell_buffers: Vec<Option<Vec<[f32; 3]>>>,
	forms: Vec<Form>,
	aliases: Vec<(usize, usize)>,
	pointers: HashMap<(usize, usize), usize>,
	candidates: HashMap<(usize, usize), Vec<usize>>,
	// Empty, bounded candidate lists only. No class address or job index
	// is carried between evaluations.
	candidate_buffers: Vec<Vec<usize>>,
	// Drained before retention. No pose Arc survives in this container.
	done_buffer: Vec<Done>,
	storage: bool,
}

pub fn same_mats(a: &[[f32; 12]], b: &[[f32; 12]]) -> bool {
	a.len() == b.len() && bytemuck::cast_slice::<_, u8>(a) == bytemuck::cast_slice::<_, u8>(b)
}

impl PoseSkins {
	/// The slots of the last `fill` that the card bends: slot, class, joint rows, reach.
	pub fn lean(&self) -> impl Iterator<Item = (usize, Arc<MobyClass>, Palette, f32)> + '_ {
		self.kept.iter().filter_map(|(s, k)| Some((*s, k.class.clone(), k.mats.clone(), k.lean.as_ref()?.1.reach)))
	}
	/// The shell the rays get instead of slot `slot`'s whole body.
	pub fn shell(&self, slot: usize) -> Option<(&lean::Form, &[[f32; 3]])> {
		self.shell_owned(slot).map(|(f, pts)| (&**f, pts))
	}
	pub fn shell_owned(&self, slot: usize) -> Option<(&Arc<lean::Form>, &[[f32; 3]])> {
		self.kept.get(&slot)?.lean.as_ref().map(|(f, s)| (f, &s.pts[..]))
	}
	pub fn skin(&mut self, jobs: Vec<Job>, out: &mut HashMap<usize, Arc<Posed>>) -> SlotTokens {
		let mut tokens = SlotTokens::default();
		self.fill(jobs, out, &mut tokens);
		tokens
	}

	pub fn fill(&mut self, jobs: impl IntoIterator<Item = Job>, out: &mut HashMap<usize, Arc<Posed>>, tokens: &mut SlotTokens) {
		self.fill_for_scene(jobs, out, tokens, None);
	}

	pub fn fill_for_scene(&mut self, jobs: impl IntoIterator<Item = Job>,
		out: &mut HashMap<usize, Arc<Posed>>, tokens: &mut SlotTokens,
		trace: Option<&mut Trace>) -> bool {
		let prep = profile::span("pose_prep");
		out.clear();
		tokens.0.clear();
		self.prepare(jobs);
		let grouped = !self.unique.is_empty() && schedule::enabled();
		drop(prep);

		let buffer = self.storage.then(|| std::mem::take(&mut self.done_buffer));
		let eval = || schedule::evaluate(&self.unique, &self.forms, &mut self.recycled, &mut self.shell_buffers, grouped, buffer);
		let (done, cleared) = match trace {
			Some(trace) if !self.unique.is_empty() => trace.clear_beside(eval),
			_ => (eval(), false),
		};
		let _publish = profile::span("pose_publish");
		self.publish(done, out, tokens);
		cleared
	}

	fn prepare(&mut self, jobs: impl IntoIterator<Item = Job>) {
		let rows = schedule::row_mode();
		let storage = cfg!(all(target_arch = "x86_64", not(target_feature = "avx")))
			&& !rows && crate::devtune::f32("pose_storage", 0.) > 0.5
			&& crate::devtune::f32("pose_fast", 0.) > 0.5 && !schedule::enabled();
		self.storage = storage;
		for (slot, class, mats) in jobs {
			let mut spare = None;
			let mut prior = None;
			if let Some(k) = self.kept.remove(&slot) {
				if Arc::ptr_eq(&class, &k.class) && (Arc::ptr_eq(&mats, &k.mats) || same_mats(&mats, &k.mats)) {
					self.hits.push((slot, k));
					continue;
				}
				if Arc::ptr_eq(&class, &k.class) && (class.skin.len() >= 4096 ||
					(storage && class.skin.len() >= 256 && k.lean.is_none())) {
					spare = Arc::try_unwrap(k.posed).ok();
					// The body and its shell have independent owners. A
					// shared body takes the full bend, then gathers corners.
					if storage || (rows && spare.is_some()) {
						prior = k.lean;
					}
				}
			}
			let c = Arc::as_ptr(&class) as usize;
			let ptr = (c, Arc::as_ptr(&mats) as usize);
			if let Some(&j) = self.pointers.get(&ptr) {
				self.aliases.push((slot, j));
				continue;
			}
			let group = self.candidates.entry((c, mats.len())).or_insert_with(|| {
				if storage { self.candidate_buffers.pop().unwrap_or_default() } else { Vec::new() }
			});
			if let Some(&j) = group.iter().find(|&&j| same_mats(&self.unique[j].2, &mats)) {
				// A byte-equal alias may immediately drop its Arc. Never index its address.
				self.aliases.push((slot, j));
				continue;
			}
			let j = self.unique.len();
			let form = lean::form(&class);
			// Keep capacity alone for small bodies. Nonempty vectors can
			// select a different batch kernel or a partial lean evaluation.
			if storage && class.skin.len() < 4096 {
				if form.is_some() {
					spare = None;
				} else if let Some((p, n)) = &mut spare {
					p.clear();
					n.clear();
				}
			}
			if rows || storage {
				let shell = prior.and_then(|(old, shell)| {
					if !rows && !form.as_ref().is_some_and(|f| Arc::ptr_eq(f, &old)) { return None; }
					Arc::try_unwrap(shell).ok().map(|s| s.pts)
				});
				self.shell_buffers.push(shell);
			}
			self.forms.push(form);
			self.pointers.insert(ptr, j);
			if group.len() < 8 {
				group.push(j);
			}
			self.unique.push((slot, class, mats));
			self.recycled.push(spare);
		}
	}

	fn publish(&mut self, mut done: Vec<Done>, out: &mut HashMap<usize, Arc<Posed>>, tokens: &mut SlotTokens) {
		for (slot, k) in self.hits.drain(..) {
			tokens.set(slot, k.token);
			out.insert(slot, k.posed.clone());
			self.next.insert(slot, k);
		}
		self.forms.clear();
		for ((slot, class, mats), (posed, shell)) in self.unique.iter().zip(done.drain(..)) {
			let token = new_token();
			tokens.set(*slot, token);
			out.insert(*slot, posed.clone());
			self.next.insert(
				*slot,
				Kept {
					class: class.clone(),
					mats: mats.clone(),
					posed,
					token,
					lean: shell,
				},
			);
		}
		for (slot, j) in self.aliases.drain(..) {
			let k = self.next[&self.unique[j].0].clone();
			tokens.set(slot, k.token);
			out.insert(slot, k.posed.clone());
			self.next.insert(slot, k);
		}
		self.pointers.clear();
		if self.storage {
			self.done_buffer = done;
			// Keep at most one empty list for each group of this frame.
			self.candidate_buffers.clear();
			for (_, mut group) in self.candidates.drain() {
				group.clear();
				self.candidate_buffers.push(group);
			}
		} else {
			self.candidates.clear();
			self.candidate_buffers.clear();
		}
		self.unique.clear();
		self.recycled.clear();
		self.shell_buffers.clear();
		std::mem::swap(&mut self.next, &mut self.kept);
		self.next.clear();
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_formats::mesh::Mesh;
	use rac_formats::mobies::Skin;

	/// A class of `n` vertices, each on joint `i % 2` with full weight (the last on two joints), no metal packets.
	pub(super) fn class(n: usize) -> Arc<MobyClass> {
		let mut mesh = Mesh::new("t".into());
		mesh.positions = (0..n).map(|i| [i as f32, 1.0, -2.0]).collect();
		let mut skin: Vec<Skin> = (0..n).map(|i| Skin { joints: [(i % 2) as u8, 0, 0], weights: [1.0, 0.0, 0.0] }).collect();
		skin[n - 1] = Skin { joints: [0, 1, 0], weights: [0.25, 0.75, 0.0] };
		Arc::new(MobyClass { mesh, scale: 1.0, skin, normals: vec![[0.0, 0.6, 0.8]; n], flat: Vec::new(), bsphere: [0.0; 4], colour_start: 0, joints: 2, second_last_start: 0, last_start: 0, glow: 0, collision: None, metal: Vec::new(), kind: 0, shadow_prims: Vec::new() })
	}

	pub(super) fn mats(k: f32) -> Arc<Vec<[f32; 12]>> {
		Arc::new(vec![[1.0, 0.0, 0.0, k, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], [0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, k, 0.0, 0.0, 1.0, 0.5]])
	}

	#[test]
	fn the_poses_equal_the_serial_skinning() {
		let mut s = PoseSkins::default();
		let jobs: Vec<Job> = (0..9).map(|i| (i * 3, class(5 + i), mats(i as f32 * 0.25))).collect();
		let want: HashMap<usize, Posed> = jobs.iter().map(|(si, c, m)| (*si, rac_formats::anim::skin_all(c, m))).collect();
		let mut out = HashMap::new();
		s.skin(jobs.clone(), &mut out);
		assert_eq!(out.len(), want.len());
		for (si, p) in &want {
			assert_eq!(&*out[si], p, "slot {si}");
		}
		// The same jobs again (new Arcs, same bits): every pose is the kept one, the values the same.
		let again: Vec<Job> = jobs.iter().map(|(si, c, m)| (*si, c.clone(), Arc::new((**m).clone()))).collect();
		let mut out2 = HashMap::new();
		s.skin(again, &mut out2);
		for (si, p) in &out {
			assert!(Arc::ptr_eq(p, &out2[si]), "slot {si} kept");
		}
	}

	#[test]
	fn a_changed_input_is_skinned_again() {
		let mut s = PoseSkins::default();
		let c = class(4);
		let mut out = HashMap::new();
		s.skin(vec![(1, c.clone(), mats(1.0))], &mut out);
		let first = out[&1].clone();
		// Other matrices.
		let mut out2 = HashMap::new();
		s.skin(vec![(1, c.clone(), mats(2.0))], &mut out2);
		assert!(!Arc::ptr_eq(&first, &out2[&1]));
		assert_eq!(*out2[&1], rac_formats::anim::skin_all(&c, &mats(2.0)));
		// The same values in another class (a re-decoded class is a new Arc).
		let c2 = Arc::new((*c).clone());
		let mut out3 = HashMap::new();
		s.skin(vec![(1, c2, mats(2.0))], &mut out3);
		assert!(!Arc::ptr_eq(&out2[&1], &out3[&1]));
		// -0.0 is another bit pattern.
		let mut z = (*mats(0.0)).clone();
		let mut out4 = HashMap::new();
		s.skin(vec![(2, c.clone(), Arc::new(z.clone()))], &mut out4);
		z[0][3] = -0.0;
		let mut out5 = HashMap::new();
		s.skin(vec![(2, c.clone(), Arc::new(z))], &mut out5);
		assert!(!Arc::ptr_eq(&out4[&2], &out5[&2]));
		assert!(!out5.contains_key(&1) && s.kept.len() == 1, "slots not in the jobs are forgotten");
	}

	#[test]
	fn mats_compare_bit_for_bit() {
		let nan = [[f32::NAN; 12]];
		assert!(same_mats(&nan, &nan));
		assert!(!same_mats(&[[0.5; 12]], &[[0.5; 12], [0.5; 12]]));
	}

    #[test]
    fn aliases_and_detached_parts() {
        let c=class(4);
        let mut s=PoseSkins::default();
        let mut out=HashMap::new();
        let mut ids=s.skin(vec![(0,c.clone(),mats(0.0)),(2,c.clone(),mats(0.0))],&mut out);
        assert!(Arc::ptr_eq(&out[&0],&out[&2]));
        let first=ids.0[0];
        assert_ne!(first,0);
        assert_eq!(ids.0[2],first);
        ids.invalidate(2);
        assert_eq!(ids.0[2],0);
        assert_eq!(s.skin(vec![(0,c.clone(),mats(0.0))],&mut out).0[0],first);
        s.skin(vec![],&mut out);
        assert!(out.is_empty() && s.kept.is_empty());
        assert_ne!(s.skin(vec![(0,c,mats(0.0))],&mut out).0[0],first);
    }
}
