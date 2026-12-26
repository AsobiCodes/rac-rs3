//! The new scenery is solid for the player: a hand on the last step of the hero's motion. The game moves him and pushes him out of its own
//! walls first; then he is kept out of the new bodies (`rac_engine::solid`) and the game's own walls have the last word.
use crate::cam3_hand::rd3;
use crate::modcam_pose::V3;
use ee_oracle::cpu::Cpu;
use ee_oracle::hs_reloc::{Reloc, RelocHand};
use rac_engine::input::kbm::Sit;
use rac_engine::solid::{Face, live, plan, push::Who};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};

/// Pushes the hero's capsule out of walls after a step; one copy a level, one address in it differs.
const SPEC: &str = "reloc hero_settle entry 0x4de498 len 0xc4\nmhash 0x8bdfa5d6cc923a83\nmask 0x38 0x3ffffff\n";
const FEET: u32 = 0x1a_4c60;
const UP: u32 = 0x1a_4c00;
const RADIUS: u32 = 0x1a_4e64;

fn reloc() -> &'static Reloc {
	static R: OnceLock<Reloc> = OnceLock::new();
	R.get_or_init(|| Reloc::parse(SPEC).expect("the settle spec parses"))
}
/// Before the recompiled table is built.
pub fn register() {
	static HAND: RelocHand = RelocHand { name: "solid_settle", reloc, est: 60, f: settle };
	ee_oracle::rec::register_reloc_hand(&HAND);
}

static IN: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
	fn drop(&mut self) {
		IN.store(false, SeqCst);
	}
}
/// Where the hero came to last: level, field, feet; and whether he is in a body that he did not walk into.
static LAST: Mutex<Option<(usize, u64, V3, bool)>> = Mutex::new(None);

/// He walks on his own feet: no film, no vehicle, no ride, no giant, no wall he walks on with magnet boots.
fn walks(c: &mut Cpu) -> Option<f32> {
	let r = f32::from_bits(c.mem.rd32(RADIUS));
	let ram = &c.mem.ram;
	(matches!(crate::situation::of(ram), Sit::Foot | Sit::Clank) && !crate::omni_bind::cutscene(ram) && rd3(&c.mem, UP)[2] > 0.95 && (0.1..1.).contains(&r)).then_some(r)
}

/// The log's line with the mean and the highest time of 200 steps.
fn note_cost(ns: u64) {
	static SUM: Mutex<(u64, u64, u64)> = Mutex::new((0, 0, 0));
	let mut s = SUM.lock().unwrap_or_else(|e| e.into_inner());
	*s = (s.0 + 1, s.1 + ns, s.2.max(ns));
	if s.0 == 200 {
		eprintln!("solid: 200 steps, mean {:.2} us, highest {:.1} us", s.1 as f32 / 200e3, s.2 as f32 / 1e3);
		*s = (0, 0, 0);
	}
}

fn settle(c: &mut Cpu) -> bool {
	if !live::on() || IN.swap(true, SeqCst) {
		return false;
	}
	let _g = Guard;
	let level = c.mem.rd32(crate::addrs::CUR_LEVEL) as usize;
	let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
	if !live::reach(level, || crate::cam_mobys::things(&c.mem.ram).into_iter().map(|t| t.1).collect()) {
		*last = None;
		return false;
	}
	let Some((walls, away)) = live::walls(level) else { return false };
	let Some(r) = walks(c) else {
		*last = None;
		return false;
	};
	let entry = c.pc;
	c.call(entry);
	let field = crate::cam3_hand::field();
	let feet = rd3(&c.mem, FEET);
	let from = last.filter(|l| l.0 == level && field.wrapping_sub(l.1) <= 1).map(|l| (l.2, l.3));
	let log = rac_engine::devtune::f32("solid_log", 0.) > 0.5;
	let clock = log.then(std::time::Instant::now);
	let (who, gone) = (Who::new(r), |b| away.contains(&b));
	// The walls are new, or the game put him here (a save, a film, a lift, a door): no wall closes round him. He walks out, then they count.
	let inside = from.is_none_or(|f| f.1) && walls.within(feet, who, &gone);
	let to = if inside { None } else { walls.step(from.map(|f| f.0), feet, who, &gone) };
	if let Some(t) = clock {
		note_cost(t.elapsed().as_nanos() as u64);
	}
	if let Some(to) = to {
		c.mem.wr32(FEET, to[0].to_bits());
		c.mem.wr32(FEET + 4, to[1].to_bits());
		c.call(entry);
		if log {
			eprintln!("solid: field {field} {feet:.2?} -> {to:.2?} -> {:.2?} state {:#x}", rd3(&c.mem, FEET), c.mem.rd32(0x1a_71a4));
		}
	}
	*last = Some((level, field, rd3(&c.mem, FEET), inside));
	true
}

