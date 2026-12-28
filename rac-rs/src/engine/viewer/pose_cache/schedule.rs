//! Contiguous ranges of unique poses. Only the owner commits slots and tokens.
use super::{Done, Form, Job, Posed, large};
use crate::viewer::{bgpool, frame_clock, framecsv, profile};
use rayon::prelude::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const GRAIN: usize = 8192;
const PAR_MIN: usize = 3;
static FAILED: AtomicBool = AtomicBool::new(false);

fn stopping() -> bool {
	crate::quit::requested() || crate::viewer::metalpipe::boot::groups::stopped()
}

pub(super) fn enabled() -> bool {
	cfg!(panic = "unwind")
		&& bgpool::local_frame_threads() >= 2
		&& !FAILED.load(Ordering::Acquire)
		&& crate::devtune::f32("pose_grain", 0.) > 0.5
		&& !stopping()
}

pub(super) fn row_mode() -> bool {
	cfg!(all(target_arch = "x86_64", not(target_feature = "avx"), panic = "unwind"))
		&& crate::devtune::f32("pose_rows", 0.) > 0.5
		&& bgpool::local_frame_threads() >= 2 && !FAILED.load(Ordering::Acquire)
		&& crate::devtune::f32("pose_batch", 0.) > 0.5
		&& crate::devtune::f32("pose_fast", 0.) > 0.5
		&& crate::devtune::f32("pose_split", 1.) >= 0.5 && !stopping()
}

type ShellBuffer = Option<Vec<[f32; 3]>>;

pub(super) fn pose(job: &Job, form: &Form, spare: &mut Option<Posed>, serial_parts: bool) -> Done {
	pose_into(job, form, spare, serial_parts, None)
}

fn pose_into((_, class, mats): &Job, form: &Form, spare: &mut Option<Posed>, serial_parts: bool,
	_shell: ShellBuffer) -> Done {
	#[cfg(all(target_arch = "x86_64", not(target_feature = "avx")))]
	if large::fast::enabled(class, form) {
		return large::fast::pose(class, mats, form, spare.take(), serial_parts, _shell);
	}
	let shell = form.as_ref().map(|f| (f.clone(), Arc::new(f.bend(class, mats, serial_parts))));
	let posed = large::skin(class, mats, spare.take(), form.as_deref(), serial_parts);
	(Arc::new(posed), shell)
}

fn original(jobs: &[Job], forms: &[Form], spares: &mut [Option<Posed>]) -> Vec<Done> {
	let eval = |((job, spare), form): ((&Job, &mut Option<Posed>), &Form)| pose(job, form, spare, false);
	if jobs.len() < PAR_MIN {
		jobs.iter().zip(spares).zip(forms).map(eval).collect()
	} else {
		jobs.par_iter().zip(spares).zip(forms).map(eval).collect()
	}
}

fn cost((_, class, _): &Job, form: &Form, spare: &Option<Posed>) -> usize {
	let len = large::len(class);
	if let Some(f) = form {
		let parts = f.corners.at.len() + f.extra.at.len();
		if spare.as_ref().is_some_and(|s| large::fits(s, len)) {
			return parts;
		}
		return parts + len;
	}
	len + class.metal.iter().map(|p| p.skin.len().min(p.positions.len()).min(p.normals.len())).sum::<usize>()
}

#[derive(Default)]
struct Stats {
	groups: usize,
	vertices: usize,
	lean: usize,
	last: Duration,
	last_start: Duration,
	last_vertices: usize,
	longest: Duration,
	start: Duration,
}

struct Group<'a> {
	jobs: &'a [Job],
	forms: &'a [Form],
	spares: &'a mut [Option<Posed>],
	vertices: usize,
	done: Vec<Done>,
	start: Duration,
	end: Duration,
}

impl Group<'_> {
	fn run(&mut self, clock: Option<Instant>) {
		if let Some(t) = clock {
			self.start = t.elapsed();
		}
		for ((job, form), spare) in self.jobs.iter().zip(self.forms).zip(&mut *self.spares) {
			let serial = form.as_ref().is_some_and(|f| {
				job.1.skin.len() < large::SPLIT_MIN || f.corners.at.len().max(f.extra.at.len()) <= GRAIN
			});
			self.done.push(pose(job, form, spare, serial));
		}
		if let Some(t) = clock {
			self.end = t.elapsed();
		}
	}
}

