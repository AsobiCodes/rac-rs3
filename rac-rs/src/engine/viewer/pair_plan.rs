//! Ordered source matching. The caller owns both source Arcs for the life of a plan.
use std::{
	collections::{HashMap, HashSet},
	hash::Hash,
	sync::Arc,
};

pub enum Step<T> {
	New(usize),
	Mix(usize, usize, T),
	Old(usize),
}
pub struct Plan<T>(Vec<Step<T>>);

impl Plan<()> {
	pub fn build<M, K: Eq + Hash>(
		a: &[M],
		b: &[M],
		key: impl Fn(&M) -> K,
		drawn: impl Fn(&M) -> bool,
		retain: bool,
		blend: impl Fn(&M, &M) -> bool,
	) -> Self {
		let now: HashSet<_> = b.iter().filter(|x| drawn(x)).map(&key).collect();
		let older: Vec<_> = a
			.iter()
			.enumerate()
			.filter(|(_, m)| retain && drawn(m) && !now.contains(&key(m)))
			.collect();
		let held: HashSet<_> = older.iter().map(|(_, m)| key(m)).collect();
		let was: HashMap<_, _> = a.iter().enumerate().map(|(i, m)| (key(m), i)).collect();
		let mut steps = Vec::with_capacity(b.len() + older.len());
		for (j, m) in b.iter().enumerate() {
			if !drawn(m) && held.contains(&key(m)) {
				continue;
			}
			steps.push(match was.get(&key(m)) {
				Some(&i) if blend(&a[i], m) => Step::Mix(i, j, ()),
				_ => Step::New(j),
			});
		}
		steps.extend(older.into_iter().map(|(i, _)| Step::Old(i)));
		Self(steps)
	}

	pub fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
		self.0
			.iter()
			.filter_map(|s| if let Step::Mix(i, j, _) = s { Some((*i, *j)) } else { None })
	}

	pub fn prepare<T>(self, mut make: impl FnMut(usize, usize) -> T) -> Plan<T> {
		Plan(
			self.0
				.into_iter()
				.map(|s| match s {
					Step::New(j) => Step::New(j),
					Step::Old(i) => Step::Old(i),
					Step::Mix(i, j, ()) => Step::Mix(i, j, make(i, j)),
				})
				.collect(),
		)
	}
}
impl<T> Plan<T> {
	pub fn draw<M: Clone>(&self, a: &[M], b: &[M], mix: impl Fn(&M, &M, &T) -> M) -> Vec<M> {
		self.0
			.iter()
			.map(|s| match s {
				Step::New(j) => b[*j].clone(),
				Step::Old(i) => a[*i].clone(),
				Step::Mix(i, j, p) => mix(&a[*i], &b[*j], p),
			})
			.collect()
	}
}

type Mats = Arc<Vec<[f32; 12]>>;
pub fn unchanged(a: &[f32; 12], b: &[f32; 12]) -> bool {
	a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

pub struct Prepared<E> {
	pub a: Arc<E>,
	pub b: Arc<E>,
	varying: Vec<usize>,
}
impl<E> Prepared<E> {
	pub fn new(a: Arc<E>, b: Arc<E>, old: &Option<Mats>, new: &Option<Mats>) -> Self {
		let varying = match (old, new) {
			(Some(x), Some(y)) if x.len() == y.len() => x
				.iter()
				.zip(y.iter())
				.enumerate()
				.filter_map(|(i, (l, r))| (!unchanged(l, r)).then_some(i))
				.collect(),
			_ => Vec::new(),
		};
		Self { a, b, varying }
	}

	pub fn pose(&self, new: &Mats, mut mix: impl FnMut(usize) -> [f32; 12]) -> Mats {
		if self.varying.is_empty() {
			return new.clone();
		}
		if self.varying.len() == new.len() {
			return Arc::new((0..new.len()).map(mix).collect());
		}
		let mut v = (**new).clone();
		for &i in &self.varying {
			v[i] = mix(i);
		}
		Arc::new(v)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn duplicate_last_match_cut_and_order() {
		let old = [(1, 1), (2, 2), (1, 3), (3, 4)];
		let new = [(1, 5), (2, 0), (4, 6)];
		for retain in [false, true] {
			let plan = Plan::build(&old, &new, |m| m.0, |m| m.1 != 0, retain, |_, _| true);
			let result = plan.draw(&old, &new, |a, _, _| *a);
			if retain {
				assert_eq!(result, [(1, 3), (4, 6), (2, 2), (3, 4)]);
			} else {
				assert_eq!(result, [(1, 3), (2, 2), (4, 6)]);
			}
		}
	}
	#[test]
	fn constant_output_uses_newer_bits() {
		let x = Arc::new(vec![[0.0; 12]]);
		let y = Arc::new(vec![[-0.0; 12]]);
		let p = Prepared::new(Arc::new(()), Arc::new(()), &Some(x), &Some(y.clone()));
		assert!(Arc::ptr_eq(&y, &p.pose(&y, |_| panic!())));
	}
}
