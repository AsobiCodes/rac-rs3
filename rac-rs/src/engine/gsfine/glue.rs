//! Between the console's GS thread and the fine picture: the switch, the window's device, the pictures and the log.
use super::draw::Fine;
use super::gpu::Kit;
use super::{FinePic, Shown, choice};
use crate::gsfull::gs::Gs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// So long after the last finer picture the pipelines are kept.
const KEPT: Duration = Duration::from_secs(30);
/// Fields the card may be behind: a slow card slows the game then, in place of a line that only grows (each field holds its vertices, 5 to 10 MB).
pub(super) const BEHIND: usize = 2;

const TEXT: &str = include_str!("fine.wgsl");

/// The window's device (a new one after a lost card).
pub(super) static WINDOW: Mutex<Option<(wgpu::Device, wgpu::Queue)>> = Mutex::new(None);

/// viewer/gpu/setup.rs: the device the window draws with; the fine picture is a texture of it.
pub fn window(dev: &wgpu::Device, q: &wgpu::Queue) {
	*WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = Some((dev.clone(), q.clone()));
}

/// The optional device feature the blends want (without it they read a copy of the target: right, slower).
pub fn features(a: &wgpu::Adapter) -> wgpu::Features {
	a.features() & wgpu::Features::DUAL_SOURCE_BLENDING
}

/// `RAC_PS2_DUMP=DIR,N` (find out): the first N fields drawn finely, as files a test program can draw again.
fn dump() -> Option<&'static (String, u64)> {
	static D: std::sync::OnceLock<Option<(String, u64)>> = std::sync::OnceLock::new();
	D.get_or_init(|| {
		let v = std::env::var("RAC_PS2_DUMP").ok()?;
		let (d, n) = v.rsplit_once(',')?;
		Some((d.to_string(), n.trim().parse().ok()?))
	})
	.as_ref()
}

pub(super) type Made = Arc<Mutex<Option<Kit>>>;

/// The fine picture's share of the GS thread.
#[derive(Default)]
pub struct Glue {
	fine: Option<Fine>,
	dev: Option<wgpu::Device>,
	/// The pipelines, None inside until their threads are done (warm.rs); None: not begun.
	kit: Option<Made>,
	/// The software GS leaves the drawing out: the newest frames are the finer picture's alone.
	alone: bool,
	/// What was asked for when `fine` was made (`choice::fit` may have given less).
	asked: u32,
	fits: u32,
	/// The last field that was asked for.
	last: Option<Instant>,
	/// The fields the card has not told to be done.
	sent: std::collections::VecDeque<wgpu::SubmissionIndex>,
	dumped: u64,
	dir: String,
	/// The second thread of a field (side.rs), made with the first finer picture.
	side: Option<super::side::Side>,
}

