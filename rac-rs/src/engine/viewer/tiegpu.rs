//! [PC] perf: the tie vertex rewrite of `Gpu::cull_ties` (geomorph position + VU1 prog7 vertex colour,
//! `ties::morphed` / `ties::TieColours`) on the GPU. The CPU pick stays authoritative: LOD, Q, the draw lists, the sun shadow
//! lists and the stale / full bookkeeping are all unchanged; only the work of writing the 64-byte vertices of a picked range
//! (rayon rewrite + `queue.write_buffer`) moves into one compute dispatch per pass. The maths must be bit-exact, so the kernels
//! are u32 integer soft-float (work/softf/main.rs proved them on 20M random cases): WGSL may fuse a*b+c and divides in 2.5 ULP,
//! so no GPU float arithmetic is used at all. A job outside the proven domain (Q not 0 or in [2^-20, 1], a vertex or colour value
//! outside the checked ranges) stays on the CPU rewrite, and a range last written by the GPU is then rewritten whole on the CPU
//! (`route`), because the CPU mirror `Scene::tie_verts` is stale for GPU-written ranges.
//! Off with RAC_GPU_CULL=0 (also when the adapter lacks compute shaders or the buffers exceed the storage limits).
//! RAC_GPU_CULL_CHECK=1: the CPU rewrite runs on the mirror for every job as before, the GPU result of every dispatched range is
//! read back and compared byte for byte (the whole buffer every 240 passes); `tiegpu_check:` lines on stderr, mismatches must be 0.
//! RAC_GPU_CULL_STATS=1 prints the per-pass counters (instances, draws, jobs, vertices).
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// (tie instance, LOD, Q, positions moved, whole range, routed to the GPU)
pub(super) type Job = (usize, usize, f32, bool, bool, bool);

pub(super) const Q_MIN: f32 = 9.5367431640625e-7; // 2^-20
const BLOCK: usize = 64;
const INITIAL_TASKS: usize = 4096;
const MOVE_BYTES: usize = 2 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Placement {
	Shift([f32; 3], f32),
	Positions,
	PositionsAndNormals,
}

pub(super) type Move = (std::ops::Range<usize>, Placement);

static COMPUTE_OK: AtomicBool = AtomicBool::new(false);

pub(super) fn note_adapter(adapter: &wgpu::Adapter) {
	COMPUTE_OK.store(adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS), Ordering::Relaxed);
}

fn env_flag(name: &str, default: bool) -> bool {
	match std::env::var(name) {
		Ok(v) => v == "1",
		Err(_) => default,
	}
}

/// The path is wanted on this adapter (RAC_GPU_CULL=0 turns it off).
pub(super) fn wanted() -> bool {
	static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*S.get_or_init(|| !std::env::var("RAC_GPU_CULL").is_ok_and(|v| v == "0")) && COMPUTE_OK.load(Ordering::Relaxed)
}

pub(super) fn check_on() -> bool {
	static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*S.get_or_init(|| env_flag("RAC_GPU_CULL_CHECK", false))
}

fn stats_on() -> bool {
	static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*S.get_or_init(|| env_flag("RAC_GPU_CULL_STATS", false) || check_on())
}

#[derive(Default)]
struct Stats {
	passes: AtomicU64,
	inst: AtomicU64,
	draws: AtomicU64,
	jobs: AtomicU64,
	gpu_jobs: AtomicU64,
	all_jobs: AtomicU64,
	moved_jobs: AtomicU64,
	range_v: AtomicU64,
	work_v: AtomicU64,
	gpu_range_v: AtomicU64,
	gpu_work_v: AtomicU64,
	tasks: AtomicU64,
	checked_v: AtomicU64,
	bad_v: AtomicU64,
	mirror_bad: AtomicU64,
	bad_passes: AtomicU64,
	full_checks: AtomicU64,
	placements: AtomicU64,
	shifts: AtomicU64,
	placement_bytes: AtomicU64,
}
static STATS: std::sync::OnceLock<Stats> = std::sync::OnceLock::new();
fn stats() -> &'static Stats {
	STATS.get_or_init(Stats::default)
}

/// A packed upload would otherwise hide an error in the reused directions.
pub(super) fn mirror_mismatch(i: usize, lod: usize, j: usize) {
	let st = stats();
	if st.mirror_bad.fetch_add(1, Ordering::Relaxed) + st.bad_v.load(Ordering::Relaxed) < 12 {
		eprintln!("tiegpu_check: translated mirror differs at tie {i}, LOD {lod}, vertex {j}");
	}
}

const WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> vbuf: array<u32>;
@group(0) @binding(1) var<storage, read> stat: array<u32>;
@group(0) @binding(2) var<storage, read> caps: array<u32>;
@group(0) @binding(3) var<storage, read> tasks: array<u32>;