fn plan<'a>(
	mut jobs: &'a [Job],
	mut forms: &'a [Form],
	mut spares: &'a mut [Option<Posed>],
	stats: &mut Stats,
) -> Vec<Group<'a>> {
	let mut groups = Vec::new();
	while !jobs.is_empty() {
		let (mut n, mut vertices) = (0, 0);
		while n < jobs.len() {
			let work = cost(&jobs[n], &forms[n], &spares[n]);
			if n > 0 && vertices + work > GRAIN {
				break;
			}
			vertices += work;
			stats.lean += usize::from(forms[n].is_some());
			n += 1;
			if vertices >= GRAIN {
				break;
			}
		}
		let (part, rest) = spares.split_at_mut(n);
		groups.push(Group {
			jobs: &jobs[..n],
			forms: &forms[..n],
			spares: part,
			vertices,
			done: Vec::with_capacity(n),
			start: Duration::ZERO,
			end: Duration::ZERO,
		});
		stats.vertices += vertices;
		jobs = &jobs[n..];
		forms = &forms[n..];
		spares = rest;
	}
	stats.groups = groups.len();
	groups
}

fn run(groups: &mut [Group<'_>], clock: Option<Instant>, generation: u64) {
	let Some((own, rest)) = groups.split_first_mut() else { return };
	if rest.is_empty() {
		own.run(clock);
		return;
	}
	let join = rayon::in_place_scope(|scope| {
		let mut issuing = true;
		for group in rest {
			issuing = issuing && generation == crate::serve::generation() && !stopping();
			if issuing {
				scope.spawn(move |_| group.run(clock));
			} else {
				// Finish the current draw without issuing more ranges.
				group.run(clock);
			}
		}
		own.run(clock);
		profile::span("pose_join")
	});
	drop(join);
}

fn grouped(jobs: &[Job], forms: &[Form], spares: &mut [Option<Posed>], stats: &mut Stats) -> Vec<Done> {
	let generation = crate::serve::generation();
	let clock = profile::on().then(Instant::now);
	let mut groups = plan(jobs, forms, spares, stats);
	run(&mut groups, clock, generation);
	if clock.is_some() {
		for group in &groups {
			if group.end > stats.last {
				stats.last = group.end;
				stats.last_start = group.start;
				stats.last_vertices = group.vertices;
			}
			let elapsed = group.end - group.start;
			if elapsed > stats.longest {
				stats.longest = elapsed;
				stats.start = group.start;
			}
		}
	}
	if groups.len() == 1 {
		return groups.pop().unwrap().done;
	}
	let mut done = Vec::with_capacity(jobs.len());
	for group in groups {
		done.extend(group.done);
	}
	done
}

fn guarded(
	jobs: &[Job],
	forms: &[Form],
	spares: &mut [Option<Posed>],
	stats: &mut Stats,
	failed: &AtomicBool,
) -> (Vec<Done>, bool) {
	match catch_unwind(AssertUnwindSafe(|| grouped(jobs, forms, spares, stats))) {
		Ok(done) => (done, false),
		Err(_) => {
			failed.store(true, Ordering::Release);
			// A worker may have changed any borrowed buffer before unwinding.
			spares.fill_with(|| None);
			let _retry = profile::span("pose_retry");
			(original(jobs, forms, spares), true)
		}
	}
}

fn direct(jobs: &[Job], forms: &[Form], spares: &mut [Option<Posed>],
	shells: &mut [ShellBuffer], buffer: Option<Vec<Done>>) -> (Vec<Done>, &'static str) {
	#[cfg(all(target_arch = "x86_64", not(target_feature = "avx")))]
	if jobs.len() == shells.len() && !jobs.is_empty() && row_mode()
		&& spares.iter().any(|s| s.as_ref().is_some_and(|p| p.0.len() >= 4096))
	{
		return match catch_unwind(AssertUnwindSafe(|| large::fast::rows::eval(jobs, forms, spares, shells))) {
			Ok(done) => (done, "rows"),
			Err(_) => {
				FAILED.store(true, Ordering::Release);
				spares.fill_with(|| None);
				let _retry = profile::span("pose_retry");
				(original(jobs, forms, spares), "panic_retry")
			}
		};
	}
	if jobs.len() == shells.len() && let Some(mut done) = buffer {
		// Keep the ordinary indexed order and grain. Each job receives its
		// own vector once, with no cross-worker pool or shared mutation.
		let eval = |(((job, spare), form), shell): (((&Job, &mut Option<Posed>), &Form), &mut ShellBuffer)| {
			pose_into(job, form, spare, false, shell.take())
		};
		if jobs.len() < PAR_MIN {
			done.extend(jobs.iter().zip(spares).zip(forms).zip(shells).map(eval));
		} else {
			jobs.par_iter().zip(spares).zip(forms).zip(shells).map(eval).collect_into_vec(&mut done);
		}
		return (done, "storage");
	}
	let branch = if FAILED.load(Ordering::Acquire) { "disabled_after_panic" } else { "original" };
	(original(jobs, forms, spares), branch)
}

#[cfg(test)]
fn eval(jobs: &[Job], forms: &[Form], spares: &mut [Option<Posed>], use_groups: bool) -> Vec<Done> {
	evaluate(jobs, forms, spares, &mut [], use_groups, None)
}

pub(super) fn evaluate(jobs: &[Job], forms: &[Form], spares: &mut [Option<Posed>],
	shells: &mut [ShellBuffer], use_groups: bool, buffer: Option<Vec<Done>>) -> Vec<Done> {
	let span = profile::span("pose_eval");
	let mut stats = Stats::default();
	let (done, branch) = if use_groups {
		let (done, retry) = guarded(jobs, forms, spares, &mut stats, &FAILED);
		(done, if retry { "panic_retry" } else { "grouped" })
	} else {
		if profile::on() {
			stats.lean = forms.iter().filter(|f| f.is_some()).count();
			stats.vertices = jobs.iter().zip(forms).zip(&*spares).map(|((j, f), s)| cost(j, f, s)).sum();
		}
		direct(jobs, forms, spares, shells, buffer)
	};
	drop(span);
	if profile::on() {
		stats.report(jobs.len(), branch);
	}
	done
}

impl Stats {
	fn report(&self, jobs: usize, branch: &str) {
		let full = jobs - self.lean;
		// Counts occupy the microseconds column of the X row.
		profile::span_add("pose_groups", self.groups as f32 * 1e-3);
		profile::span_add("pose_n_full", full as f32 * 1e-3);
		profile::span_add("pose_n_lean", self.lean as f32 * 1e-3);
		profile::span_add("pose_n_verts", self.vertices as f32 * 1e-3);
		if self.groups > 0 {
			profile::span_add("pose_last", self.last.as_secs_f32() * 1e3);
			profile::span_add("pose_longest", self.longest.as_secs_f32() * 1e3);
			profile::span_add("pose_start", self.start.as_secs_f32() * 1e3);
		}
		if framecsv::events::enabled() {
			static REDRAW: AtomicU64 = AtomicU64::new(0);
			let redraw = REDRAW.fetch_add(1, Ordering::Relaxed);
			let field = framecsv::FIELD.load(Ordering::Relaxed);
			let detail = format!(
				"field={field} redraw={redraw} stamp={} branch={branch} groups={} full={full} lean={} \
				 start_us={} longest_us={} last_start_us={} last_us={} last_verts={}",
				frame_clock::stamp(),
				self.groups,
				self.lean,
				self.start.as_micros(),
				self.longest.as_micros(),
				self.last_start.as_micros(),
				self.last.as_micros(),
				self.last_vertices
			);
			drop(framecsv::events::event("pose_groups", &detail, self.vertices));
		}
	}
}

#[cfg(test)]
mod tests {
	use super::super::{
		PoseSkins, SlotTokens, lean,
		tests::{class, mats},
	};
	use super::*;
	use rac_formats::anim::skin_all;
	use rac_formats::mobies::{MetalPacket, Skin};
	use std::collections::HashMap;

	fn same_rows(a: &[[f32; 3]], b: &[[f32; 3]]) {
		assert_eq!(bytemuck::cast_slice::<_, u8>(a), bytemuck::cast_slice::<_, u8>(b));
	}

	fn same_pose(a: &Posed, b: &Posed) {
		same_rows(&a.0, &b.0);
		same_rows(&a.1, &b.1);
	}

	fn compare_full(jobs: &[Job]) -> Stats {
		let mut stats = Stats::default();
		let forms = vec![None; jobs.len()];
		let mut spares = vec![None; jobs.len()];
		let want = original(jobs, &forms, &mut spares);
		let got = grouped(jobs, &forms, &mut spares, &mut stats);
		assert_eq!(got.len(), jobs.len());
		for (i, (_, class, mats)) in jobs.iter().enumerate() {
			same_pose(&got[i].0, &want[i].0);
			same_pose(&got[i].0, &skin_all(class, mats));
			assert!(got[i].1.is_none());
		}
		stats
	}

	#[test]
	fn zero_through_three_unique_jobs() {
		let jobs: Vec<Job> = (0..3).map(|i| (i, class(7 + i), mats(i as f32))).collect();
		for n in 0..=3 {
			assert_eq!(compare_full(&jobs[..n]).groups, usize::from(n != 0));
		}
	}

	#[test]
	fn recycling_and_split_boundaries() {
		for n in [4095, 4096, 4097, 32767, 32768, 32769] {
			let c = class(n);
			let mut cache = PoseSkins::default();
			let mut out = HashMap::new();
			let old = cache.skin(vec![(2, c.clone(), mats(1.))], &mut out);
			out.clear();
			cache.prepare([(2, c.clone(), mats(2.))]);
			assert_eq!(cache.recycled[0].is_some(), n >= 4096);
			let mut stats = Stats::default();
			let done = grouped(&cache.unique, &cache.forms, &mut cache.recycled, &mut stats);
			assert_eq!((stats.groups, stats.vertices), (1, n));
			let mut tokens = SlotTokens::default();
			cache.publish(done, &mut out, &mut tokens);
			assert_ne!(tokens.0[2], old.0[2]);
			same_pose(&out[&2], &skin_all(&c, &mats(2.)));
		}
	}

	#[test]
	fn metal_tail_and_small_neighbors_keep_their_indices() {
		let mut body = class(32769);
		Arc::make_mut(&mut body).metal.push(MetalPacket {
			positions: vec![[2., 3., 4.], [-1., 0., 1.]],
			normals: vec![[2., -1., 0.], [0., 0., -0.]],
			skin: vec![Skin::single(1), Skin { joints: [0; 3], weights: [0.; 3] }],
			..MetalPacket::default()
		});
		let mut jobs: Vec<Job> = (0..33).map(|i| (i, class(512), mats(i as f32))).collect();
		jobs.insert(16, (50, body, mats(0.25)));
		let stats = compare_full(&jobs);
		assert_eq!(stats.groups, 4);
		assert_eq!(stats.vertices, 33 * 512 + 32769 + 2);
	}

	#[test]
	fn aliases_signed_zero_and_kept_tokens_follow_input_order() {
		for use_groups in [false, true] {
			let mut cache = PoseSkins::default();
			let mut out = HashMap::new();
			let c = class(4097);
			let zero = mats(0.);
			let jobs = vec![
				(7, c.clone(), zero.clone()),
				(1, c.clone(), mats(-0.)),
				(5, c.clone(), zero),
				(2, c.clone(), mats(0.)),
				(3, c.clone(), mats(1.)),
			];
			cache.prepare(jobs.clone());
			assert_eq!(cache.unique.len(), 3);
			let done = eval(&cache.unique, &cache.forms, &mut cache.recycled, use_groups);
			let mut tokens = SlotTokens::default();
			cache.publish(done, &mut out, &mut tokens);
			let t = &tokens.0;
			assert!(0 < t[7] && t[7] < t[1] && t[1] < t[3]);
			assert_eq!((t[2], t[5]), (t[7], t[7]));
			assert_eq!(t[0], 0);
			for (slot, class, mats) in &jobs {
				same_pose(&out[slot], &skin_all(class, mats));
			}
			assert!(Arc::ptr_eq(&out[&7], &out[&2]));
			assert!(Arc::ptr_eq(&out[&7], &out[&5]));
			assert!(!Arc::ptr_eq(&out[&7], &out[&1]));
			assert_eq!(cache.skin(jobs, &mut out).0, tokens.0);
			assert!(!cache.fill_for_scene([], &mut out, &mut tokens, None));
			assert!(out.is_empty() && tokens.0.is_empty() && cache.kept.is_empty());
		}
	}

	fn shell(job: &Job) -> lean::Form {
		let c = &job.1;
		lean::Form {
			corners: lean::Part::new(c, vec![0, 3, 10, c.skin.len() - 1]),
			faces: vec![(0, [0, 1, 2])],
			extra: lean::Part::new(c, vec![1, 8, 23]),
		}
	}

	#[test]
	fn lean_cost_and_used_vertices_with_missing_short_and_matching_buffers() {
		let job = (4, class(32768), mats(0.5));
		let full = skin_all(&job.1, &job.2);
		let form = Arc::new(shell(&job));
		let jobs = [job];
		let forms = [Some(form.clone())];
		let spare = (vec![[7.; 3]; 32768], vec![[8.; 3]; 32768]);
		let mut short = spare.clone();
		short.1.pop();
		for (buffer, work) in [(None, 32775), (Some(short), 32775), (Some(spare), 7)] {
			let mut stats = Stats::default();
			let want = original(&jobs, &forms, &mut [buffer.clone()]);
			let got = grouped(&jobs, &forms, &mut [buffer], &mut stats);
			assert_eq!((stats.lean, stats.vertices), (1, work));
			same_pose(&got[0].0, &want[0].0);
			if work > 7 {
				same_pose(&got[0].0, &full);
			} else {
				assert_eq!(got[0].0.0[2], [7.; 3]);
				assert_eq!(got[0].0.1[2], [8.; 3]);
			}
			for &i in &form.extra.at {
				same_rows(&[got[0].0.0[i]], &[full.0[i]]);
				same_rows(&[got[0].0.1[i]], &[full.1[i]]);
			}
			let actual = &got[0].1.as_ref().unwrap().1;
			let expected = &want[0].1.as_ref().unwrap().1;
			same_rows(&actual.pts, &expected.pts);
			assert_eq!(actual.reach.to_bits(), expected.reach.to_bits());
			for (p, &i) in actual.pts.iter().zip(&form.corners.at) {
				same_rows(&[*p], &[full.0[i]]);
			}
		}
	}

	#[test]
	fn small_shells_share_groups_and_publish_the_right_reach() {
		let c = class(4096);
		let jobs: Vec<Job> = (0..9).map(|i| (8 - i, c.clone(), mats(i as f32 * 0.125))).collect();
		let mut f = shell(&jobs[0]);
		f.corners = lean::Part::new(&c, (0..1021).collect());
		let mut cache = PoseSkins::default();
		cache.prepare(jobs.clone());
		cache.forms.fill(Some(Arc::new(f)));
		cache.recycled.fill(Some((vec![[0.; 3]; 4096], vec![[0.; 3]; 4096])));
		let want = original(&cache.unique, &cache.forms, &mut cache.recycled.clone());
		let mut stats = Stats::default();
		let done = grouped(&cache.unique, &cache.forms, &mut cache.recycled, &mut stats);
		assert_eq!((stats.groups, stats.vertices, stats.lean), (2, 9216, 9));
		let mut out = HashMap::new();
		let mut tokens = SlotTokens::default();
		cache.publish(done, &mut out, &mut tokens);
		let reaches: HashMap<_, _> = cache.lean().map(|(slot, _, _, r)| (slot, r.to_bits())).collect();
		for (i, (slot, _, _)) in jobs.iter().enumerate() {
			let expected = &want[i].1.as_ref().unwrap().1;
			same_pose(&out[slot], &want[i].0);
			same_rows(cache.shell(*slot).unwrap().1, &expected.pts);
			assert_eq!(reaches[slot], expected.reach.to_bits());
		}
	}

	#[cfg(panic = "unwind")]
	#[test]
	fn worker_panic_discards_all_spares_without_repeating_preparation() {
		let mut cache = PoseSkins::default();
		let mut out = HashMap::new();
		let kept = class(8);
		let before = cache.skin(vec![(1, kept.clone(), mats(1.))], &mut out);
		out.clear();
		let c = class(4096);
		cache.prepare([
			(1, kept, mats(1.)),
			(2, class(GRAIN), mats(0.)),
			(5, c.clone(), mats(2.)),
			(3, c.clone(), mats(2.)),
			(4, c, mats(3.)),
		]);
		let mut bad = shell(&cache.unique[1]);
		// The first extra is written before the second index panics.
		bad.extra.at[1] = 4096;
		cache.forms[1] = Some(Arc::new(bad));
		cache.forms[2] = Some(Arc::new(shell(&cache.unique[2])));
		for spare in &mut cache.recycled[1..] {
			*spare = Some((vec![[99.; 3]; 4096], vec![[98.; 3]; 4096]));
		}
		let failed = AtomicBool::new(false);
		let mut stats = Stats::default();
		let (done, retry) = guarded(&cache.unique, &cache.forms, &mut cache.recycled, &mut stats, &failed);
		assert!(retry && failed.load(Ordering::Acquire));
		assert_eq!(stats.groups, 2);
		assert!(cache.recycled.iter().all(Option::is_none));
		assert!(cache.next.is_empty() && out.is_empty());
		for (i, (_, class, mats)) in cache.unique.iter().enumerate() {
			same_pose(&done[i].0, &skin_all(class, mats));
		}
		let mut tokens = SlotTokens::default();
		cache.publish(done, &mut out, &mut tokens);
		assert_eq!(tokens.0[1], before.0[1]);
		assert_eq!(tokens.0[3], tokens.0[5]);
		assert!(tokens.0[2] < tokens.0[5] && tokens.0[5] < tokens.0[4]);
		assert!(Arc::ptr_eq(&out[&3], &out[&5]));
		assert_eq!(out.len(), 5);
	}
}