impl Glue {
	/// Before `field` is fed: whether it is drawn finely (`whole`: the console draws the picture alone; `one`: one read circuit is on,
	/// so there will be a finer picture to show; otherwise the software GS draws beside it).
	pub fn begin(&mut self, g: &mut Gs, field: u64, whole: bool, one: bool) -> bool {
		let n = choice::scale();
		if crate::viewer::gpu_lost::gone().is_some() {
			self.drop_all(g); // no reading back from a card that is gone, and no more work for it
			return false;
		}
		if n < 2 || !whole || !choice::wanted(field) {
			self.stop(g);
			if self.kit.is_some() && self.last.is_none_or(|t| t.elapsed() > KEPT) {
				self.drop_all(g);
				eprintln!("ps2 fine: pipelines given back");
			}
			return false;
		}
		self.last = Some(Instant::now());
		let Some((dev, q)) = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
		if self.dev.as_ref() != Some(&dev) {
			self.drop_all(g); // the card is gone, and the frames with it
			self.dev = Some(dev.clone());
		}
		if self.asked != n {
			self.stop(g);
		}
		self.kit.get_or_insert_with(|| shared(&dev));
		if self.fine.is_none() {
			let Some(kit) = self.kit.as_ref().and_then(|k| k.lock().unwrap_or_else(|e| e.into_inner()).clone()) else { return false };
			if self.asked != n {
				(self.asked, self.fits) = (n, choice::fit(n));
			}
			if self.fits < 2 {
				return false;
			}
			let mem = g.vram_effective();
			if let Some((d, _)) = dump().filter(|_| self.dumped == 0) {
				self.dir = format!("{d}/{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs()));
				let _ = std::fs::create_dir_all(&self.dir);
				let _ = std::fs::write(format!("{}/mem.bin", self.dir), &mem);
			}
			let mut f = Fine::new(dev, q, kit, mem, self.fits);
			g.snap_list().for_each(|(r, px)| f.know(r, px));
			self.fine = Some(f);
		}
		let alone = one && crate::devtune::f32("ps2_cpu", 0.0) < 0.5;
		if self.alone && !alone {
			self.hand_over(g);
		}
		self.alone = alone;
		g.fine_stream(true, alone);
		if alone && dump().is_none() && crate::devtune::f32("ps2_side", 0.0) > 0.5 {
			if self.side.is_none() {
				self.side = super::side::Side::new();
			}
			if let (Some(side), true) = (self.side.as_mut(), self.fine.is_some()) {
				let tap = side.begin(self.fine.take().expect("just seen"));
				g.fine_side(Some(tap));
			}
		} else {
			self.side = None;
		}
		true
	}

	/// Everything goes, the frames too.
	fn drop_all(&mut self, g: &mut Gs) {
		if self.fine.take().is_some() {
			g.fine_stream(false, false);
		}
		self.side = None;
		(self.kit, self.dev, self.alone, self.asked) = (None, None, false, 0);
		self.sent.clear();
	}

	/// A quick save of this field: the software GS's memory is what is saved, so it needs the frames.
	pub fn save(&mut self, g: &mut Gs) {
		if self.alone {
			self.hand_over(g);
		}
	}

	/// The software GS goes on alone.
	fn stop(&mut self, g: &mut Gs) {
		self.asked = 0;
		if self.fine.is_none() {
			return;
		}
		if self.alone {
			self.hand_over(g);
		}
		(self.fine, self.alone) = (None, false);
		g.fine_stream(false, false);
	}

	/// The software GS's memory gets the frames it did not draw (leave.rs).
	fn hand_over(&mut self, g: &mut Gs) {
		let (Some(f), Some(dev)) = (self.fine.as_mut(), self.dev.as_ref()) else { return };
		let Some(q) = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|w| w.1.clone()) else { return };
		let t = std::time::Instant::now();
		let (mem, back) = f.leave(|cmd, tex| {
			if let Some(c) = cmd {
				let _lock = crate::gscap::gpu_submit_lock();
				q.submit(c);
			}
			texels(dev, &q, tex)
		});
		g.fine_leave(&mem, &back);
		eprintln!("ps2 fine: {} pages and {} kept pictures back to the software GS, {:.0} ms", mem.len(), back.len(), t.elapsed().as_secs_f64() * 1e3);
	}