fn mul24(a: u32, b: u32) -> vec2<u32> {
	let a1 = a & 0xfffu; let a2 = a >> 12u; let b1 = b & 0xfffu; let b2 = b >> 12u;
	let t0 = a1 * b1;
	let t1 = a1 * b2 + a2 * b1;
	let t2 = a2 * b2;
	let s0 = t0 + ((t1 & 0xfffu) << 12u);
	let s1 = t2 + (t1 >> 12u) + (s0 >> 24u);
	return vec2<u32>(s1, s0 & 0xffffffu);
}
fn vmul_trunc(a: u32, b: u32) -> u32 {
	if (a < 0x00800000u || b < 0x00800000u) { return 0u; }
	let ea = i32(a >> 23u); let eb = i32(b >> 23u);
	let p = mul24((a & 0x7fffffu) | 0x800000u, (b & 0x7fffffu) | 0x800000u);
	var m: u32; var e: i32;
	if (p.x >= 0x800000u) { m = p.x; e = ea + eb - 126; } else { m = (p.x << 1u) | (p.y >> 23u); e = ea + eb - 127; }
	return (u32(e) << 23u) | (m & 0x7fffffu);
}
fn vadd_trunc(x: u32, y: u32) -> u32 {
	var a = x; var b = y;
	if (a < b) { a = y; b = x; }
	if (b < 0x00800000u) { if (a < 0x00800000u) { return 0u; } return a; }
	let ea = a >> 23u; let eb = b >> 23u;
	let d = ea - eb;
	let ma = (a & 0x7fffffu) | 0x800000u; let mb = (b & 0x7fffffu) | 0x800000u;
	let s = ma + (mb >> d);
	var m = s; var e = ea;
	if (s >= 0x1000000u) { m = s >> 1u; e = ea + 1u; }
	return (e << 23u) | (m & 0x7fffffu);
}
fn ieee_mul(a: u32, b: u32) -> u32 {
	let sign = (a ^ b) & 0x80000000u;
	if ((a & 0x7fffffffu) == 0u || (b & 0x7fffffffu) == 0u) { return sign; }
	let ea = i32((a >> 23u) & 255u); let eb = i32((b >> 23u) & 255u);
	let p = mul24((a & 0x7fffffu) | 0x800000u, (b & 0x7fffffu) | 0x800000u);
	var m: u32; var e: i32; var rem: u32; var half: u32;
	if (p.x >= 0x800000u) { m = p.x; e = ea + eb - 126; rem = p.y; half = 0x800000u; }
	else { m = (p.x << 1u) | (p.y >> 23u); e = ea + eb - 127; rem = p.y & 0x7fffffu; half = 0x400000u; }
	if (rem > half || (rem == half && (m & 1u) == 1u)) {
		m += 1u;
		if (m == 0x1000000u) { m = 0x800000u; e += 1; }
	}
	return sign | (u32(e) << 23u) | (m & 0x7fffffu);
}
fn ieee_add(x: u32, y: u32) -> u32 {
	let az = (x & 0x7fffffffu) == 0u; let bz = (y & 0x7fffffffu) == 0u;
	if (az && bz) { return x & y & 0x80000000u; }
	if (az) { return y; }
	if (bz) { return x; }
	var a = x; var b = y;
	if ((x & 0x7fffffffu) < (y & 0x7fffffffu)) { a = y; b = x; }
	let sa = a & 0x80000000u; let sb = b & 0x80000000u;
	let ea = i32((a >> 23u) & 255u); let eb = i32((b >> 23u) & 255u);
	let ma = ((a & 0x7fffffu) | 0x800000u) << 3u;
	var mb = ((b & 0x7fffffu) | 0x800000u) << 3u;
	let d = u32(ea - eb);
	if (d >= 27u) { mb = 1u; } else { mb = (mb >> d) | select(0u, 1u, (mb & ((1u << d) - 1u)) != 0u); }
	var e = ea;
	var s: u32;
	if (sa == sb) {
		s = ma + mb;
		if (s >= 0x08000000u) { s = (s >> 1u) | (s & 1u); e += 1; }
	} else {
		s = ma - mb;
		if (s == 0u) { return 0u; }
		loop {
			if (s >= 0x04000000u) { break; }
			s = s << 1u; e -= 1;
		}
	}
	var m = s >> 3u; let rem = s & 7u;
	if (rem > 4u || (rem == 4u && (m & 1u) == 1u)) {
		m += 1u;
		if (m == 0x1000000u) { m = m >> 1u; e += 1; }
	}
	return sa | (u32(e) << 23u) | (m & 0x7fffffu);
}
fn lane8(c: u32, k: u32) -> u32 { return (c >> (8u * k)) & 255u; }
fn colour_lane(fx: u32, fy: u32, fz: u32, w: u32, zz: u32) -> u32 {
	let hy = vmul_trunc(0x47800000u + fy, 0x3f000000u);
	let hz = vmul_trunc(0x47800000u + fz, 0x3f000000u);
	let m = vadd_trunc(hy, hz);
	let hi = vmul_trunc(m, w);
	let low = vmul_trunc(0x47800000u + fx, zz);
	return vadd_trunc(hi, low) & 0xffu;
}
// n / 128 as f32 bits (n = 0..255, exact).
fn byte_div128(n: u32) -> u32 {
	if (n == 0u) { return 0u; }
	let msb = 31u - countLeadingZeros(n);
	return ((msb + 120u) << 23u) | ((n << (23u - msb)) & 0x7fffffu);
}

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) li: u32) {
	let t = wid.y * 65535u + wid.x;
	if (t >= tasks[0]) { return; }
	let o = 8u + t * 8u;
	if (li >= tasks[o + 1u]) { return; }
	let v = tasks[o] + li;
	let cb = tasks[o + 2u];
	let q = tasks[o + 3u]; let w = tasks[o + 4u]; let zz = tasks[o + 5u];
	let flags = tasks[o + 6u];
"#;

const REWRITE: &str = r#"
	let sw = stat[v * 8u + 6u];
	let sz = stat[v * 8u + 7u];
	if ((flags & 2u) == 0u && ((sz >> 31u) & 1u) == 0u) { return; }
	let vo = v * 16u;
	if ((flags & 1u) != 0u) {
		for (var c = 0u; c < 3u; c++) {
			vbuf[vo + c] = ieee_add(stat[v * 8u + c], ieee_mul(q, stat[v * 8u + 3u + c]));
		}
	}
	// Single-source vertices have a full-width index and need no new
	// colour when only their geomorph position changed.
	let blended = ((sz >> 30u) & 1u) != 0u;
	if (!blended && (flags & 2u) == 0u) { return; }
	let cx = caps[cb + select(sw, sw & 65535u, blended)];
	var rgb = vec3<u32>(0u);
	if (!blended) {
		rgb = vec3<u32>(lane8(cx, 0u), lane8(cx, 1u), lane8(cx, 2u));
		if ((sz & 0x20000000u) != 0u) {
			let pair = caps[cb + (sz & 0x1fffffffu)];
			rgb = (rgb + vec3<u32>(lane8(pair, 0u), lane8(pair, 1u), lane8(pair, 2u))) / vec3<u32>(2u);
		}
	} else {
		let cy = caps[cb + (sw >> 16u)];
		let cz = caps[cb + (sz & 65535u)];
		for (var k = 0u; k < 3u; k++) {
			rgb[k] = colour_lane(lane8(cx, k), lane8(cy, k), lane8(cz, k), w, zz);
		}
	}
	vbuf[vo + 8u] = byte_div128(rgb.x);
	vbuf[vo + 9u] = byte_div128(rgb.y);
	vbuf[vo + 10u] = byte_div128(rgb.z);
	vbuf[vo + 11u] = 0xc0000000u;
}
"#;

