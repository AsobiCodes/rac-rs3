//! [PC] [P88 MEMORY] The graphics card's memory (no retail counterpart). Players' cards have 6 to 24 GB; a level's lighting packet with its pages
//! takes up to 2.5 GB. `now` = what Windows lets this program have on the card and what it uses; studio/winner.rs `choose` picks the size of the
//! pages by it BEFORE they are loaded. `report` = one log line per level by kind.
//! Tests: `RAC_VRAM_GB=N` acts as a card of N GB, here and as a real limit in our copy of wgpu-hal (vulkan/device.rs `rac_pretended`).
use std::collections::BTreeMap;
mod budget;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Kept free when a level's pages are chosen: moving bodies, effects, the upscaler, the pictures in the size of the screen.
///
/// A third of the room inside our own blocks is taken off once a level was left: after a planet change the allocator keeps blocks of 256 MB with little in them (8 GB card:
/// 3 GB), which Windows counts as used, and what comes after the packet are small things that go in there. The large pages get blocks of their own.
pub fn reserve(d: &wgpu::Device) -> usize {
	let sizes = PIXELS.load(Ordering::Relaxed);
	let input = sizes as u32;
	let display = (sizes >> 32) as u32;
	// A 6 GB card (5.5 GB for us): 1.6 to 1.9 GB came after the packet on Marcadia and Veldin, the map was loaded again 10 s into the game with the smallest pages and
	// the game stood for 11.6 s. These pages at once.
	let small = crate::devtune::f32("vram_small", 1.) > 0.5 && now().is_some_and(|c| c.budget < 6_600_000_000);
	// Window creation can still report the smaller startup surface. The
    // low-water mark must stay free *after* admitting live pose/effect buffers.
    // Budget it only on a fresh auto choice, never during an emergency reload.
    let margin=if small && wanted().is_none() && crate::devtune::f32("room_margin",0.)>0.5 {
        LOW as usize
    } else {0};
	let fit = small && wanted().is_none() && least() == 0 && budget::enabled();
	let screen = (if fit { input.max(display) } else { input }) as usize * 72;
	let safety = if fit { budget::battle_margin(margin, LOW as usize) } else { margin };
	let full = 1_350_000_000 + screen + if small { 600_000_000 + safety } else { 0 };
	// The level in play is loaded again because the card ran short: what the reserve is for lies on the card already and is counted in `used`. Taken
	// off a second time it gave a 6 GB card the smallest pages with 1.1 GB free. Only the packet's own pictures are made anew.
	if least() > 0 && crate::devtune::f32("vram_again", 1.) > 0.5 {
		return LEAST + screen;
	}
	// The first level: all of it (a real 6 GB card ended 104 MB over its budget with a part taken off).
	if !LEFT.load(Ordering::Acquire) {
		return full;
	}
	let inside = d.generate_allocator_report().map_or(0, |r| r.total_reserved_bytes.saturating_sub(r.total_allocated_bytes)) as usize;
	// A partly occupied slab cannot generally accommodate one large texture.
	let credit = if fit { (inside / 3).min(128 << 20) } else { inside / 3 };
	full.saturating_sub(credit).max(LEAST)
}
static LEFT: AtomicBool = AtomicBool::new(false);
const LEAST: usize = 400_000_000;
static PIXELS: AtomicU64 = AtomicU64::new((2560 * 1440) * ((1 << 32) + 1));
/// The window's size, before a level's pages are chosen.
pub fn window(render: (u32, u32), output: (u32, u32)) {
	let pixels = budget::pixels(render, output);
	PIXELS.store(pixels, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug)]
pub struct Card {
	/// What this program may use at the moment (bytes), and what it uses.
	pub budget: u64,
	pub used: u64,
}

fn limit() -> Option<u64> {
	static N: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
	*N.get_or_init(|| {
		let gb = std::env::var("RAC_VRAM_GB").ok()?.trim().parse::<f64>().ok()?;
		(gb > 0.5).then(|| (gb * 0.87 * 1_073_741_824.0) as u64)
	})
}

/// Tests: `RAC_VRAM_SHRINK=N`: Windows takes N MB of the budget away 8 s after the first level is in (seen on the laptop: 197 MB).
fn shrunk() -> u64 {
	static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
	let n = *N.get_or_init(|| std::env::var("RAC_VRAM_SHRINK").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0) * 1_000_000);
	if CHOSEN.load(Ordering::Acquire) { n } else { 0 }
}
static CHOSEN: AtomicBool = AtomicBool::new(false);

/// A test acts as if the card were smaller.
pub fn pretended() -> bool {
	limit().is_some()
}

/// The card with the most memory of its own (the one the game draws on). None: not known on this system, the full size is tried first.
pub fn now() -> Option<Card> {
	Some(cut(ask()?))
}

