// Recheck the live route at emission. A missing replacement can veto a skip.
struct Level {
	root: u32,
	shift: u32,
	ui: u32,
	vendor: u32,
	wheel: u32,
	wheel_draw: u32,
	wheel_pass: u32,
	flag: u32,
	box_state: u32,
	freeze: u32,
	ending: u32,
}

include!("menu_paints.rs");

// Price/selection rectangles. Entry, recgen length, hash, first weapon and armor RAs.
const SHOP_BARS: &[(u32,u32,u64,u32,u32)] = &[
	(0x415a58, 0x1c0, 0x6197a53be15ed278, 0x4beef8, 0x4c4060), // 1
	(0x3ee6b0, 0x1c0, 0xbc4093e0169d29e4, 0x495450, 0x49a5b8), // 2
	(0x402f08, 0x128, 0xaeb99814c9d11269, 0x4ac948, 0x4b1ab0), // 3
	(0x4267e0, 0x1c0, 0x341fc2a168493884, 0x4cef70, 0x4d40d8), // 4
	(0x40f840, 0x1c0, 0xd0423efbc5d667a8, 0x4b8398, 0x4bd500), // 5
	(0x3fa518, 0x1c0, 0x2072c185ecdf4444, 0x4a26b0, 0x4a7818), // 6
	(0x4162f8, 0x1c0, 0xda9d35002cca741c, 0x4bdca0, 0x4c2e08), // 7
	(0x3f9278, 0x1c0, 0x8ef69f97125aa1b8, 0x4a12b8, 0x4a6420), // 8
	(0x42eea8, 0x1c0, 0x5b8c0051b4935348, 0x4d8fd8, 0x4de140), // 9
	(0x3f9128, 0x1c0, 0x5ef2328676079e2c, 0x4a2100, 0x4a7268), // 10
	(0x3ef3a0, 0x1c0, 0x6c4385fd51409d38, 0x495078, 0x49a1e0), // 11
	(0x4174f0, 0x1c0, 0x2325e60610147408, 0x4c05a8, 0x4c5710), // 12
	(0x3f7128, 0x1c0, 0xa696689d7a7926a8, 0x49ee98, 0x4a4000), // 13
	(0x400618, 0x1c0, 0x71b578a5d44a57a4, 0x4a98d0, 0x4aea38), // 14
	(0x4256f8, 0x1c0, 0x13f6f88f393555b8, 0x4d0678, 0x4d57e0), // 16
	(0x3f1238, 0x1c0, 0x5bbabd3440c6ea2c, 0x498000, 0x49d168), // 17
	(0x428f30, 0x1c0, 0x394bb1e43067e88c, 0x4d1c40, 0x4d6da8), // 18
	(0x40aeb0, 0x1c0, 0xc65b1e7d5085488c, 0x4b3a40, 0x4b8ba8), // 19
	(0x4343d8, 0x1c0, 0x5839cec6f235ad8c, 0x4def40, 0x4e40a8), // 20
	(0x3ee628, 0x1c0, 0x4b052630f92cbcc4, 0x495d30, 0x49ae98), // 21
	(0x41b1f8, 0x1c0, 0x7db73a83c78708e4, 0x4c5c10, 0x4cad78), // 22
	(0x3f8890, 0x1c0, 0x7d943656137532dc, 0x4a0820, 0x4a5988), // 23
	(0x3fdd20, 0x1c0, 0xba8836bd629cf848, 0x4a3d68, 0x4a8ed0), // 24
	(0x41fb28, 0x1c0, 0x8b4fb93fddd0f378, 0x4c7df8, 0x4ccf60), // 26
	(0x3ef0d0, 0x1c0, 0xd753ba713655cde4, 0x495410, 0x49a578), // 27
	(0x3e1c70, 0x1c0, 0x3ed0a25ae05463c4, 0x486c30, 0x48bd98), // 28
	(0x422430, 0x1c0, 0x9f3c3b0b69e9e978, 0x4ca648, 0x4cf7b0), // 29
	(0x3e9510, 0x1c0, 0x36a8cfd5d391ce0c, 0x48cac0, 0x491c28), // 30
	(0x3ed8d0, 0x1c0, 0x28667ba620eb2c1c, 0x48bf60, 0x4910c8), // 31
	(0x3f6150, 0x1c0, 0xa6cb9bcc70bed3e4, 0x495450, 0x49a5b8), // 32
	(0x3ee508, 0x1c0, 0x821383a0741b4fa8, 0x48da98, 0x492c00), // 33
	(0x3efc78, 0x1c0, 0xb47f4d7ae9cd222c, 0x493000, 0x498168), // 34
	(0x3eec78, 0x1c0, 0x10693a8f5f6bba8c, 0x48d140, 0x4922a8), // 35
	(0x3f4690, 0x1c0, 0xebec8c42a61928dc, 0x492d20, 0x497e88), // 36
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
	Empty,
	Retail,
	Menu(i32),
	Map,
	Shop(u32),
	Tail,
}