/// A base position component: zero or 2^-60 .. 2^60. A morph delta: zero or 2^-100 .. 2^100 (with Q >= 2^-20 the product stays
/// normal, and a sum that cancels cannot reach the denormal range because the base is far above the product then).
pub(super) fn dom(x: f32) -> bool {
	x == 0.0 || (x.abs() >= 8.673617e-19 && x.abs() <= 1.1529215e18)
}
fn dom_morph(x: f32) -> bool {
	x == 0.0 || (x.abs() >= 7.888609e-31 && x.abs() <= 1.2676506e30)
}

/// A blended vertex has three 16-bit indices. For a direct colour word
/// six is a single 32-bit index. Never truncate an eligible address.
fn stat_words(base: [f32; 3], morph: [f32; 3], slot: ties::TieSlot, qdep: bool, ncap: usize) -> ([u32; 8], bool) {
	let ([x, y, z], fat) = slot;
	let mut s = [0u32; 8];
	for c in 0..3 {
		s[c] = base[c].to_bits();
		s[3 + c] = morph[c].to_bits();
	}
	s[7] = (qdep as u32) << 31;
	let valid = if fat {
		s[6] = (x & 65535) as u32 | ((y & 65535) as u32) << 16;
		s[7] |= (z & 65535) as u32 | 1 << 30;
		[x, y, z].iter().all(|&j| j < ncap.min(65536))
	} else {
		s[6] = x as u32;
		let pair = if z == usize::MAX {
			s[7] |= (1<<29) | (y as u32 & 0x1fff_ffff);
			y < ncap.min(1 << 29)
		} else { true };
		pair && x < ncap && u32::try_from(x).is_ok()
	};
	(s, valid && base.iter().all(|&c| dom(c)) && morph.iter().all(|&c| dom_morph(c)))
}

/// Pack into the existing initial upload or a reused staging slice. Reject a
/// changed layout or non-byte lane before the next job chooses its writer.
fn pack_caps(cols: &[[f32; 4]], out: &mut [u32]) -> bool {
	if cols.len() != out.len() || cols.is_empty() {
		return false;
	}
	for (c, packed) in cols.iter().zip(out) {
		let f = [c[0].floor(), c[1].floor(), c[2].floor()];
		if !f.iter().all(|&x| (0.0..=255.0).contains(&x) && !x.is_sign_negative()) {
			return false;
		}
		*packed = f[0] as u32 | (f[1] as u32) << 8 | (f[2] as u32) << 16;
	}
	true
}

/// [PC] b60 T: a tie a game moved at run time (`Gpu::move_tie`, gpu/pack_feed.rs). Its file vertices per LOD (positions, geomorph
/// deltas, normals), its file cull record and shadow boxes, the GPU rewrite's domain flags before `TieGpu::hold`, the affine
/// (`Affine`, from the file place) it stands at now with its normal matrix, and per LOD the affine its vertices were last placed
/// with (None = never: they are still at the file place). Only the LOD `cull_ties` draws (LOD 0 when undrawn, the one the sun
/// shadows cast with) is placed, once per new affine.
pub(super) struct TieHome {
	pub base: [Vec<[f32; 3]>; 3],
	pub morph: [Vec<[f32; 3]>; 3],
	pub normal: [Vec<[f32; 3]>; 3],
	pub cull: ties::TieCull,
	pub boxes: [Option<super::sunshadow::bounds::Aabb>; 3],
	pub gpu_ok: [bool; 3],
	pub want: [f64; 12],
	pub nrm: [[f64; 3]; 3],
	pub placed: [Option<[f64; 12]>; 3],
}

pub(super) struct TieGpu {
	pub move_card: bool,
	pub moves: Vec<Move>,
	check_return: bool,
	pipeline: wgpu::ComputePipeline,
	bgl: wgpu::BindGroupLayout,
	bind: wgpu::BindGroup,
	vbuf: wgpu::Buffer,
	stat: wgpu::Buffer,
	caps: wgpu::Buffer,
	tasks: wgpu::Buffer,
	task_cap: usize,
	stage: Option<(wgpu::Buffer, usize)>,
	/// Per (instance, LOD): the vertex data of the range is inside the proven domain.
	range_ok: Vec<[bool; 3]>,
	/// Per instance: the slot colours are inside 0..=255 (re-checked at every upload).
	caps_ok: Vec<bool>,
	/// Per instance: first word of its slot colours in `caps` and their count (b74 GP: the stream length, not always 64).
	caps_off: Vec<u32>,
	caps_len: Vec<usize>,
	caps_scratch: Vec<u32>,
	/// Instances whose slot colours changed (`Gpu::relight`) and are not uploaded yet.
	pub caps_dirty: Vec<usize>,
	/// Per (instance, LOD): the range was last written by the GPU, so the CPU mirror is stale for it.
	dirty: Vec<[bool; 3]>,
	pub any_dirty: bool,
	/// Per 64-vertex block: any Q-dependent vertex; per (instance, LOD): the number of Q-dependent vertices.
	qd_block: Vec<bool>,
	qn: Vec<[u32; 3]>,
	tasks_cpu: Vec<u32>,
	passes: u64,
	rng: u64,
	/// Task count uploaded but not yet recorded (`encode` puts the compute pass at the start of the frame encoder).
	pending: std::sync::atomic::AtomicU32,
}

