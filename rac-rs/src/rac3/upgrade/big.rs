//! [061] The big scene of a level-up (engine `viewer::levelup`, a baked clip per pair of model classes) on R&C3. It has its own clock
//! and length: neither the game's HUD nor its fields end it or set its time. Retail's scene (mode 8, about 160 fields) runs unseen
//! and unheard under it; then the game is held until the clip is over. Skip: Space, Enter, Cross or Start after half a second; what is left of retail's
//! scene then runs faster while the finished weapon stands. No clip, a damaged one, another installed model: the plain reveal plays.
use super::{class_of, disc_model, end, table, ACTIVE, REC, SHOW};
use crate::arsenal::{self, ALL};
use rac_engine::audio::Audio;
use rac_engine::viewer::{levelup, reveal, Gpu};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The longest the last picture stands while the clip is made ready.
const WAIT: Duration = Duration::from_secs(6);
const SKIP_FROM_MS: u32 = 500;
/// Made ready from this share of the experience for the next level on.
const AHEAD: f32 = 0.6;
const KEYS: u16 = 0x40 | 0x800;

pub(super) struct Big {
	pair: levelup::Pair,
	start: Option<Instant>,
	last: Option<Instant>,
	/// Picture times in ms.
	times: Vec<f32>,
	/// The card's words, and the skip key it shows now.
	text: levelup::Text,
	key: Option<&'static str>,
}

static ON: AtomicBool = AtomicBool::new(false);
static SKIP: AtomicBool = AtomicBool::new(false);
/// Milliseconds of the clip on the screen; 0 = it has not begun.
static CLOCK: AtomicU32 = AtomicU32::new(0);
/// Retail's scene still runs under ours.
static UNDER: AtomicBool = AtomicBool::new(false);
/// The plain reveal took over: its cue is still owed.
static CUE: AtomicBool = AtomicBool::new(false);
static WISH: Mutex<Option<levelup::Pair>> = Mutex::new(None);
static VOICES: Mutex<Option<[u64; 2]>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Big {
	pub fn of(from: u16, to: u16, level: u8, text: impl FnOnce() -> levelup::Text) -> Option<Self> {
		let pair = super::attachments::pick(from, to, level)?;
		*lock(&VOICES) = None;
		CLOCK.store(0, Relaxed);
		FILMED.store(0, Relaxed);
		SKIP.store(false, Relaxed);
		UNDER.store(true, Relaxed);
		ON.store(true, Relaxed);
		Some(Self { pair, start: None, last: None, times: Vec::new(), text: text(), key: None })
	}
}

pub(super) fn on() -> bool {
	ON.load(Relaxed)
}

/// The fields under a skipped scene run faster (load_pace.rs).
pub(crate) fn hurry() -> bool {
	on() && SKIP.load(Relaxed) && UNDER.load(Relaxed)
}