#[derive(Clone, Copy)]
struct Step {
	field: u64,
	native: bool,
	orbit: bool,
	level: Option<&'static Level>,
	published: Option<(Page, bool)>,
	ready: Option<Page>,
	pause_display: bool,
}

// Host input and EE paint are separated by Machine::frame. Copy the
// current step out before resolving it, as publish may update it again.
static CURRENT: Mutex<Option<Step>> = Mutex::new(None);
fn current_step() -> Option<Step> {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner())
}
fn set_step(step: Option<Step>) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = step;
}

fn word(ram: &[u8], addr: u32) -> u32 {
	rd(ram, addr).unwrap_or(0)
}

fn ptr(addr: u32) -> bool {
	(0x100000..0x1fff000).contains(&addr) && addr & 3 == 0
}

impl Level {
	// The PAL snapshot painter loads its mode from an overlay-relative
    // LUI/LW pair. Decode the live operand only on a verified level.
    fn copy_mode(&self, ram: &[u8]) -> bool {
        let pc = self.root - 0x1060;
        let mode = crate::nm3_hand::hi_lo(&|a| word(ram, a), pc + 0x14, pc + 0x18);
        word(ram, pc + 0x14) >> 16 == 0x3c03 && word(ram, pc + 0x18) >> 16 == 0x8c63
            && rd(ram, mode) == Some(3)
    }

    fn present(&self, ram: &[u8]) -> bool {
		word(ram, self.root + 52) == 0x1082000c
			&& word(ram, self.wheel_draw) == 0x27bdfe20
			&& super::sig_at(ram, self.root, super::SIG.len())
	}

	// The dispatcher follows the *current* depth, including on the very
	// first draw after a quickload. Neither the finder nor slot 4 is required.
	fn context(&self, ram: &[u8]) -> Option<u32> {
		let stack = rd(ram, self.ui + 4).filter(|&p| ptr(p))?;
		let depth = rd(ram, stack + 20).filter(|&d| d <= 4)?;
		let holder = rd(ram, stack + 4 * depth).filter(|&p| ptr(p))?;
		rd(ram, holder).filter(|&p| ptr(p))
	}

	fn handler(&self, offset: i32) -> u32 {
		self.root.wrapping_add_signed(offset) + if offset >= 0x15b68 { self.shift } else { 0 }
	}

	// A missing builder during push is safe only for its constructor's record/input pair.
	fn identify(&self, ram: &[u8], page: u32) -> Option<i32> {
		if !ptr(page) || rd(ram, page + 24) != Some(1) {
			return None;
		}
		let build = rd(ram, page + 4)?;
		let input = rd(ram, page + 12)?;
		RECORDS.iter().find_map(|&(rel, off, delta)| {
			let expected = self.handler(off);
			(page == self.ending.wrapping_add_signed(rel) && input == expected + delta
				&& (build == expected || build == 0))
				.then_some(off)
		})
	}

	fn route(&self, ram: &[u8], off: i32, native: bool) -> Page {
		match off {
			0x16eb0 if native && enabled() && self.root==0x47e380
                && crate::orbit_passage::nested(ram) => Page::Retail,
            0xf9a8 if native => Page::Map,
			0xf9a8 | 0xb40 | 0x4408 | 0x4b60 | 0x15b68 | 0x16eb0 | 0x1b348 | 0x1e0c8 if !native => Page::Retail,
			0x2888 if !card(ram, self.box_state, self.root + 0x30c0) => Page::Retail,
			// Nested arena message and exit fade are separate from the list.
			0x16eb0 if crate::menu_sites::pause_gp(ram, self.root).is_none_or(|gp| {
				let load = word(ram, self.handler(off) + 0x14c);
				ram.get(gp.wrapping_add(crate::nm2_pause::imm(load)) as usize) != Some(&0)
			}) => Page::Retail,
			_ => Page::Menu(off),
		}
	}

	fn shop(&self, ram: &[u8]) -> Option<u32> {
		let a = self.vendor;
		let kind = rd(ram, a + 0x50)?;
		(matches!(kind, 0 | 3 | 5) && rd(ram, a + 8)? == 1 && rd(ram, a)? <= 2).then_some(kind)
	}