/// Task headers precede all packed data. Offsets are absolute word indices.
fn pack_moves(words: &mut Vec<u32>, moves: &[Move], mirror: &[Vertex], budget: usize) -> Option<u32> {
	let mut count = 0;
	let mut payload = 0;
	for (r, mode) in moves {
		if r.is_empty() || r.end > mirror.len() {
			return None;
		}
		count += r.len().div_ceil(BLOCK);
		payload += r.len() * match mode {
			Placement::Shift(..) => 0,
			Placement::Positions => 3,
			Placement::PositionsAndNormals => 6,
		};
		if count * 8 + payload > budget {
			return None;
		}
	}
	words.try_reserve_exact(count * 8 + payload).ok()?;
	let mut at = words.len();
	words.resize(at + count * 8, 0);
	for (r, mode) in moves {
		for start in r.clone().step_by(BLOCK) {
			let end = r.end.min(start + BLOCK);
			let mut task = [start as u32, (end - start) as u32, 0, 0, 0, 0, 0, 0];
			match *mode {
				Placement::Shift([x, y, z], q) => {
					task[2..6].copy_from_slice(&[x, q, y, z].map(f32::to_bits));
					task[6] = 4;
				}
				mode => {
					let normals = mode == Placement::PositionsAndNormals;
					task[6] = if normals { 16 } else { 8 };
					task[7] = words.len() as u32;
					for v in &mirror[start..end] {
						words.extend(v.pos.map(f32::to_bits));
						if normals {
							words.extend(v.normal.map(f32::to_bits));
						}
					}
				}
			}
			words[at..at + 8].copy_from_slice(&task);
			at += 8;
		}
	}
	Some(count as u32)
}

impl TieGpu {
	#[allow(clippy::too_many_arguments)]
	pub fn new(device: &wgpu::Device, queue: &GatedQueue, vbuf: &wgpu::Buffer, base: &[[f32; 3]], morph: &[[f32; 3]], slots: &[ties::TieSlot], qdep: &[bool], vranges: &[[std::ops::Range<usize>; 3]], cols: &[Vec<[f32; 4]>]) -> Option<TieGpu> {
		if !wanted() {
			return None;
		}
		let n = base.len();
		let lim = device.limits();
		let caps_words = cols.iter().try_fold(0usize, |n, c| n.checked_add(c.len()))?;
		let limit = lim.max_storage_buffer_binding_size as usize;
		if n == 0 || vranges.is_empty() || vranges.len() != cols.len() || lim.max_storage_buffers_per_shader_stage < 4
			|| n > limit / 64 || caps_words > limit / 4 {
			eprintln!("tiegpu: off (vertices {n}, storage limits)");
			return None;
		}
		let mut stat = vec![0u32; n * 8];
		let mut range_ok = vec![[true; 3]; vranges.len()];
		for (i, r3) in vranges.iter().enumerate() {
			for (lod, r) in r3.iter().enumerate() {
				for k in r.clone() {
					let (words, ok) = stat_words(base[k], morph[k], slots[k], qdep[k], cols.get(i).map_or(0, Vec::len));
					if !ok && range_ok[i][lod] && stats_on() {
						eprintln!("tiegpu: range ({i},{lod}) out of domain at vertex {k}: base {:?} morph {:?} slot {:?}", base[k], morph[k], slots[k]);
					}
					range_ok[i][lod] &= ok;
					stat[k * 8..k * 8 + 8].copy_from_slice(&words);
				}
			}
		}
		let mut qd_block = vec![false; n.div_ceil(BLOCK)];
		for (k, &q) in qdep.iter().enumerate() {
			qd_block[k / BLOCK] |= q;
		}
		let qn: Vec<[u32; 3]> = vranges.iter().map(|r3| std::array::from_fn(|l| qdep[r3[l].clone()].iter().filter(|&&q| q).count() as u32)).collect();
		let mk = |label: &str, bytes: usize| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: (bytes as u64).max(16).next_multiple_of(4), usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let stat_buf = mk("tie rewrite static", n * 32);
		queue.write_buffer(&stat_buf, 0, bytemuck::cast_slice(&stat));
		let caps_len: Vec<usize> = cols.iter().map(Vec::len).collect();
		let caps_off: Vec<u32> = caps_len.iter().scan(0u32, |at, &l| Some(std::mem::replace(at, *at + l as u32))).collect();
		let caps_buf = mk("tie rewrite caps", caps_words * 4);
		let mut caps_ok = vec![false; cols.len()];
		let mut caps_cpu = vec![0u32; caps_words];
		for (i, c) in cols.iter().enumerate() {
			let start = caps_off[i] as usize;
			caps_ok[i] = pack_caps(c, &mut caps_cpu[start..start + caps_len[i]]);
		}
		if !caps_cpu.is_empty() { queue.write_buffer(&caps_buf, 0, bytemuck::cast_slice(&caps_cpu)); }
		let move_card = moves_enabled(device);
		let task_cap = INITIAL_TASKS + if move_card { MOVE_BYTES / 32 } else { 0 };
		let tasks = mk("tie rewrite tasks", (task_cap * 8 + 8) * 4);
		let (bgl,pipeline)=build_kernel(device, move_card);
		let bind = Self::make_bind(device, &bgl, vbuf, &stat_buf, &caps_buf, &tasks);
		let bad_ranges = range_ok.iter().flatten().filter(|&&o| !o).count();
		let bad_caps = caps_ok.iter().filter(|&&o| !o).count();
		eprintln!("tiegpu: on ({n} vertices, {} instances, {bad_ranges} ranges and {bad_caps} instances stay on the CPU path{})", vranges.len(), if check_on() { ", CHECK" } else { "" });
		Some(TieGpu { move_card, moves: Vec::new(), check_return: false, pipeline, bgl, bind, vbuf: vbuf.clone(), stat: stat_buf, caps: caps_buf, tasks, task_cap, stage: None, range_ok, caps_ok, caps_off, caps_len, caps_scratch: Vec::new(), caps_dirty: Vec::new(), dirty: vec![[false; 3]; vranges.len()], any_dirty: false, qd_block, qn, tasks_cpu: Vec::new(), passes: 0, rng: 0x9e3779b97f4a7c15, pending: std::sync::atomic::AtomicU32::new(0) })
	}