/// Game thread, no scene: the weapon in hand is near its next level and there is a clip for that change: the window may prepare it.
pub(super) fn ahead(ram: &[u8], cached: &mut u32) {
	static TURN: AtomicU32 = AtomicU32::new(0);
	if TURN.fetch_add(1, Relaxed) % 32 != 0 {
		return;
	}
	let mut pair = || {
		let (f, _) = arsenal::held(ram)?;
		let i = ALL.iter().position(|x| x.base == f.base)?;
		let v = arsenal::version(ram, f.base.into())?;
		f.records.get(usize::from(v)).filter(|&&r| r != 0)?;
		let t = table(ram, cached)?;
		if let Some((_, own)) = arsenal::own(f.base.into()) {
			// A mod's own way to its next level, which may be a new version. The game's threshold is not in the memory then.
			if own.span == 0 || (own.have as f32) < own.span as f32 * AHEAD {
				return None;
			}
			return super::attachments::pick(class_of(ram, cached, i, v)?, class_of(ram, cached, i, v + 1)?, v + 1);
		}
		let at = |a: u32| ram.get(a as usize..a as usize + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
		let slot = u32::from(*ram.get((0x14_25c0 + u32::from(f.base)) as usize)?);
		let (top, xp) = (at(t + REC * slot + 0x68)?, at(0x14_2de0 + 4 * u32::from(f.base))? >> 5);
		if top <= 0 || (xp as f32) < top as f32 * AHEAD {
			return None;
		}
		super::attachments::pick(class_of(ram, cached, i, v)?, class_of(ram, cached, i, v + 1)?, v + 1)
	};
	let p = pair();
	if p.is_some() {
		*lock(&WISH) = p;
	}
}

/// The card's names and numbers from the item records (+4 name, the vendor's own Power of sk_wp.rs, +0x8a most ammo) in the
/// game's own language.
pub(super) fn text(ram: &[u8], table: u32, family: usize, levels: [u8; 2], own: Option<(Option<super::Page>, super::Page)>) -> levelup::Text {
	use crate::pause_root::{draw, rd};
	let rec = |v: u8| ALL[family].records.get(usize::from(v.max(1)) - 1).filter(|&&r| r != 0).map(|&r| table + REC * u32::from(r));
	let bank = draw::active_bank(ram);
	let word = |id| bank.and_then(|(b, n)| crate::modern2_ms::long_text(ram, b, n, id)).filter(|s| !s.trim().is_empty());
	// "Annihilator V4": the level has its own place on the card.
	let bare = |s: String, v: u8| s.trim().strip_suffix(&format!("V{v}")).map(|s| s.trim().to_owned()).unwrap_or(s);
	let name = |v| rec(v).and_then(|r| word(rd(ram, r + 4)?)).map(|s| bare(s, v)).unwrap_or_else(|| ALL[family].name.into());
	let power = levels.map(|v| rec(v).and_then(|r| crate::sk_wp::power(ram, r, ALL[family].base.into())).map_or(0., f32::trunc));
	let ammo = levels.map(|v| rec(v).and_then(|r| rd(ram, r + 0x8a)).map_or(0., |w| (w & 0xffff) as f32));
	// With levels of a mod the card says those: the plates hold the numbers (14 and 15), the rows the real damage and magazine.
	let (title, plates, power, ammo) = match own {
		Some((before, a)) => {
			let p = before.map_or(power[0], |b| b.power).min(a.power);
			let m = before.map_or(ammo[0], |b| b.max as f32).min(a.max as f32);
			let from = before.map_or(a.level.saturating_sub(1), |b| b.level);
			("WEAPON LEVEL", [from.to_string(), a.level.to_string()], [p.round(), a.power.round()], [m, a.max as f32])
		}
		None => ("WEAPON UPGRADE", levels.map(|v| format!("V{v}")), power, ammo),
	};
	let mut rows = Vec::new();
	for (word, [a, b]) in [(word(0x1604).unwrap_or_else(|| "Power".into()), power), ("Ammo".into(), ammo)] {
		if a.is_finite() && b.is_finite() && a > 0. && b > 0. && b < 1e6 {
			rows.push((word, a, b));
		}
	}
	levelup::Text { title: title.into(), names: [name(levels[0]), name(levels[1])], levels: plates, rows, skip: [String::new(), "Skip".into()] }
}

/// The key that skips on the device in use, in the pad's own signs.
fn skip_key() -> &'static str {
	use rac_engine::ui::{Device, GlyphSet};
	let look = crate::host_screens::look();
	match (look.device, look.glyphs) {
		(Device::Keyboard, _) => "Space",
		(_, GlyphSet::PlayStation) => "\u{d7}",
		(_, GlyphSet::Letters) => "A",
		(_, GlyphSet::Switch) => "B",
	}
}

fn prepare(g: &mut Gpu, iso: &str, pair: levelup::Pair) {
	if levelup::state(pair) == levelup::State::Nothing {
		let iso = iso.to_owned();
		g.levelup_prepare(pair, move |clip| {
			let mut r = disc_model::Reader::open(&iso)?;
			super::attachments::load(&mut r, pair, clip)
		});
	}
}

/// Window thread, before the draw. False: no big scene, the plain one goes on.
pub(super) fn frame(g: &mut Gpu, iso: &str, field: u64) -> bool {
	if !ACTIVE.load(std::sync::atomic::Ordering::Acquire) {
		levelup::dismiss();
		if let Some(p) = *lock(&WISH) {
			prepare(g, iso, p);
			g.levelup_send();
		}
		return false;
	}
	let mut slot = lock(&SHOW);
	let Some(s) = slot.as_mut() else { return false };
	let Some(b) = s.big.as_mut() else { return false };
	prepare(g, iso, b.pair);
	match levelup::state(b.pair) {
		levelup::State::Ready => {}
		levelup::State::Working if s.made.elapsed() < WAIT => {
			reveal::dismiss();
			return true;
		}
		_ => {
			eprintln!("upgrade: big scene {:x?} not ready after {:.2} s: the plain one", b.pair, s.made.elapsed().as_secs_f32());
			s.big = None;
			s.made = Instant::now();
			CUE.store(true, Relaxed);
			ON.store(false, Relaxed);
			return false;
		}
	}
	let key = skip_key();
	if b.key.replace(key) != Some(key) && !super::big_trial::bare() {
		b.text.skip[0] = key.into();
		levelup::card(b.pair, b.text.clone());
	}
	let whole = levelup::seconds(b.pair).unwrap_or(reveal::DURATION);
	let now = Instant::now();
	if b.start.is_none() {
		eprintln!("upgrade: big scene {:x?} begins {:.0} ms after the level-up (field {field})", b.pair, s.made.elapsed().as_secs_f32() * 1e3);
	}
	let start = *b.start.get_or_insert(now);
	s.start = Some(start);
	if let Some(l) = b.last.replace(now) {
		b.times.push((now - l).as_secs_f32() * 1e3);
	}
	let t = if SKIP.load(Relaxed) { whole } else if filming() { filmed() } else { (now - start).as_secs_f32() };
	if t >= whole && !UNDER.load(Relaxed) {
		let n = b.times.len().max(1);
		b.times.sort_by(f32::total_cmp);
		let at = |k: usize| b.times.get(n * k / 100).copied().unwrap_or(0.);
		eprintln!("upgrade: big scene over after {:.2} s, {n} pictures: middle {:.2} ms, 99 of 100 below {:.2} ms, longest {:.2} ms", (now - start).as_secs_f32(), at(50), at(99), b.times.last().copied().unwrap_or(0.));
		*lock(&WISH) = None;
		ON.store(false, Relaxed);
		end(&mut slot);
		return true;
	}
	reveal::dismiss();
	levelup::show(b.pair, t.min(whole));
	CLOCK.store(((t * 1e3) as u32).max(1), Relaxed);
	true
}