	fn page(&self, ram: &[u8], ctx: Option<u32>, native: bool) -> Page {
		if let Some(ctx) = ctx {
			// The four persistent groups are followed by up to twelve
			// page records. An unknown child takes priority over its parent.
			for index in (0..16).rev() {
				let p = word(ram, ctx + 0xdc + index * 4);
				if p == 0 {
					continue;
				}
				if index < stack::BASE && !(self.ending - 0x98..=self.ending + 0x678).contains(&p) {
					continue;
				}
				if let Some(off) = self.identify(ram, p) {
					if off == 0x133a8 && native && self.shop(ram) == Some(5) {
						return Page::Shop(5);
					}
					return self.route(ram, off, native);
				}
				if index >= stack::BASE {
					return Page::Retail;
				}
			}
		}
		if native {
			if let Some(kind) = self.shop(ram) {
				return Page::Shop(kind);
			}
			// Comic pause and story pages can be active without a pause
			// stack. Require their own active bit, initialized record and input.
			for &(rel, off, delta) in RECORDS {
				if !matches!(
					off,
					0xb40 | 0x4408 | 0x4b60 | 0x15b68 | 0x16eb0 | 0x1b348 | 0x1e0c8 | 0xf9a8
				) {
					continue;
				}
				let p = self.ending.wrapping_add_signed(rel);
				if word(ram, p) == 1
					&& word(ram, p + 24) == 1
					&& word(ram, p + 12) == self.handler(off) + delta
					&& matches!(word(ram,p+4), h if h==0 || h==self.handler(off))
				{
					return self.route(ram, off, native);
				}
			}
		}
		// The last dim survives the pop. Use the same two live conditions
		// as the backdrop, never the previous field's ownership.
		let backdrop = self.root - 0x1060;
		let mode = crate::nm3_hand::hi_lo(&|a| word(ram, a), backdrop + 0x14, backdrop + 0x18);
		if word(ram, self.freeze) != 0 && word(ram, mode) == 3 {
			return Page::Tail;
		}
		Page::Empty
	}

	fn ring(&self, ram: &[u8]) -> bool {
		// 0x23 in the game's callback table. +30..38 are queued, +10..18
		// are the active callbacks. Do not claim a pending wheel or another HUD.
		word(ram, self.wheel + 0x18) == self.wheel_draw && word(ram, self.wheel + 0x14) == self.wheel_draw - 0x9e0
	}
}

// Read the game's card switch and its branch flags, including the 1-A
// variants. Unsupported interactive branches retain retail input and paint.
fn card(ram: &[u8], state: u32, draw: u32) -> bool {
	if !matches!(word(ram, state), 2 | 3) {
		return true;
	}
	let flag = |offset: u32| {
		let p = draw + offset;
		let addr = crate::nm3_hand::hi_lo(&|a| word(ram, a), p, p + 4);
		ram.get(addr as usize).is_some_and(|&v| v != 0)
	};
	let msg = word(ram, crate::nm1_native::MSG_W);
	match msg {
		4 | 5 => !flag(0x300) && (!flag(0x2cc) || flag(0x148)),
		6 => !flag(0x300) || !flag(0x2cc) || !flag(0x148),
		14 => flag(0x148),
		21 => !flag(0x148) || !flag(0x300),
		// 01af check, 01ac load, 01ab save. 01ad / 01ae have no owned counterparts.
		12 | 13 | 23 | 25 | 29..=32 => true,
		0..=3 | 7 | 8 | 15 | 19 | 20 | 22 | 24 | 26 | 27 | 33 => true,
		_ => false,
	}
}

// 1d9bfc counts display-list entries. 389620 resets it before widget paint.
fn front_top(ram: &[u8], ctx: u32) -> Option<u32> {
	let p = (0..16).rev().map(|k| word(ram, ctx + 0xdc + k * 4)).find(|&p| p != 0)?;
	let (build, input) = match p {
		0x1da148 => (0x3b4c30, 0x3b5088),
		0x1da168 => (0x3b55d8, 0x3b5890),
		0x1da188 => (0x3b7b58, 0x3b8040),
		_ => return None,
	};
	(word(ram,p) == 1 && word(ram,p+24) == 1 && word(ram,p+4) == build
		&& word(ram,p+12) == input).then_some(p)
}

pub(crate) fn front_record(ram: &[u8], p: u32) -> bool {
	enabled() && word(ram, 0x3e6524) == 0x0c0fb80e && word(ram, 0x3ee050) == 0x0c0fb7ac
		&& front_top(ram, 0x306e00) == Some(p)
}

fn front(ram: &[u8], ctx: u32, field: u64) -> bool {
	use crate::{modern2_title as title, nm1_slots as slots, story_menu::card as dialog};
	if !title::enabled() || !title::picture(field.wrapping_add(1)) { return false; }
	let top = front_top(ram, ctx);
	let boxed = matches!(word(ram, slots::BOX), 2 | 3);
	if boxed && !card(ram, slots::BOX, 0x3b8390) { return false; }
	if dialog::title() {
		return boxed && dialog::claimed(field, word(ram, crate::nm1_native::MSG_W), true);
	}
	let Some(view) = title::facts() else { return false };
	match top {
		Some(0x1da148) => view.options.is_none() && view.slots.is_none(),
		Some(0x1da168) => view.options.is_some() && word(ram, 0x1d89e4) == 0,
		Some(0x1da188) => view.slots.is_some(),
		_ => false,
	}
}