	fn make_bind(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout, vbuf: &wgpu::Buffer, stat: &wgpu::Buffer, caps: &wgpu::Buffer, tasks: &wgpu::Buffer) -> wgpu::BindGroup {
		fn e(binding: u32, b: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
			wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() }
		}
		device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("tie rewrite"), layout: bgl, entries: &[e(0, vbuf), e(1, stat), e(2, caps), e(3, tasks)] })
	}

	/// Uploads the slot colours of the instances `relight` changed since the last pass.
	pub fn flush_caps(&mut self, queue: &GatedQueue, cols: &[Vec<[f32; 4]>]) {
		// Adjacent changed streams share one write. Never include a gap or
		// a partially packed invalid stream in that write.
		self.caps_dirty.sort_unstable();
		self.caps_dirty.dedup();
		let buf = &mut self.caps_scratch;
		let mut first = 0usize;
		for i in self.caps_dirty.drain(..) {
			let offset = self.caps_off[i] as usize;
			if !buf.is_empty() && first + buf.len() != offset {
				queue.write_buffer(&self.caps, first as u64 * 4, bytemuck::cast_slice(buf));
				buf.clear();
			}
			if buf.is_empty() { first = offset; }
			let start = buf.len();
			buf.resize(start + self.caps_len[i], 0);
			self.caps_ok[i] = pack_caps(&cols[i], &mut buf[start..]);
			if !self.caps_ok[i] { buf.truncate(start); }
		}
		if !buf.is_empty() {
			queue.write_buffer(&self.caps, first as u64 * 4, bytemuck::cast_slice(buf));
			buf.clear();
		}
	}

	/// Hold the static rewrite while a tie is away. Placement can still
	/// read the immutable file vertices using the saved domain flags.
	pub fn hold(&mut self, i: usize) -> [bool; 3] {
		self.range_ok.get_mut(i).map_or([false; 3], |r| std::mem::replace(r, [false; 3]))
	}

	/// [PC] b60 T: instance `i` is back at its file place, its static words are right again: `ok` from `hold`.
	pub fn release(&mut self, i: usize, ok: [bool; 3]) {
		self.check_return |= self.move_card && check_on();
		if let Some(r) = self.range_ok.get_mut(i) {
			*r = ok;
		}
	}

	/// Decides whether a job goes to the GPU. A job that stays on the CPU for a range the GPU wrote last turns into a whole-range
	/// rewrite (positions too when the LOD morphs), since the mirror is stale there.
	pub fn route(&mut self, (i, lod, q, moved, all, _): Job, fat: bool, check: bool) -> Job {
		let eligible = self.range_ok[i][lod] && self.caps_ok[i] && (q == 0.0 || (Q_MIN..=1.0).contains(&q));
		if eligible {
			if !check {
				self.dirty[i][lod] = true;
				self.any_dirty = true;
			}
			(i, lod, q, moved, all, true)
		} else {
			self.cpu_job((i, lod, q, moved, all, false), fat)
		}
	}

	/// All CPU routes must refresh a mirror last written by compute.
	pub fn cpu_job(&mut self, (i, lod, q, moved, all, _): Job, fat: bool) -> Job {
		if self.dirty[i][lod] {
			self.dirty[i][lod] = false;
			(i, lod, q, fat, true, false)
		} else {
			(i, lod, q, moved, all, false)
		}
	}

	/// Keep the old upload available until the entire batch fits.
	fn append_moves(&mut self, queue: &GatedQueue, mirror: &[Vertex]) -> u32 {
		let start = self.tasks_cpu.len();
		let budget = (self.task_cap * 8 + 8).saturating_sub(start).min(MOVE_BYTES / 4);
		let packed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
			pack_moves(&mut self.tasks_cpu, &self.moves, mirror, budget)
		})).ok().flatten();
		let Some(count) = packed else {
			self.tasks_cpu.truncate(start);
			let mut bytes = 0;
			for (r, _) in self.moves.drain(..) {
				let offset = (r.start * size_of::<Vertex>()) as u64;
				bytes += r.len() * size_of::<Vertex>();
				queue.write_buffer(&self.vbuf, offset, bytemuck::cast_slice(&mirror[r]));
			}
			profile::span_add("ct_card_fallback_bytes", bytes as f32 * 1e-3);
			return 0;
		};
		let bytes = (self.tasks_cpu.len() - start) * 4;
		profile::span_add("ct_card_bytes", bytes as f32 * 1e-3);
		if stats_on() {
			let st = stats();
			let n: usize = self.moves.iter().map(|(r, _)| r.len()).sum();
			let shifts: usize = self.moves.iter().filter(|(_, p)| matches!(p, Placement::Shift(..))).map(|(r, _)| r.len()).sum();
			st.placements.fetch_add(n as u64, Ordering::Relaxed);
			st.shifts.fetch_add(shifts as u64, Ordering::Relaxed);
			st.placement_bytes.fetch_add(bytes as u64, Ordering::Relaxed);
		}
		self.moves.clear();
		count
	}

	pub fn needs_dispatch(&self, jobs: &[Job], homes: &HashMap<usize, TieHome>, check: bool) -> bool {
		!self.moves.is_empty() || jobs.iter().any(|j| j.5)
			|| (check && self.move_card && (self.check_return || !homes.is_empty()))
	}

	/// Builds the task list of the GPU jobs, uploads it and runs the dispatch; in check mode also compares the written ranges with
	/// the CPU mirror (which the caller has rewritten for every job).
	#[allow(clippy::too_many_arguments)]
	pub fn dispatch(&mut self, device: &wgpu::Device, queue: &GatedQueue, jobs: &[Job], vranges: &[[std::ops::Range<usize>; 3]], mirror: &[Vertex], homes: &HashMap<usize, TieHome>, check: bool) -> u64 {
		self.flush_pending(device, queue);
		self.tasks_cpu.clear();
		self.tasks_cpu.extend([0u32; 8]);
		let mut nt = 0u32;
		let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
		for &(i, lod, q, moved, all, g) in jobs {
			if !g {
				continue;
			}
			let r = vranges[i][lod].clone();
			if r.is_empty() {
				continue;
			}
			let w = crate::physics::vmul(256.0, q);
			let zz = crate::physics::vsub1(256.0, w);
			let flags = moved as u32 | (all as u32) << 1;
			for b in r.start / BLOCK..=(r.end - 1) / BLOCK {
				if !all && !self.qd_block[b] {
					continue;
				}
				let (lo, hi) = (r.start.max(b * BLOCK), r.end.min(b * BLOCK + BLOCK));
				self.tasks_cpu.extend([lo as u32, (hi - lo) as u32, self.caps_off[i], q.to_bits(), w.to_bits(), zz.to_bits(), flags, 0]);
				nt += 1;
			}
			if check { ranges.push(r); }
		}
		if !self.moves.is_empty() {
			nt += self.append_moves(queue, mirror);
		}
		// Held ranges cannot appear in the static or stress jobs. Check all
		// their LODs, even when hidden or written by a CPU colour job.
		if check && self.move_card {
			for &i in homes.keys() {
				ranges.extend(vranges[i].iter().filter(|r| !r.is_empty()).cloned());
			}
		}
		if nt == 0 && !self.check_return && (ranges.is_empty() || !self.move_card) {
			return 0;
		}
		self.tasks_cpu[0] = nt;
		if nt as usize > self.task_cap {
			// Grow; the bind group is rebuilt around the new task buffer.
			self.task_cap = (nt as usize).next_power_of_two();
			self.tasks = device.create_buffer(&wgpu::BufferDescriptor { label: Some("tie rewrite tasks"), size: ((self.task_cap * 8 + 8) * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
			self.rebind(device);
		}
		queue.write_buffer(&self.tasks, 0, bytemuck::cast_slice(&self.tasks_cpu));
		self.pending.store(nt, Ordering::Relaxed);
		self.passes += 1;
		if !check {
			return nt as u64;
		}
		let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("tie rewrite") });
		self.encode(&mut enc);
		let full = std::mem::take(&mut self.check_return) || self.passes % 240 == 1;
		let mut copies: Vec<(std::ops::Range<usize>, u64)> = Vec::new();
		if check {
			let vsz = std::mem::size_of::<Vertex>();
			let list: Vec<std::ops::Range<usize>> = if full { vec![0..mirror.len()] } else { ranges };
			let total: usize = list.iter().map(|r| r.len() * vsz).sum();
			if self.stage.as_ref().is_none_or(|s| s.1 < total) {
				let cap = total.next_power_of_two().max(1 << 16);
				self.stage = Some((device.create_buffer(&wgpu::BufferDescriptor { label: Some("tie rewrite check"), size: cap as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false }), cap));
			}
			let stage = &self.stage.as_ref().unwrap().0;
			let mut at = 0u64;
			for r in list {
				let bytes = (r.len() * vsz) as u64;
				enc.copy_buffer_to_buffer(&self.vbuf, (r.start * vsz) as u64, stage, at, bytes);
				copies.push((r, at));
				at += bytes;
			}
		}
		queue.sync().submit([enc.finish()]);
		if check {
			let st = stats();
            let Some((stage,capacity))=self.stage.take() else {return nt as u64;};
			stage.slice(..).map_async(wgpu::MapMode::Read, |_| {});
			let _w = crate::runlog::waiting("the GPU's tie build for its check (tiegpu)");
            let Some(data)=crate::viewer::gpu_lost::poll(&device, crate::viewer::gpu_errors::read_wait()).ok()
                .and_then(|_|stage.slice(..).get_mapped_range().ok()) else {
                static WARN:std::sync::Once=std::sync::Once::new();
                WARN.call_once(||eprintln!("tiegpu: readback failed, skipping comparison"));
                return nt as u64;
            };
			let vsz = std::mem::size_of::<Vertex>();
			let mut bad_v = st.mirror_bad.swap(0, Ordering::Relaxed);
			let mut checked = 0u64;
			for (r, at) in &copies {
				let got: &[Vertex] = bytemuck::cast_slice(&data[*at as usize..*at as usize + r.len() * vsz]);
				for (k, (g, m)) in got.iter().zip(&mirror[r.clone()]).enumerate() {
					checked += 1;
					if bytemuck::bytes_of(g) != bytemuck::bytes_of(m) {
						bad_v += 1;
						if st.bad_v.load(Ordering::Relaxed) + bad_v <= 12 {
							eprintln!("tiegpu_check: vertex {} differs: gpu {:?} / cpu {:?}", r.start + k, bytemuck::cast_slice::<u8, u32>(bytemuck::bytes_of(g)), bytemuck::cast_slice::<u8, u32>(bytemuck::bytes_of(m)));
						}
					}
				}
			}
			drop(data);
			stage.unmap();
            self.stage=Some((stage,capacity));
			st.checked_v.fetch_add(checked, Ordering::Relaxed);
			st.bad_v.fetch_add(bad_v, Ordering::Relaxed);
			if bad_v > 0 {
				st.bad_passes.fetch_add(1, Ordering::Relaxed);
			}
			if full {
				st.full_checks.fetch_add(1, Ordering::Relaxed);
			}
		}
		nt as u64
	}

	/// The last pass was never encoded into a frame (the frame was dropped): run it now, before anything else writes the tie vertices
	/// or its task buffer is reused (`cull_ties` calls this first).
	pub fn flush_pending(&self, device: &wgpu::Device, queue: &GatedQueue) {
		if self.pending.load(Ordering::Relaxed) > 0 {
			let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("tie rewrite") });
			self.encode(&mut enc);
			queue.sync().submit([enc.finish()]);
		}
	}

	/// Records the compute pass of the tasks uploaded by the last `dispatch` (first thing in the frame's encoder, before any pass that reads the tie vertices).
	pub fn encode(&self, enc: &mut wgpu::CommandEncoder) {
		let nt = self.pending.swap(0, Ordering::Relaxed);
		if nt == 0 {
			return;
		}
		let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("tie rewrite"), timestamp_writes: crate::viewer::passtime::cw("tie rewrite") });
		pass.set_pipeline(&self.pipeline);
		pass.set_bind_group(0, &self.bind, &[]);
		pass.dispatch_workgroups(nt.min(65535), nt.div_ceil(65535), 1);
	}

	fn rebind(&mut self, device: &wgpu::Device) {
		self.bind = Self::make_bind(device, &self.bgl, &self.vbuf, &self.stat, &self.caps, &self.tasks);
	}

	/// Counters for one pass.
	pub fn note_pass(&self, instances: usize, draws: usize, jobs: &[Job], vranges: &[[std::ops::Range<usize>; 3]], tasks: u64) {
		if !stats_on() {
			return;
		}
		let st = stats();
		let (mut a, mut m, mut gj, mut rv, mut wv, mut grv, mut gwv) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
		for &(i, lod, _, moved, all, g) in jobs {
			let len = vranges[i][lod].len() as u64;
			let work = if all { len } else { self.qn[i][lod] as u64 };
			a += all as u64;
			m += moved as u64;
			rv += len;
			wv += work;
			if g {
				gj += 1;
				grv += len;
				gwv += work;
			}
		}
		st.inst.fetch_add(instances as u64, Ordering::Relaxed);
		st.draws.fetch_add(draws as u64, Ordering::Relaxed);
		st.jobs.fetch_add(jobs.len() as u64, Ordering::Relaxed);
		st.gpu_jobs.fetch_add(gj, Ordering::Relaxed);
		st.all_jobs.fetch_add(a, Ordering::Relaxed);
		st.moved_jobs.fetch_add(m, Ordering::Relaxed);
		st.range_v.fetch_add(rv, Ordering::Relaxed);
		st.work_v.fetch_add(wv, Ordering::Relaxed);
		st.gpu_range_v.fetch_add(grv, Ordering::Relaxed);
		st.gpu_work_v.fetch_add(gwv, Ordering::Relaxed);
		st.tasks.fetch_add(tasks, Ordering::Relaxed);
		let n = st.passes.fetch_add(1, Ordering::Relaxed) + 1;
		if n % 300 == 0 {
			let g = |a: &AtomicU64| a.load(Ordering::Relaxed);
			eprintln!(
				"tiegpu: {} passes, per pass: instances {}, draws {}, jobs {:.1} (gpu {:.1}, whole-range {:.1}, moved {:.1}), vertices in ranges {:.0} (gpu {:.0}), worked {:.0} (gpu {:.0}), tasks {:.1}",
				n,
				g(&st.inst) / n,
				g(&st.draws) / n,
				g(&st.jobs) as f64 / n as f64,
				g(&st.gpu_jobs) as f64 / n as f64,
				g(&st.all_jobs) as f64 / n as f64,
				g(&st.moved_jobs) as f64 / n as f64,
				g(&st.range_v) as f64 / n as f64,
				g(&st.gpu_range_v) as f64 / n as f64,
				g(&st.work_v) as f64 / n as f64,
				g(&st.gpu_work_v) as f64 / n as f64,
				g(&st.tasks) as f64 / n as f64
			);
			if self.move_card {
				eprintln!("move_card: per pass {:.0} vertices ({:.0} from translations), {:.0} bytes",
					g(&st.placements) as f64 / n as f64, g(&st.shifts) as f64 / n as f64, g(&st.placement_bytes) as f64 / n as f64);
			}
			if check_on() {
				eprintln!("tiegpu_check: {} vertices compared, {} MISMATCHES in {} passes, {} full-buffer compares", g(&st.checked_v), g(&st.bad_v), g(&st.bad_passes), g(&st.full_checks));
			}
		}
	}

	/// Check mode only: extra whole-range jobs with random Q (0, 1, tiny, near 1, anything) on fat ranges that are not drawn this
	/// frame, so the position and fat-colour kernels are compared on Q values the replay never produces. The caller marks them
	/// stale (Q = NaN, not full) so their next real pick rewrites them.
	pub fn stress_jobs(&mut self, tie_lod: &[u8], fat: &[[bool; 3]], n: usize) -> Vec<Job> {
		let mut next = || {
			self.rng ^= self.rng << 13;
			self.rng ^= self.rng >> 7;
			self.rng ^= self.rng << 17;
			self.rng
		};
		let mut out: Vec<Job> = Vec::new();
		for _ in 0..n * 8 {
			if out.len() >= n {
				break;
			}
			let (i, lod) = ((next() % fat.len() as u64) as usize, (next() % 3) as usize);
			if !fat[i][lod] || tie_lod[i] as usize == lod || !self.range_ok[i][lod] || !self.caps_ok[i] || out.iter().any(|j| j.0 == i && j.1 == lod) {
				continue;
			}
			let r = next();
			let q = match r % 6 {
				0 => 0.0,
				1 => 1.0,
				2 => Q_MIN * (1.0 + (r >> 8 & 0xffff) as f32 / 65536.0),
				3 => 1.0 - (r >> 8 & 0xffff) as f32 / 65536.0 * 1e-3,
				_ => (next() >> 40) as f32 / (1u64 << 24) as f32,
			};
			if q != 0.0 && !(Q_MIN..=1.0).contains(&q) {
				continue;
			}
			out.push((i, lod, q, true, true, true));
		}
		out
	}

	/// `tag_ice` on a scene whose tie buffer the GPU wrote: only the ice mark (light w) of the changed vertices goes up; the rest of
	/// the mirror is stale.
	pub fn dirty_mirror(&self) -> bool {
		self.any_dirty
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn both_tie_kernels_validate() {
		for moves in [false, true] {
			let source = kernel_source(moves);
			let module = naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
			naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
				.validate(&module).expect("tie rewrite validates");
		}
	}

	#[test]
	fn move_headers_share_the_static_dispatch_and_index_only_their_payload() {
		let mut mirror = vec![Vertex::zeroed(); 70];
		mirror[65].pos = [1., -0., 3.];
		mirror[67].normal = [4., 5., 6.];
		let moves = [
			(1..66, Placement::Positions),
			(66..67, Placement::Shift([10., 20., 30.], 0.25)),
			(67..68, Placement::PositionsAndNormals),
		];
		let mut words = vec![43u32; 16]; // header and one static job
		let budget = 4 * 8 + 65 * 3 + 6;
		assert_eq!(pack_moves(&mut words, &moves, &mirror, budget - 1), None);
		assert_eq!(words, [43; 16]);
		assert_eq!(pack_moves(&mut words, &moves, &mirror, budget), Some(4));
		assert_eq!(words.len(), 16 + budget);
		assert_eq!(&words[16..24], &[1, 64, 0, 0, 0, 0, 8, 48]);
		assert_eq!(&words[24..32], &[65, 1, 0, 0, 0, 0, 8, 240]);
		assert_eq!(&words[34..38], &[10., 0.25, 20., 30.].map(f32::to_bits));
		assert_eq!(&words[38..40], &[4, 0]);
		assert_eq!(&words[46..48], &[16, 243]);
		assert_eq!(&words[240..243], &mirror[65].pos.map(f32::to_bits));
		assert_eq!(&words[246..249], &mirror[67].normal.map(f32::to_bits));
	}

	#[test]
	fn stream_domains_and_slot_layouts() {
		let (w, ok) = stat_words([1.0, -2.5, 300.0], [0.0, 0.5, -1.0], ([3, 63, 7], true), true, 64);
		assert!(ok);
		assert_eq!(&w[..6], &[1.0f32.to_bits(), (-2.5f32).to_bits(), 300.0f32.to_bits(), 0, 0.5f32.to_bits(), (-1.0f32).to_bits()]);
		assert_eq!(w[6], 3 | 63 << 16);
		assert_eq!(w[7], 7 | 1 << 30 | 1 << 31);
		let slot = |x, fat, n| stat_words([1.0; 3], [0.0; 3], ([x; 3], fat), false, n);
		assert!(!slot(64, false, 64).1);
		assert!(slot(65535, true, 65536).1);
		assert!(!slot(65536, true, 65537).1);
		let (w, ok) = slot(70000, false, 70001);
		assert!(ok);
		assert_eq!(&w[6..], &[70000, 0]);
		assert!(!stat_words([1e-30, 0.0, 0.0], [0.0; 3], ([0; 3], false), false, 64).1);
	}

	#[test]
	fn changed_streams_must_fit_the_original_upload() {
		let mut words = [0; 2];
		assert!(pack_caps(&[[1.5, 2.0, 255.0, 128.0]; 2], &mut words));
		assert_eq!(words, [0xff0201; 2]);
		assert!(!pack_caps(&[[0.0; 4]; 3], &mut words));
		assert!(!pack_caps(&[[f32::NAN; 4]; 2], &mut words));
		assert!(!pack_caps(&[[256.0; 4]; 2], &mut words));
	}
}

