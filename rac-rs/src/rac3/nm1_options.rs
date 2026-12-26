//! Front-end Options is a separate controller from in-game Options. The four
//! callbacks also do the language reload and the aspect-ratio update.
use crate::{modern2_audio as audio, modern2_audio_page as av, modern2_optlist_page::word,
	modern2_pause::Look, modern2_title::{REC, Req}, modern2_title_page as title,
	nm1_hush::tick, nm3_hand as nh, pause_root::{rd, CROSS, TRIANGLE, UP, DOWN}};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{UiSound, kit::page::{PageRow, PageScreen, Panel}};
use std::sync::Mutex;

const INPUT: u32 = 0x3b5890;
const PAGE: u32 = 0x1da168;
const TABLE: u32 = 0x37f830;
const ROWS: [(u32,u32); 4] = [(0x508,0x3b6588),(0x148,0x3b6608),(0x146,0x3b6620),(0x14f,0x3b65b8)];
const LANG: [&str; 5] = ["English", "Français", "Deutsch", "Español", "Italiano"];
const LABEL: [&str; 5] = ["Language", "Langue", "Sprache", "Idioma", "Lingua"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
	pub cur: usize,
	audio: audio::Facts,
	language: usize,
}

fn matches_code(ram: &[u8]) -> bool {
	rd(ram, INPUT) == Some(0x27bdffd0) && rd(ram, INPUT+4) == Some(0x8f83c134)
		&& rd(ram,INPUT+0x2c4) == Some(0x0c0ed7de) && rd(ram,0x3b5f78+0x54) == Some(0x0060f809)
}

fn on_page(ram: &[u8]) -> bool {
	if crate::pause_root::draw::enabled() { crate::pause_root::draw::front_record(ram, PAGE) }
	else { rd(ram, REC + 4) == Some(3) }
}

fn read(ram: &[u8]) -> Option<View> {
	if !on_page(ram) || rd(ram,PAGE)? != 1 || rd(ram,PAGE+4)? != 0x3b55d8
		|| rd(ram,PAGE+12)? != INPUT || rd(ram,PAGE+24)? != 1 || rd(ram,0x1d89e4)? != 0
		|| !matches_code(ram) || rd(ram,TABLE+64)? != 0 { return None; }
	for (i,(id,callback)) in ROWS.into_iter().enumerate() {
		let a = TABLE + 16*i as u32;
		if rd(ram,a)? != id || rd(ram,a+4)? != 1 || rd(ram,a+8)? != callback { return None; }
	}
	Some(View { audio: audio::read(ram,0)?, language: crate::l10n::index(*ram.get(crate::l10n::BYTE as usize)?), cur: 0 })
}

pub fn page(v: &View, look: Look) -> PageScreen {
	let mut screen = title::column(look,2,false);
	let lang = look.lang;
	let choices = av::rows(&v.audio, lang);
	let mut rows = vec![choices[4].clone(), choices[1].clone(), choices[0].clone(),
		PageRow { label: word(&LABEL,lang), value: LANG[v.language].into(), ..Default::default() }];
	for (i, row) in rows.iter_mut().enumerate() { row.selected = i == v.cur; }
	screen.panel = Panel::Rows { caption: word(&title::ROWS[2],lang), rows };
	screen.hints[0].text = word(&av::TOGGLE,lang);
	screen
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action { Toggle(usize), Back }
static QUEUE: Mutex<Option<Action>> = Mutex::new(None);

pub fn current(ram: &[u8], modern: bool) -> Option<View> {
	let view = if modern && on_page(ram) && nh::hooked(INPUT) { read(ram) } else { None };
	if view.is_none() { QUEUE.lock().unwrap().take(); }
	view
}

fn action(cur: &mut usize, edge: u16, req: Option<Req>) -> Option<Action> {
	if edge & TRIANGLE != 0 || req == Some(Req::Back) { return Some(Action::Back); }
	let n = ROWS.len();
	if let Some(Req::Row(i, confirm)) = req.filter(|r| matches!(r, Req::Row(i,_) if *i < n)) {
		*cur = i;
		return confirm.then_some(Action::Toggle(i));
	}
	if edge & DOWN != 0 { *cur = (*cur+1)%n; }
	else if edge & UP != 0 { *cur = (*cur+n-1)%n; }
	(edge & CROSS != 0).then_some(Action::Toggle(*cur))
}

pub fn step(cur: &mut usize, edge: u16, req: Option<Req>) {
	let last = *cur;
	if let Some(a) = action(cur,edge,req) {
		tick(if a == Action::Back { UiSound::Back } else { UiSound::Select });
		*QUEUE.lock().unwrap() = Some(a);
	} else if *cur != last { tick(UiSound::Move); }
}

pub fn flushed(c: &mut Cpu) {
	if matches_code(&c.mem.ram) { nh::install(c,INPUT,"rc3_title_options",hand); }
}

fn hand(c: &mut Cpu) -> bool {
	let Some(a) = QUEUE.lock().unwrap().take() else { return false };
	if c.g(4) as u32 != PAGE || read(&c.mem.ram).is_none() { return false; }
	let (r,pc,npc) = (c.r,c.pc,c.npc);
	match a {
		Action::Toggle(i) => { nh::call(c,ROWS[i].1,&[]); }
		Action::Back => {
			let main = nh::call(c,0x3b5388,&[]);
			nh::call(c,0x3e8780,&[main]);
			nh::call(c,0x3e73b0,&[PAGE]);
		}
	}
	(c.r,c.pc,c.npc) = (r,pc,npc);
	false
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn arrows_and_clicks_address_only_the_four_option_rows() {
		let mut cur = 0;
		assert_eq!(action(&mut cur,UP,None),None);
		assert_eq!(action(&mut cur,CROSS,None),Some(Action::Toggle(3)));
		assert_eq!(action(&mut cur,0,Some(Req::Row(4,true))),None);
		assert_eq!(action(&mut cur,0,Some(Req::Row(1,true))),Some(Action::Toggle(1)));
		assert_eq!(action(&mut cur,TRIANGLE,None),Some(Action::Back));
	}
	#[test]
	fn private_options_capture_when_available() {
		let Ok(mut ram) = std::fs::read("./p1dump/d1330.ram") else { return };
		let v = read(&ram).unwrap();
		assert!(v.audio.wide && v.audio.stereo && !v.audio.subtitles);
		let Panel::Rows {rows,..} = page(&v, Look::default()).panel else { panic!() };
		assert_eq!(rows.len(),4);
		assert_eq!(rows[3].value,"English");
		ram[TABLE as usize+8] ^= 1;
		assert!(read(&ram).is_none());
	}
}