impl Step {
	fn checked(&self, ram: &[u8], page: Page) -> Page {
        if crate::retail_ui::active() { return page; }
		if let Page::Menu(0x2888) = page {
			let msg = word(ram, crate::nm1_native::MSG_W);
			if matches!(msg, 3..=8 | 14 | 15 | 19..=22 | 24 | 26 | 27)
				&& self.level.is_some_and(|l| matches!(word(ram, l.box_state), 2 | 3))
				&& !crate::story_menu::card::claimed(self.field, msg, false) { return Page::Retail; }
		}
		match page {
			Page::Menu(-0x15e0 | -0xd58) | Page::Empty | Page::Retail | Page::Tail => page,
			_ if self.ready == Some(page) => page,
			_ => Page::Retail,
		}
	}

	fn resolve(&mut self, ram: &[u8]) -> Option<&'static Level> {
		if self.level.is_none_or(|l| !l.present(ram)) {
			self.ready = None;
			self.level = LEVELS.iter().find(|l| l.present(ram));
		}
		self.level
	}

	fn publish(&mut self, ram: &[u8], page: Page) {
		if self.orbit && !matches!(page, Page::Shop(0 | 3))
			&& matches!(self.published, Some((Page::Shop(0 | 3), _))) {
			crate::orbit_passage::signal::begin_shop(self.field);
		}
		// A live world box can sit above a retail-only child.
		let modal = self.level.is_some_and(|l| word(ram, l.flag) == 1)
			&& crate::p2k_box::picture(self.field.wrapping_add(1));
		if self.published != Some((page, modal)) {
			let own = matches!(page, Page::Menu(_) | Page::Tail | Page::Shop(5));
			let display = self.pause_display && !modal;
			record(self.field, own || display, page == Page::Retail && !modal && !display);
			if rac_engine::draw_gate::diagnostic() && (display || page == Page::Retail) {
				eprintln!("page40 field={} display={display} own={own} retail={}", self.field, page == Page::Retail);
			}
			self.published = Some((page, modal));
		}
		set_step(Some(*self));
	}
}

/// The weapon wheel's record and the game state word (its step at +0x18) of this level.
pub(crate) fn wheel_words(ram: &[u8]) -> Option<(u32, u32)> {
	LEVELS.iter().find(|l| l.present(ram)).map(|l| (l.wheel, l.flag))
}

// Last committed PAL wheel, in pre-frame numbering. No input or picture is replayed.
static LAST_RING: Mutex<Option<(u64, u32)>> = Mutex::new(None);

fn wheel_paint(l: &Level, ram: &[u8], field: u64, kind: &str) -> bool {
    if l.ring(ram) {
        let ready = crate::orbit::wheel_ready(ram, l.wheel, field);
        if kind == "wheel-disc" {
            *LAST_RING.lock().unwrap_or_else(|e| e.into_inner()) = ready.then_some((field, l.wheel));
        }
        return ready;
    }
    // PAL 07 still calls the wheel pass while its exit animation runs.
    // F274 is the first unlatched pass, F282 the last visible tail.
    if (!crate::retail_ui::active() && l.wheel_pass != 0x4d04a8) || !crate::native_hud::enabled()
        || !matches!(kind, "wheel-sprite" | "wheel-icon" | "wheel-disc" |
            "wheel-badge" | "wheel-count" | "wheel-edge") { return false; }
    let last = *LAST_RING.lock().unwrap_or_else(|e| e.into_inner());
    let tail = last.is_some_and(|(k, wheel)| wheel == l.wheel &&
        matches!(field.checked_sub(k), Some(1..=9)))
        && crate::native_hud::release_world(ram, field.wrapping_add(1));
    if tail && kind == "wheel-disc" && crate::retail_ui::active() {
        // This is the verified bounded release callback. Stamp its live
        // eight records without extending LAST_RING or reusing an image.
        if let Some((committed, _)) = last {
            crate::orbit::release_wheel(ram, l.wheel, field, committed.wrapping_add(1));
        }
    }
    if tail && kind == "wheel-disc" && rac_engine::draw_gate::diagnostic() {
        eprintln!("boundary39 release={} last={last:?}", field + 1);
    }
    tail
}

pub fn begin(ram: &[u8], field: u64, native: bool, style: crate::modern2_style::Style, refused: bool) {
	set_step(None);
	if !enabled() { return; }
	if rac_engine::serve::first(field) == 0 || !native || refused || style != crate::modern2_style::Style::Modern3 {
		*LAST_RING.lock().unwrap_or_else(|e| e.into_inner()) = None;
	}
	if refused || !style.modern() {
		return;
	}
	let mut s = Step {
		field,
		native,
		orbit: style == crate::modern2_style::Style::Modern3,
		level: None,
		published: None,
		pause_display: false,
		ready: None,
	};
	s.resolve(ram);
	set_step(Some(s));}