/// The sound starts with the first picture and ends with a skip.
fn sound(audio: Option<&mut Audio>, pair: levelup::Pair) {
	let Some(a) = audio else { return };
	let mut v = lock(&VOICES);
	match *v {
		None if CLOCK.load(Relaxed) > 0 && !SKIP.load(Relaxed) => {
			if let Some(([l, r], _)) = levelup::sound(pair) {
				*v = Some([a.play_with(&l, 1., -1., 1., true), a.play_with(&r, 1., 1., 1., true)]);
			}
		}
		Some(ids) if SKIP.load(Relaxed) => {
			ids.into_iter().for_each(|i| a.stop(i));
			*v = Some([0; 2]);
		}
		_ => {}
	}
}

/// Game thread, while some scene is on. True: it is the big one, and this has held the game as long as it must.
pub(super) fn field(mut audio: Option<&mut Audio>, quit: &AtomicBool, upgrading: bool) -> bool {
	if !on() {
		if CUE.swap(false, Relaxed) {
			if let (Some(a), Some(f)) = (audio, lock(&SHOW).as_ref().map(|s| s.family)) {
				reveal::play_cue(a, super::parts::pattern(f), 1.0);
			}
		}
		return false;
	}
	let Some(pair) = lock(&SHOW).as_ref().and_then(|s| s.big.as_ref()).map(|b| b.pair) else { return false };
	// Retail's own scene is not heard: its bank sounds are dropped, music goes on.
	crate::nm1_hush::hold(2);
	UNDER.store(upgrading, Relaxed);
	sound(audio.as_deref_mut(), pair);
	if upgrading {
		return true;
	}
	let bound = Instant::now() + if filming() { Duration::from_secs(600) } else { WAIT + Duration::from_secs(12) };
	while on() && !quit.load(Relaxed) && Instant::now() < bound {
		sound(audio.as_deref_mut(), pair);
		std::thread::sleep(Duration::from_millis(4));
	}
	eprintln!("upgrade: game resumed");
	on() || !ACTIVE.load(std::sync::atomic::Ordering::Acquire)
}

fn skip() {
	if CLOCK.load(Relaxed) >= SKIP_FROM_MS && !SKIP.swap(true, Relaxed) {
		eprintln!("upgrade: big scene skipped at {:.2} s", CLOCK.load(Relaxed) as f32 / 1e3);
	}
}

/// Window thread: a key of the skip belongs to the scene alone. True = taken.
pub(crate) fn key(k: winit::keyboard::KeyCode) -> bool {
	use winit::keyboard::KeyCode as K;
	if !on() || !matches!(k, K::Space | K::Enter | K::NumpadEnter) {
		return false;
	}
	skip();
	true
}

/// Whose buttons: the window's (keys and pad) or a field's (with the scripted ones).
#[derive(Clone, Copy)]
pub(crate) enum From {
	Window,
	Field,
}

/// The game gets no button while the scene is on, and afterwards none that is still held from it.
pub(crate) fn buttons(of: From, b: u16) -> u16 {
	static HELD: [AtomicU16; 2] = [AtomicU16::new(0), AtomicU16::new(0)];
	let held = &HELD[of as usize];
	let was = held.load(Relaxed);
	if on() {
		if b & !was & KEYS != 0 {
			skip();
		}
		held.store(b, Relaxed);
		return 0;
	}
	held.store(was & b, Relaxed);
	b & !(was & b)
}