fn moves_enabled(device: &wgpu::Device) -> bool {
	let lim = device.limits();
	let size = (MOVE_BYTES + (INITIAL_TASKS + 1) * 32) as u64;
	crate::devtune::f32("move_card", 1.) > 0.5 && size <= lim.max_storage_buffer_binding_size as u64 && size <= lim.max_buffer_size
}

fn kernel_source(moves: bool) -> String {
	let place = if moves { include_str!("gpu/culling/move_card.wgsl") } else { "" };
	[WGSL, place, REWRITE.trim_start_matches('\n')].concat()
}

fn build_kernel(device:&wgpu::Device, moves: bool)->(wgpu::BindGroupLayout,wgpu::ComputePipeline) {
		let label = if moves { "tie rewrite moves" } else { "tie rewrite" };
		let source = crate::devtune::wgsl(label, kernel_source(moves).into());
		let module = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source) });
		let entry = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }, count: None };
		let bgl = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some("tie rewrite"), entries: &[entry(0, false), entry(1, true), entry(2, true), entry(3, true)] });
		let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("tie rewrite"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
		let pipeline = crate::viewer::registry::compute(&device, &wgpu::ComputePipelineDescriptor { label: Some("tie rewrite"), layout: Some(&pl), module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
    (bgl,pipeline)
}

pub(in crate::viewer) fn boot(device:&wgpu::Device) {
    if wanted() && device.limits().max_storage_buffers_per_shader_stage>=4 { let _=build_kernel(device, moves_enabled(device)); }
}