// Do this once, outside the paint loop. The live record alone cannot prove
// that the corresponding host page has any content for this picture.
pub(super) fn sample(ram: &[u8], battle: bool, display: bool) {
	use crate::{modern2_sp as sp, modern2_save as save, story_menu::card as dialog};
	let Some(mut s) = current_step() else { return };
	let Some(l) = s.resolve(ram) else { s.publish(ram, Page::Empty); return };
	let page = l.page(ram, l.context(ram), s.native);
	// This is display-only, never authority to skip a
	// paint. A real unrecognised child must keep its retail presentation.
	s.pause_display = (display || (page == Page::Menu(0x12110) && super::paused())) && s.native && s.orbit
		&& !l.ring(ram) && matches!(page, Page::Empty | Page::Tail |
			Page::Menu(-0x15e0 | -0xd58 | 0 | 0xeba0 | 0x12110 | 0x55d8 |
				0x7638 | 0x8d28 | 0xcf80 | 0x21c60 | 0x133a8));
	let pic = s.field.wrapping_add(1);
	let root = super::FACTS.lock().unwrap_or_else(|e| e.into_inner()).is_some();
	let ready = match page {
		Page::Map => crate::story_menu::map_active(),
		Page::Menu(0x4408) => crate::comic_pause::active(),
		Page::Menu(0xb40 | 0x4b60 | 0x15b68 | 0x16eb0 | 0x1b348 | 0x1e0c8) =>
			crate::story_menu::active() && !crate::story_menu::map_active(),
		Page::Menu(0x153c8 | 0xab80) => battle,
		Page::Menu(0x2888) if dialog::pause() => dialog::custom(),
		Page::Menu(0x2888) => save::picture(pic) && save::facts().is_some_and(|f| root || f.kind == save::Kind::Challenge),
		Page::Menu(0xeba0) => root && crate::modern2_ms::picture(pic) && crate::modern2_ms::facts().is_some(),
		Page::Menu(0x12110) => root && crate::modern2_optlist::opt_picture(pic) && crate::modern2_optlist::facts().is_some(),
		Page::Menu(0x106d0) => root && crate::modern2_audio::picture(pic) && crate::modern2_audio::facts().is_some(),
		Page::Menu(0x1fda8) => root && crate::modern2_ctl::picture(pic) && crate::modern2_ctl::facts().is_some(),
		Page::Menu(0x55d8 | 0x7638 | 0x8d28 | 0xcf80) => root && crate::modern2_grid::picture(pic) && crate::modern2_grid::facts().is_some(),
		Page::Menu(off @ (0x21c60 | 0x133a8)) => root && crate::modern2_help::picture(pic)
			&& crate::modern2_help::facts().is_some_and(|f| f.kind.offset() == off as u32),
		Page::Menu(0) => root,
		Page::Menu(-0x15e0 | -0xd58) | Page::Tail => true,
		Page::Menu(off) => root && sp::picture(pic) && sp::facts().is_some_and(|f| f.kind.offset() == off as u32),
		Page::Shop(5) => root && sp::picture(pic) && sp::facts().is_some_and(|f| f.kind == sp::Kind::Skins),
		Page::Shop(kind) => crate::vendor_native::current().filter(|v| v.base == l.vendor)
			.and_then(crate::modern2_vendor::current_offer).is_some_and(|f| f.armor == (kind == 3)),
		_ => false,
	};
	s.ready = ready.then_some(page);
	let page = s.checked(ram, page);
	s.publish(ram, page);
}