/// `RAC_LEVELUP_FILM=FOLDER` (hidden runs): one picture per 60th of a second of the clip, each saved, however long it takes.
fn film_folder() -> Option<&'static std::path::PathBuf> {
	static F: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
	F.get_or_init(|| std::env::var_os("RAC_LEVELUP_FILM").map(Into::into)).as_ref()
}
static FILMED: AtomicU32 = AtomicU32::new(0);

/// The second of the clip the next saved picture shows. `RAC_LEVELUP_PICK=N,N`: only these pictures.
fn filmed() -> f32 {
	static PICK: OnceLock<Option<Vec<u32>>> = OnceLock::new();
	let n = FILMED.load(Relaxed);
	let pick = PICK.get_or_init(|| {
		let list: Vec<u32> = std::env::var("RAC_LEVELUP_PICK").ok()?.split(',').filter_map(|n| n.trim().parse().ok()).collect();
		(!list.is_empty()).then_some(list)
	});
	match pick {
		Some(p) => p.get(n as usize).map_or(1e3, |&f| f as f32 / 60.),
		None => n as f32 / 60.,
	}
}

pub(crate) fn filming() -> bool {
	film_folder().is_some() && on()
}

/// `RAC_LEVELUP_FILM_PACK=1`: all pictures of a scene one after the other in one file, half as big: every point its light, four points one colour
/// (what a finished film keeps too). Another value = the path of ffmpeg.exe: it makes `film.mp4` at once and no big file is written.
fn packed(file: &std::path::Path, img: &rac_engine::render::Image) -> std::io::Result<()> {
	use std::io::Write;
	let (w, h) = (img.w & !1, img.h & !1);
	let at = |x: usize, y: usize| <[u8; 3]>::try_from(&img.rgb[(y * img.w + x) * 3..][..3]).unwrap_or_default().map(f32::from);
	let mut out = Vec::with_capacity(w * h * 3 / 2 + 80);
	let coder = std::env::var_os("RAC_LEVELUP_FILM_PACK").filter(|v| v != "1");
	let mut to = lock(&CODER);
	let new = if coder.is_some() { to.as_ref().is_none_or(|t| t.0 != file) } else { !file.exists() };
	if new {
		out.extend_from_slice(format!("YUV4MPEG2 W{w} H{h} F60:1 Ip A1:1 C420jpeg\n").as_bytes());
	}
	out.extend_from_slice(b"FRAME\n");
	for i in 0..w * h {
		let [r, g, b] = at(i % w, i / w);
		out.push((16.5 + (65.481 * r + 128.553 * g + 24.966 * b) / 255.) as u8);
	}
	for k in [[-37.797, -74.203, 112.], [112., -93.786, -18.214]] {
		for i in 0..w * h / 4 {
			let (x, y) = (i % (w / 2) * 2, i / (w / 2) * 2);
			let sum: f32 = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)].iter().map(|c| c[0] * k[0] + c[1] * k[1] + c[2] * k[2]).sum();
			out.push((128.5 + sum / 1020.) as u8);
		}
	}
	let Some(coder) = coder else { return std::fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(&out) };
	if new {
		// The last film's end of data goes out here (or with the game's own end); its program then finishes the file.
		let args = ["-v", "error", "-y", "-i", "-", "-c:v", "libx264", "-crf", "14", "-preset", "fast", "-pix_fmt", "yuv420p"];
		let mut run = std::process::Command::new(coder);
		#[cfg(windows)]
		std::os::windows::process::CommandExt::creation_flags(&mut run, 0x0800_0000); // no window of its own
		let mut child = run.args(args).arg(file.with_extension("mp4")).stdin(std::process::Stdio::piped()).spawn()?;
		*to = child.stdin.take().map(|p| (file.to_path_buf(), p));
	}
	to.as_mut().map_or(Ok(()), |t| t.1.write_all(&out))
}

/// The film that is being written, and where its pictures go in.
static CODER: Mutex<Option<(std::path::PathBuf, std::process::ChildStdin)>> = Mutex::new(None);

pub(crate) fn film(img: Option<&rac_engine::render::Image>) {
	let (Some(dir), Some(img), true) = (film_folder(), img, on() && CLOCK.load(Relaxed) > 0 && filmed() < 100.) else { return };
	let n = FILMED.fetch_add(1, Relaxed);
	let dir = super::big_trial::folder().map_or_else(|| dir.clone(), |f| dir.join(f));
	if std::env::var_os("RAC_LEVELUP_FILM_PACK").is_some() {
		if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| packed(&dir.join("film.y4m"), img)) {
			eprintln!("upgrade: film picture {n}: {e}");
		}
		return;
	}
	let mut out = format!("P6 {} {} 255\n", img.w, img.h).into_bytes();
	out.extend_from_slice(&img.rgb);
	if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(format!("{n:04}.ppm")), out)) {
		eprintln!("upgrade: film picture {n}: {e}");
	}
}