/// The card's own memory as built (bytes), not what is free of it. None: not known on this system.
pub fn size() -> Option<u64> {
	#[cfg(windows)]
	// SAFETY: a plain call on a live object.
	let n = unsafe { adapter()?.GetDesc1().ok()?.DedicatedVideoMemory as u64 };
	#[cfg(not(windows))]
	let n = adapter().map(|_| 0)?;
	Some(limit().map_or(n, |l| n.min((l as f64 / 0.87) as u64)))
}

/// With what the tests take away.
fn cut(c: Card) -> Card {
	Card { budget: limit().map_or(c.budget, |n| n.min(c.budget)).saturating_sub(shrunk()), used: c.used }
}

#[cfg(windows)]
type Adapter = windows::Win32::Graphics::Dxgi::IDXGIAdapter3;
#[cfg(not(windows))]
type Adapter = ();

fn ask() -> Option<Card> {
	query(&adapter()?)
}

#[cfg(windows)]
fn adapter() -> Option<Adapter> {
	use windows::Win32::Graphics::Dxgi::*;
	use windows::core::Interface;
	// SAFETY: plain DXGI calls on objects made and dropped here.
	unsafe {
		let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
		let best = (0..16)
			.map_while(|i| f.EnumAdapters1(i).ok())
			.filter_map(|a| Some((a.GetDesc1().ok()?.DedicatedVideoMemory, a)))
			.max_by_key(|(n, _)| *n)?
			.1;
		best.cast::<Adapter>().ok()
	}
}

#[cfg(windows)]
fn query(a: &Adapter) -> Option<Card> {
	use windows::Win32::Graphics::Dxgi::*;
	// SAFETY: a plain call on a live object, into a struct of this frame.
	unsafe {
		let mut m = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
		a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut m).ok()?;
		(m.Budget > 0).then_some(Card { budget: m.Budget, used: m.CurrentUsage })
	}
}
#[cfg(not(windows))]
fn adapter() -> Option<Adapter> {
	None
}
#[cfg(not(windows))]
fn query(_: &Adapter) -> Option<Card> {
	None
}

static STEP: AtomicU32 = AtomicU32::new(0);
static SLOW: AtomicU32 = AtomicU32::new(0);

static WANTED: AtomicU32 = AtomicU32::new(0);
/// The player's own choice: a step for every level (None: by the card's memory). A card that runs out still gets the next smaller one.
pub fn want(step: Option<u32>) {
	WANTED.store(step.map_or(0, |s| s + 1), Ordering::Release);
}
pub fn wanted() -> Option<u32> {
	WANTED.load(Ordering::Acquire).checked_sub(1)
}

/// The page step the level in the renderer was loaded with (0 = full size), for the menu's row.
pub fn step() -> u32 {
	STEP.load(Ordering::Acquire)
}
pub fn chosen(step: u32) {
	STEP.store(step, Ordering::Release);
	SHRINK.store(false, Ordering::Release);
	watch();
}

/// Less than this free, twice within a second: one step smaller now. After a failed upload buffer the graphics layer gives the card up for good.
const LOW: u64 = 220_000_000;
static SHRINK: AtomicBool = AtomicBool::new(false);
static LEAST_STEP: AtomicU32 = AtomicU32::new(0);

/// The smallest step the level in play may be loaded with (it ran short at the one before); 0 again when the level is left.
pub fn least() -> u32 {
	LEAST_STEP.load(Ordering::Acquire)
}
pub fn level_left() {
	LEFT.store(true, Ordering::Release);
	LEAST_STEP.store(0, Ordering::Release);
	SHRINK.store(false, Ordering::Release);
}
/// An allocation failed (gpu_errors.rs).
pub fn ran_out() {
	SHRINK.store(true, Ordering::Release);
}
/// Render thread, every picture: true = load the level's pages again, one step smaller. Never past the last step.
pub fn take_shrink(steps: u32) -> bool {
	if !SHRINK.swap(false, Ordering::AcqRel) || step() >= steps {
		return false;
	}
	LEAST_STEP.store(step() + 1, Ordering::Release);
	true
}