// Sample again after the EE accepted this field's input. No second update/input call.
pub(crate) fn publish_state(ram:&[u8],pic:u64) {
    let Some(mut s)=current_step().filter(|s|s.field+1==pic) else {return};
    let Some(l)=s.resolve(ram) else {return};
    crate::orbit::warm_wheel(ram,l.root);
    crate::orbit::end_wheel(ram,pic);
    let ctx=l.context(ram);
    let mut page=l.page(ram,ctx,s.native);
    // The ship can own Missions without a pause stack. Check its own
    // active record, constructor/input pair and the chart-mode setter.
    // Never let an inactive parent displace a modal child.
    if matches!(page, Page::Empty | Page::Tail | Page::Menu(0xab80 | 0))
        && crate::battle_menu::snapshot::chart_mode(ram, l.root) == Some(true)
        && let Some(&(rel, _, _)) = RECORDS.iter().find(|&&(_, id, _)| id == 0xeba0)
    {
        let rec = l.ending.wrapping_add_signed(rel);
        if rd(ram, rec) == Some(1) && l.identify(ram, rec) == Some(0xeba0) {
            page = Page::Menu(0xeba0);
        }
    }
    // The Battle Missions terminal can activate its own record during
    // the step before the pause stack points at the initialized child.
    if matches!(page, Page::Empty | Page::Tail | Page::Menu(0 | -0x15e0))
        && let Some(&(rel,off,delta))=RECORDS.iter().find(|&&(_,id,_)|id==0x153c8) {
        let rec=l.ending.wrapping_add_signed(rel);
        if word(ram,rec)==1 && word(ram,rec+12)==l.handler(off)+delta
            && matches!(word(ram,rec+4), h if h==0 || h==l.handler(off)) {
            page=Page::Menu(off);
        }
    }
    if !matches!(page,Page::Empty) {s.publish(ram,page);}
    crate::modern2_ms::chart::warm(ram, l.root);
    if let Page::Menu(off @ (0xab80 | 0x153c8 | 0xeba0)) = page {
        // Use the dispatcher's winning record, even on the first frame of a push.
        if let Some(&(rel, _, _)) = RECORDS.iter().find(|&&(_, id, _)| id == off) {
            let top = l.ending.wrapping_add_signed(rel);
            crate::battle_menu::snapshot::sample(ram, pic, l.root, top, off as u32);
        }
    }
    if page == Page::Menu(0x16eb0)
        && let Some(&(rel, _, _)) = RECORDS.iter().find(|&&(_, id, _)| id == 0x16eb0)
    {
        crate::story_menu::sample_arena(ram, pic, l.root, l.ending.wrapping_add_signed(rel));
    }
    let offer=matches!(page,Page::Shop(0|3)).then_some(l.vendor);
    if let (Some(a),Some(context))=(offer,ctx) {
        crate::orbit_passage::signal::shop_draw(ram,context,a,s.field);
    }
    if offer.is_some() || matches!(page,Page::Menu(_)|Page::Tail) || s.pause_display {
        crate::retail_ui::pages::menu(ram,pic,l.root,live_top(ram).unwrap_or(0),offer);
    }
}

pub(super) fn live_top(ram: &[u8]) -> Option<u32> {
	let l = current_step()?.level?;
	let ctx = l.context(ram)?;
	Some((stack::BASE..16).rev().map(|i| word(ram, ctx+0xdc+4*i))
		.find(|&p| p!=0).filter(|&p| ptr(p)).unwrap_or(0))
}

// Reader and draw hand use the same relocated switch address. This is a
// one-way dependency: neither parse success nor picture history controls a skip.
// Read the live controller only for the tree that PAL is dispatching.
pub(crate) fn screen_vendor(ram: &[u8], ctx: u32) -> Option<u32> {
    let mut step = current_step()?;
    let level = step.resolve(ram)?;
    (level.context(ram)? == ctx).then_some(level.vendor)
}

pub(crate) fn active_bank(ram: &[u8]) -> Option<(u32, u32)> {
	let mut s = current_step()?;
	crate::menu_sites::text_bank(ram, s.resolve(ram)?.root)
}

pub(crate) fn profile_dialog(ram: &[u8]) -> Option<u32> {
    if let Some(flag) = dialog_flag(ram) { return Some(flag); }
    let l = LEVELS.iter().find(|l| l.present(ram))?;
    Some(l.flag)
}

pub fn dialog_flag(ram: &[u8]) -> Option<u32> {
	let mut s = current_step()?;
	Some(s.resolve(ram)?.flag)
}

fn valid_slot(c: &Cpu, ctx: u32) -> Option<u32> {
	let slot = c.g(16) as u32;
	(ptr(ctx) && slot < 35 && rd(&c.mem.ram, ctx + 0x50 + 4 * slot) == Some(c.g(4) as u32)).then_some(slot)
}

// The PAL display list is consumed one field after this paint hook.
static OMITTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn omitted_backdrop(field: u64) -> bool {
    field > 0 && OMITTED.swap(0, std::sync::atomic::Ordering::AcqRel) == field
}

pub(crate) fn native_grab(ram: &[u8]) -> bool {
    enabled() && current_step().is_some_and(|s| s.native && s.orbit
        && s.level.is_some_and(|l| l.present(ram) && l.copy_mode(ram) && word(ram, l.freeze) != 0))
}

// The fade-in hand, before the pause buffer is allocated. Never grant paint ownership here.
pub(crate) fn opening_root(ram: &[u8]) -> bool {
    let Some(l) = LEVELS.iter().find(|l| l.present(ram)) else { return false };
    rd(ram, l.flag) == Some(0) && !l.ring(ram) && rd(ram, l.freeze) == Some(0)
        && l.copy_mode(ram)
        && l.context(ram).is_some_and(|ctx| l.page(ram, Some(ctx), true) == Page::Menu(-0x15e0))
}

// Independent of the menu switch. Refuse even a newly pushed retail child.
pub(crate) fn world_only(ram: &[u8]) -> bool {
    let Some(l) = LEVELS.iter().find(|l| l.present(ram)) else { return false };
    rd(ram, l.flag) == Some(0) && (!l.ring(ram) || enabled())
        && l.context(ram).is_some_and(|ctx| l.page(ram, Some(ctx), true) == Page::Empty)
}