	/// After the field was fed: its picture. `read`: also its pixels (hidden runs that save pictures).
	pub fn end(&mut self, g: &mut Gs, shown: Option<Shown>, field: u64, read: bool) -> Option<(FinePic, Option<Vec<u8>>)> {
		let tap = g.fine_side(None);
		let s = g.fine_take()?;
		let mut parted = None;
		let s = match (tap, self.side.as_mut()) {
			(Some(tap), Some(side)) => {
				self.fine = side.end(tap, s);
				if self.fine.is_none() {
					(self.side, self.alone) = (None, false); // its thread is gone: begun anew with the next field
					g.fine_stream(false, false);
				}
				parted = Some(self.fine.as_mut()?.finish(shown));
				Box::default()
			}
			(_, _) => s,
		};
		let f = self.fine.as_mut()?;
		if let Some((_, n)) = dump().filter(|d| self.dumped < d.1) {
			let mut b: Vec<u8> = Vec::new();
			let w = shown.unwrap_or_default();
			[w.0, w.1, w.2, w.3, w.4, w.5].iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
			b.extend(s.save());
			let _ = std::fs::write(format!("{}/s{:04}.bin", self.dir, self.dumped), b);
			eprintln!("ps2 fine: field {field} written, {} of {n}", self.dumped + 1);
			self.dumped += 1;
		}
		let (pic, cmd) = parted.unwrap_or_else(|| f.field(&s, shown));
		let q = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|w| w.1.clone())?;
		let at = {
			let _lock = crate::gscap::gpu_submit_lock();
			q.submit(cmd)
		};
		self.sent.push_back(at);
		while self.sent.len() > BEHIND {
			let (at, dev) = (self.sent.pop_front(), self.dev.as_ref()?);
			let _ = crate::viewer::gpu_lost::poll(dev, wgpu::PollType::Wait { submission_index: at, timeout: Some(Duration::from_secs(1)) });
		}
		g.fine_give(s);
		let pic = pic?;
		let px = if read { texels(self.dev.as_ref()?, &q, &pic.tex) } else { None };
		self.tell(field);
		Some((pic, px))
	}

	fn tell(&mut self, field: u64) {
		let Some(f) = self.fine.as_mut().filter(|f| f.counts.fields >= 50) else { return };
		if crate::devtune::f32("ps2_log", 0.0) > 0.5 {
			let (c, n) = (&f.counts, f.counts.fields.max(1));
			let ms = |ns: u64| ns as f64 / n as f64 / 1e6;
			let (pipes, decoded, targets) = f.sizes();
			eprintln!("ps2 fine: field {field} x{} build {:.2} ms, commands {:.2} ms, {} draws {} triangles {} copies {} odd reads a field; {pipes} pipelines, {decoded} textures decoded, {targets} frames", f.scale(), ms(c.build_ns), ms(c.card_ns), c.draws / n, c.tris / n, c.copies / n, c.odd / n);
		}
		f.counts = Default::default();
	}
}

/// The pipelines of `dev`: those somebody still holds, else new ones on their way.
pub(super) fn shared(dev: &wgpu::Device) -> Made {
	static HELD: Mutex<Option<(wgpu::Device, std::sync::Weak<Mutex<Option<Kit>>>)>> = Mutex::new(None);
	let mut h = HELD.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(m) = h.as_ref().filter(|h| h.0 == *dev).and_then(|h| h.1.upgrade()) {
		return m;
	}
	let m = warm(dev);
	*h = Some((dev.clone(), Arc::downgrade(&m)));
	m
}

/// The pipelines on their way (warm.rs).
fn warm(dev: &wgpu::Device) -> Made {
	let made = Made::default();
	let (d, m) = (dev.clone(), made.clone());
	let _ = std::thread::Builder::new().name("ps2-fine-warm".into()).spawn(move || {
		let t = std::time::Instant::now();
		let Some(kit) = super::warm::make(&d, &crate::devtune::wgsl("ps2 fine", TEXT.into()), choice::closing) else { return };
		eprintln!("ps2 fine: {} pipelines ready after {:.0} ms", kit.pipes.len(), t.elapsed().as_secs_f64() * 1e3);
		*m.lock().unwrap_or_else(|e| e.into_inner()) = Some(kit);
	});
	made
}

/// A texture's pixels in main memory (waits for the card).
fn texels(dev: &wgpu::Device, q: &wgpu::Queue, tex: &wgpu::Texture) -> Option<Vec<u8>> {
	let (w, h) = (tex.width(), tex.height());
	let row = (w * 4).next_multiple_of(256);
	let b = dev.create_buffer(&wgpu::BufferDescriptor { label: Some("ps2 picture"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
	let mut enc = dev.create_command_encoder(&Default::default());
	enc.copy_texture_to_buffer(
		tex.as_image_copy(),
		wgpu::TexelCopyBufferInfo { buffer: &b, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
		wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
	);
	let at = q.submit([enc.finish()]);
	b.map_async(wgpu::MapMode::Read, .., |_| {});
	crate::viewer::gpu_lost::poll(dev, wgpu::PollType::Wait { submission_index: Some(at), timeout: Some(std::time::Duration::from_secs(5)) }).ok()?;
	let v = b.get_mapped_range(..).ok()?;
	Some(v.chunks_exact(row as usize).flat_map(|r| r[..w as usize * 4].iter().copied()).collect())
}