/// `--solid-scan`: the planner of a level load on whole maps, without a window or a game. Writes only what comes out of it: the places of
/// the floor (`mN_C.map`) and their list (`mN_C.txt`).
pub fn scan(iso: &str, maps: &str, out: &str) {
	for id in maps.split(',').filter_map(|m| m.trim().parse::<usize>().ok()) {
		let Ok((l, raw)) = rac_formats::rc3::level::load_level_image(iso, id) else { eprintln!("scan: no level {id}"); continue };
		let n = rac_formats::rc2::level::chunk_blocks(&raw).map_or(1, |b| b.len().max(1));
		// Things the player goes to, one "class x y z" a line, taken from a save.
		let must: Vec<V3> = std::fs::read_to_string(format!("{out}/m{id}.must")).unwrap_or_default().lines().filter_map(|l| {
			let v: Vec<f32> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
			v.try_into().ok()
		}).collect();
		for chunk in 0..n {
			let Some(c) = crate::veg::collision_cached(&l, &raw, chunk) else { eprintln!("scan: map {id}.{chunk}: no collision"); continue };
			let coll: Vec<Face> = c.tris.iter().map(|t| (t.v, t.kind)).collect();
			let ways = plan::Ways::new(coll.iter());
			let t0 = std::time::Instant::now();
			let Some(s) = rac_engine::viewer::studio::bodies(id, chunk, &ways) else { eprintln!("scan: map {id}.{chunk}: no scenery"); continue };
			let t = std::time::Instant::now();
			eprintln!("scan: bodies made in {:.2} s", t0.elapsed().as_secs_f32());
			let p = plan::build(&coll, &s, &must);
			let r = &p.report;
			let name = |b: &u32| s.bodies[*b as usize].id;
			let mut places: Vec<_> = r.places.iter().collect();
			places.sort_by(|a, b| b.area.total_cmp(&a.area));
			let head = format!("scan: map {id}.{chunk}: {} bodies, {} triangles near floors, collision {}, things {}; {:.2} s, floors {}, posts {} -> {}, exits {}; places {} ({:.0} m2), opened {}",
				s.bodies.len(), s.tris, coll.len(), must.len(), t.elapsed().as_secs_f32(), r.floors, r.posts, p.posts.all.len(), p.exits.all.len(), places.len(), places.iter().map(|p| p.area).sum::<f32>(), r.opened.len());
			eprintln!("{head}");
			let Ok(mut f) = std::fs::File::create(format!("{out}/m{id}_{chunk}.txt")) else { continue };
			let _ = writeln!(f, "{head}");
			for x in places {
				let mut b = x.bodies.clone();
				b.sort_by_key(|e| std::cmp::Reverse(e.1));
				let _ = writeln!(f, "place {:.1?} area {:.2} deep {:.2} bodies {:?}", x.at, x.area, x.depth, b.iter().take(6).map(|e| (name(&e.0), e.1)).collect::<Vec<_>>());
			}
			for (at, why, b) in &r.opened {
				let _ = writeln!(f, "open {at:.1?} {why}: {:?}", b.iter().map(name).collect::<Vec<_>>());
			}
			// Places where a player stood in his saves ("file x y z" a line): none of them may be in a wall.
			for l in std::fs::read_to_string(format!("{out}/m{id}.stood")).unwrap_or_default().lines() {
				let v: Vec<f32> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
				let Ok(at) = V3::try_from(v) else { continue };
				if let Some(to) = p.step(None, at, Who::new(0.45), &|_| false) {
					let _ = writeln!(f, "stood in a wall: {l} -> {to:.2?}");
				}
			}
			crate::solid_whose::write(&l, &raw, chunk, &s.bodies, r, out);
			let mut m = Vec::with_capacity(r.map.len() * 16);
			for (v, s) in &r.map {
				v.iter().for_each(|c| m.extend(c.to_le_bytes()));
				m.extend(u32::from(*s).to_le_bytes());
			}
			let _ = std::fs::write(format!("{out}/m{id}_{chunk}.map"), m);
		}
	}
}