fn owned(c: &Cpu, kind: &str) -> Option<u64> {
	let mut s = current_step()?;
	let ram = &c.mem.ram;
	if kind == "c14-exhibit" {
		return if s.orbit { crate::orbit_c11::museum::capture(c, s.field) } else { None };
	}
	if kind.starts_with("c13-") {
		return if s.orbit { crate::orbit_c13::capture(c, s.field, kind) } else { None };
	}
	if kind == "c11-demo" {
		if s.orbit { let _ = crate::orbit_c11::edges::demo(c, s.field); }
		return None;
	}
	if s.orbit && kind == "front-box" && let Some(field) = crate::orbit_c11::front(c, s.field) {
		return Some(field);
	}
	if kind.starts_with("front-") {
		let ctx = if kind == "front-tree" {
			let ctx = c.g(5) as u32;
			valid_slot(c, ctx)?;
			ctx
		} else {
			0x306e00
		};
		if kind == "front-modal" {
			// Only the card branch shared by the owned slot flows.
			if word(ram, 0x306d40) != 1
				|| !matches!(word(ram, crate::nm1_native::MSG_W),
				3..=8 | 12..=15 | 19..=27 | 29..=33)
			{
				return None;
			}
		}
		return front(ram, ctx, s.field).then_some(s.field);
	}
	let l = s.resolve(ram)?;
	if s.orbit && kind == "world-box" && word(ram, l.flag) == 10 {
		return crate::orbit_c11::inscription(c, s.field);
	}
	if kind.starts_with("world-") {
		let ok = word(ram, l.flag) == 1 && crate::p2k_box::orbit_continue::still_owned(ram, s.field);
		if !ok { crate::p2k_box::release_picture(s.field); }
		let page = s.checked(ram, l.page(ram, l.context(ram), s.native));
		s.publish(ram, page);
		return ok.then_some(s.field);
	}
	if kind.starts_with("wheel-") {
		if rac_engine::draw_gate::diagnostic() {
            eprintln!("wheel38 field={} native={} orbit={} ring={} pause={} ui={} ach={} modal={}",
              s.field,s.native,s.orbit,l.ring(ram),crate::pause_root::paused(),rac_engine::ui::is_open(),rac_engine::achievements::is_open(),crate::omni_pc::modal());
        }
        if !s.native || !s.orbit || (!l.ring(ram) && ((!crate::retail_ui::active() && l.wheel_pass != 0x4d04a8) || !crate::native_hud::enabled()))
			|| crate::pause_root::paused() || rac_engine::ui::is_open()
			|| rac_engine::achievements::is_open() || crate::omni_pc::modal() {
			return None;
		}
		// Two wheel vtable methods also adjust colour/width. Reach through
		// their saved RA to select only the wheel's calls to the paint leaf.
		let sp = c.g(29) as u32 & 0x01ff_ffff;
		let ours = match kind {
			"wheel-icon" => matches!(
				word(ram, sp + 0x18).wrapping_sub(l.wheel_pass),
				0x378 | 0x388 | 0x390 | 0x420
			),
			"wheel-edge" => word(ram, sp + 0x28) == l.wheel_pass + 0xac0,
			_ => true,
		};
		if !ours && rac_engine::draw_gate::diagnostic() {eprintln!("wheel38 saved-ra mismatch");}
        return (ours && wheel_paint(l, ram, s.field, kind)).then_some(s.field);
	}
	if kind.starts_with("shop-") {
		let shop = l.shop(ram)?;
		if s.ready != Some(Page::Shop(shop)) || l.page(ram, l.context(ram), s.native) != Page::Shop(shop) {
			return None;
		}
		let take = s.native
			&& match kind {
				"shop-offer" | "shop-label" => shop == 0,
				"shop-armor" => shop == 3,
				"shop-model" | "shop-submit" => matches!(shop, 3 | 5),
				"shop-backdrop" => true,
				_ => false,
			};
		if !take { return None; }
		if s.orbit && shop != 5 && !crate::orbit_passage::signal::shop_draw(
			ram, l.context(ram)?, l.vendor, s.field
		) { return None; }
		return Some(s.field);
	}
	let (ctx, slot) = if kind == "page-tree" {
		let p = c.g(5) as u32;
		(Some(p), Some(valid_slot(c, p)?))
	} else {
		(l.context(ram), None)
	};
	let page = s.checked(ram, l.page(ram, ctx, s.native));
	s.publish(ram, page);
	if s.orbit && kind == "pause-box" && c.pc == l.root + 0x30c0
		&& matches!(word(ram, crate::nm1_native::MSG_W), 9 | 10 | 16 | 17)
	{
		let ctx = ctx?;
		let p = (0..16).rev().map(|i| word(ram, ctx + 0xdc + i * 4))
			.find(|&v| v != 0)?;
		if !ptr(p) || l.identify(ram, p) != Some(0x2888) || word(ram, p) != 1
			|| word(ram, p+12) != crate::nm3_save::input_of(l.root) { return None; }
		return crate::orbit_c11::pause(c, s.field, l.root + 0x30c0, l.box_state);
	}
	if s.orbit && s.native && l.page(ram, ctx, true) == Page::Shop(0) && slot == Some(27) {
		let selected = word(ram, l.vendor + 0x80);
		let count = word(ram, l.vendor + 0x740);
		let extra = selected < count && count <= 66
			&& ram.get((l.vendor + 0x153 + selected * 20) as usize) == Some(&1);
		let caught = crate::orbit_c11::vendor(c, s.field, l.vendor, l.handler(0x15b68));
		if extra || caught.is_some() || crate::vendor_native::current()
			.is_some_and(|site| site.base == l.vendor && crate::orbit_c11::popup_active(ram, site)) {
			crate::orbit_passage::signal::begin_shop(s.field);
			return caught;
		}
	}
	if s.orbit && page == Page::Empty && l.root == 0x46d018 {
		if let Some(index) = slot {
			let _ = crate::orbit_c11::edges::phoenix(c, s.field, index);
		}
	}
	let skip = match kind {
		"page-tree" => match page {
			Page::Menu(_) | Page::Map => matches!(slot?, 13..=20 | 27 | 28),
			Page::Shop(shop) => matches!(slot?, 27 | 28)
				&& (!s.orbit || shop == 5 || crate::orbit_passage::signal::shop_draw(
					ram, ctx?, l.vendor, s.field
				)),
			_ => false,
		},
		"trophy-model" | "trophy-submit" => page == Page::Menu(0x1b348),
		"log-icon" => page == Page::Menu(0x22d78),
		"pause-backdrop" => matches!(page, Page::Menu(_) | Page::Map | Page::Tail),
		"pause-box" | "pause-dim" | "pause-text" => matches!(page, Page::Menu(_) | Page::Map),
		_ => false,
	};
	if skip && kind == "pause-backdrop" && s.native && s.orbit
        // draw_gate already verified the full painter. Check the actual JAL,
        // freeze and copy mode here. GS still checks the exact strip and stamp.
        && c.pc == l.root - 0x1060 && l.copy_mode(ram)
        && rd(ram, (c.g(31) as u32).checked_sub(8)?) == Some(0x0c00_0000 | (c.pc >> 2))
        && word(ram, l.freeze) != 0 {
		OMITTED.store(s.field + 1, std::sync::atomic::Ordering::Release);
	}
	skip.then_some(s.field)
}