fn watch() {
	static ONCE: std::sync::Once = std::sync::Once::new();
	ONCE.call_once(|| {
		let _ = std::thread::Builder::new().name("vram-watch".into()).spawn(|| {
			let mut low = 0;
			let mut changed: Option<std::time::Instant> = None;
			// One object for the whole run: a new one twice a second woke the overlays that hook them. After a driver reset it is made anew.
			let mut card = adapter();
			let (mut lost, mut told) = (0u64, false);
			loop {
				let Some(c) = card.as_ref().and_then(query).or_else(|| {
					card = adapter();
					card.as_ref().and_then(query)
				}) else {
					// No answer (a driver that starts anew): asked again, at most every 5 s. This net has to last as long as the game.
					if cfg!(not(windows)) { return; }
					if lost == 0 { eprintln!("memory: the card does not say what is free, asked again"); }
					lost += 1;
					low = 0;
					std::thread::sleep(std::time::Duration::from_millis((500 * lost).min(5000)));
					continue;
				};
				lost = 0;
				let c = cut(c);
				// Another part of the map comes in play: its scene (up to 0.9 GB) lies beside the old one for a moment. That want ends by itself; the map
				// loaded again with the smallest pages stood still for 16 s (6 GB card). An allocation that fails still counts (`ran_out`).
				if crate::vram_stores::changing() { changed = Some(std::time::Instant::now()); }
				let passing = changed.is_some_and(|t| t.elapsed().as_secs_f32() < 4.) && crate::devtune::f32("vram_patient", 1.) > 0.5;
				if !passing { told = false; }
				if passing && !told && c.budget.saturating_sub(c.used) < LOW { told = true; eprintln!("memory: only {} MB free while a scene comes in, waited for", c.budget.saturating_sub(c.used) / 1_000_000); }
				low = if c.budget.saturating_sub(c.used) < LOW && !passing { low + 1 } else { 0 };
				if low == 2 {
					eprintln!("memory: only {} MB free on the card, page step {}", c.budget.saturating_sub(c.used) / 1_000_000, step());
					ran_out();
				}
				std::thread::sleep(std::time::Duration::from_millis(500));
			}
		});
	});
}

/// The fast renderer did not start for this level even with the smallest pages.
pub fn slow(level: usize) {
	SLOW.store(level as u32 + 1, Ordering::Release);
	eprintln!("memory: map {level}: not enough graphics memory for the new renderer, the slow one draws this level");
}
/// Once per event: the level the player has to be told about.
pub fn take_slow() -> Option<usize> {
	match SLOW.swap(0, Ordering::AcqRel) {
		0 => None,
		n => Some(n as usize - 1),
	}
}

/// The card's memory by kind, the largest first: "card X of Y MB, ours ... by kind ...".
pub fn kinds(d: &wgpu::Device) -> String {
	let card = now().map_or(String::new(), |c| format!("card {} of {} MB, ", c.used / 1_000_000, c.budget / 1_000_000));
	let Some(r) = d.generate_allocator_report() else { return card };
	let mut kinds: BTreeMap<String, (u64, u32)> = BTreeMap::new();
	for a in &r.allocations {
		let e = kinds.entry(a.name.clone()).or_default();
		e.0 += a.size;
		e.1 += 1;
	}
	let mut list: Vec<_> = kinds.into_iter().collect();
	list.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
	let text: Vec<String> = list.iter().take_while(|(_, (n, _))| *n >= 10_000_000).map(|(k, (n, c))| format!("{} {} ({c})", if k.is_empty() { "-" } else { k }, n / 1_000_000)).collect();
	// A partly used block and a block held open for reuse need different cures.
	let mut gaps = BTreeMap::<u64, (u64, usize)>::new();
	for block in &r.blocks {
		let used: u64 = r.allocations[block.allocations.clone()].iter().map(|a| a.size).sum();
		let free = block.size.saturating_sub(used);
		if free > 0 {
			let group = gaps.entry(block.size).or_default();
			group.0 += free;
			group.1 += 1;
		}
	}
	let sizes = gaps.iter().filter(|(_, (n, _))| *n >= 1_000_000)
		.map(|(size, (n, count))| format!("{} MB in {count} x {} MiB", n / 1_000_000, size >> 20))
		.collect::<Vec<_>>().join(", ");
	let held = wgpu::hal::vulkan::rac_pools::HELD.load(Ordering::Relaxed) / 1_000_000;
	let slack = r.total_reserved_bytes.saturating_sub(r.total_allocated_bytes) / 1_000_000;
	format!("{card}ours {} MB in blocks of {} MB, by kind in MB (number): {} | gaps {slack} MB ({sizes}), kept allocations {held} MB", r.total_allocated_bytes / 1_000_000, r.total_reserved_bytes / 1_000_000, text.join(", "))
}

/// Some seconds after a level is in: one line.
pub fn report(d: &wgpu::Device, level: usize) {
	let d = d.clone();
	let _ = std::thread::Builder::new().name("vram-report".into()).spawn(move || {
		std::thread::sleep(std::time::Duration::from_secs(8));
		CHOSEN.store(true, Ordering::Release);
		eprintln!("memory: level {level}: {}", kinds(&d));
	});
}

/// The memory of the graphics card the game will use, in MB, before a device is made.
pub fn card_memory_mb() -> Option<u64> {
	#[cfg(windows)]
	return crate::viewer::fgen::sl_card::preferred_mb();
	#[cfg(not(windows))]
	None
}

/// How fast that card is: 3 = about an RTX 4080 or faster, 2 = about an RTX 4070, 1 = the rest and every unknown card.
pub fn card_class() -> u8 {
	#[cfg(windows)]
	return crate::viewer::fgen::sl_card::preferred_name().map_or(1, crate::viewer::upscale::first_choice::class);
	#[cfg(not(windows))]
	1
}