// Re-sample only at the end of the current submission. Never grant a
// retrospective skip. An unknown child or a popup still wins.
static RESTORED_OFFER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn restored_offer(pic: u64) -> bool {
    pic == 1 && RESTORED_OFFER.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) fn finish_shop(ram: &[u8], pic: u64) {
    use crate::orbit_passage::signal;
    // On a direct vendor restore the first step may predate overlay
    // registration. Discover the verified handler before publishing the GS job.
    if pic == 1 {
        let offer = crate::vendor_native::current().or_else(|| crate::vendor_native::discover(ram))
            .and_then(|site| crate::modern2_vendor::read(ram, site)).is_some();
        RESTORED_OFFER.store(offer, std::sync::atomic::Ordering::Release);
        if offer && signal::shop_picture(pic).is_none() {
            if let Some(l) = LEVELS.iter().find(|l| l.present(ram) && matches!(l.shop(ram), Some(0 | 3)))
                && let Some(ctx) = l.context(ram) {
                signal::shop_draw(ram, ctx, l.vendor, 0);
            }
        }
    }
    let Some(s) = current_step().filter(|s| s.native && s.orbit && s.field + 1 == pic) else { return };
    let Some(l) = s.level.filter(|l| l.present(ram)) else { return };
    let Some(ctx) = l.context(ram) else { return };
    if pic == 1 && matches!(l.shop(ram), Some(0 | 3)) && signal::shop_picture(pic).is_none()
        && matches!(l.page(ram, Some(ctx), true), Page::Shop(0 | 3) | Page::Empty) {
        let ok = signal::shop_draw(ram, ctx, l.vendor, s.field);
        if rac_engine::draw_gate::diagnostic() { eprintln!("vendor41 restored={ok}"); }
    }
    // The exit into Challenges has one undecorated dim between the two
    // menus. Use the incoming shell only on a verified shop-to-menu edge.
    if pic > 2 && signal::shop_picture(pic).is_none()
        && (1..=2).any(|n| signal::shop_picture(pic - n).is_some())
        && matches!(l.page(ram, Some(ctx), true), Page::Menu(-0x15e0 | -0xd58 | 0 | 0x16eb0) | Page::Tail) {
        record(s.field, true, false);
        if rac_engine::draw_gate::diagnostic() { eprintln!("vendor41 transition={pic}"); }
    }
}
