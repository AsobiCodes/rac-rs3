//! Interactive card prompts interrupt the slot picker. They own their own
//! physical input in both title and pause menus. Never queue a slot action,
//! synthesize a press, or answer an earlier question on their behalf.
mod reader;
#[cfg(test)]
mod tests;
use crate::{button_swap, host_screens, modern2_pause::Look, nm3_save::{CROSS,CIRCLE,TRIANGLE}};
use rac_engine::ui::{Device, kit::{Scale,skin2::{self as k,col}}, prim::{Align,FontRole,Prim,Rect,Symbol}};
use rac_engine::viewer::{Gpu,targets::{RETAIL_HD_TEX,RETAIL_OV_TEX}};
use std::{collections::VecDeque,sync::{Arc,Mutex,atomic::{AtomicU16,Ordering::Relaxed}}};
use winit::event::{ElementState,MouseButton,WindowEvent};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Owner { Title, Pause }

#[derive(Debug,PartialEq,Eq)]
struct Prompt { message:String, primary:String, secondary:Option<String>, mask:u16 }

#[derive(Debug,PartialEq,Eq)]
struct Dialog { owner:Owner, msg:u32, prompt:Option<Prompt> }
type Frame = Arc<Dialog>;

const TITLE:u16 = 0x100;
const PAUSE:u16 = 0x200;
const ANSWER:u16 = CROSS | CIRCLE | TRIANGLE;
const PRIMARY:Rect = Rect::new(222.0,469.0,400.0,56.0);
const SECONDARY:Rect = Rect::new(658.0,469.0,400.0,56.0);
const SINGLE:Rect = Rect::new(440.0,469.0,400.0,56.0);

#[derive(Default)]
struct State {
	frames:VecDeque<(u64,Option<Frame>)>,
	release:bool,
	shown:Option<(Frame,Scale)>,
}

static STATE:Mutex<Option<State>> = Mutex::new(None);
static CURRENT:AtomicU16 = AtomicU16::new(0);
static LEFT:AtomicU16 = AtomicU16::new(0);

pub(crate) fn title() -> bool { CURRENT.load(Relaxed)&TITLE!=0 }
pub(crate) fn pause() -> bool { CURRENT.load(Relaxed)&PAUSE!=0 }
pub(crate) fn custom() -> bool { CURRENT.load(Relaxed)&ANSWER!=0 }

static SLOT_A: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn slot_a() -> bool { SLOT_A.load(Relaxed) && crate::pause_root::draw::enabled() }

pub(crate) fn claimed(field:u64, msg:u32, title:bool) -> bool {
	let guard = STATE.lock().unwrap();
	let Some((k,Some(d))) = guard.as_ref().and_then(|s| s.frames.back()) else { return false };
	*k == field && d.msg == msg && (d.owner == Owner::Title) == title && d.prompt.is_some()
}

pub(crate) fn bindings() -> Option<rac_engine::input::kbm::MenuCtx> {
	let confirm = CURRENT.load(Relaxed)&ANSWER;
	if confirm==0 { return None; }
	Some(keys(confirm,LEFT.load(Relaxed),button_swap::on(&crate::options::get())))
}

// game.rs swaps the merged pad after keyboard evaluation. Translate the
// requested button back to the physical one for both Enter and left click.
fn keys(confirm:u16, alt:u16, swapped:bool) -> rac_engine::input::kbm::MenuCtx {
	rac_engine::input::kbm::MenuCtx {
		confirm:button_swap::swap(confirm,swapped),alt:button_swap::swap(alt,swapped),..crate::menu_keys::RETAIL
	}
}

// Hold a press across page changes until physically released, even if it
// was already eaten by a slot page or its keyboard mapping just changed.
fn filter(release:&mut bool, changed:bool, raw:u16, buttons:&mut u16) {
	*release = (changed || *release) && raw & ANSWER!=0;
	if *release { *buttons &= !ANSWER; }
}

pub(crate) fn field(ram:&[u8], field:u64, top:u32, root:u32, enabled:bool, raw:u16, buttons:&mut u16) {
	let alt = enabled && crate::pause_root::draw::enabled()
		&& crate::pause_root::rd(ram,0x1d52fc).filter(|p| (0x100000..0x2000000).contains(p))
			.and_then(|p| ram.get(p as usize + 0x550)).is_some_and(|&v| v != 0);
	SLOT_A.store(alt,Relaxed);
	let dialog = enabled.then(|| reader::read(ram,top,root)).flatten()
		.filter(|f| f.owner!=Owner::Title || crate::modern2_title::enabled()).map(Arc::new);
	let mut guard = STATE.lock().unwrap();
	let s = guard.get_or_insert_with(Default::default);
	if !enabled || s.frames.back().is_some_and(|(k,_)| field<=*k || field-*k>64) {
		*s = State::default();
	}
	let prev = s.frames.back().and_then(|(_,v)|v.as_ref());
	let changed = prev!=dialog.as_ref();
	let publish = prev.is_some() || dialog.is_some();
	if changed { LEFT.store(0,Relaxed); }
	let code = dialog.as_ref().map_or(0,|f| {
		let who = if f.owner==Owner::Title { TITLE } else { PAUSE };
		who | f.prompt.as_ref().map_or(0,|p|p.mask)
	});
	CURRENT.store(code,Relaxed);
	filter(&mut s.release,changed,raw,buttons);
	if publish {
		if s.frames.len()==64 { s.frames.pop_front(); }
		s.frames.push_back((field,dialog));
	}
}

fn build(p:&Prompt, look:Look) -> Vec<Prim> {
	let mut out = vec![Prim::Backdrop {blur_px:6.0,scrim:col::NAVY_SCRIM}];
	k::frame_window(&mut out);
	k::side_panel(&mut out,Rect::new(168.0,144.0,944.0,432.0));
	let lines = crate::modern2_grid_page::wrap(&p.message,71);
	let step = 32.0f32.min(236.0/lines.len().max(1) as f32);
	let y = 304.0-step*(lines.len() as f32-1.0)*0.5;
	for (i,line) in lines.iter().enumerate() {
		k::text(&mut out,640.0,y+step*i as f32,FontRole::Regular,step*0.68,col::BODY,Align::Center,828.0,0.0,line);
	}
	k::fade_line(&mut out,222.0,1058.0,441.0);
	let swapped = button_swap::on(&crate::options::get());
	let mut button = |rect:Rect,primary:bool,mask:u16,label:&str| {
		let key = if look.device==Device::Pad { "" } else if mask==TRIANGLE { "Esc" } else { "Enter" };
		k::button(&mut out,rect,primary,key,label);
		if look.device==Device::Pad {
			let face = match button_swap::swap(mask,swapped) {
				TRIANGLE=>Symbol::Triangle, CIRCLE=>Symbol::Circle, _=>Symbol::Cross
			};
			let rect = Rect::new(rect.x+18.0,rect.cy()-12.0,24.0,24.0);
			out.push(Prim::Glyph {rect,kind:look.glyphs.glyph(face),colour:rac_engine::ui::theme::symbol_colour(face)});
		}
	};
	if let Some(no) = &p.secondary {
		button(PRIMARY,true,p.mask,&p.primary);
		button(SECONDARY,false,TRIANGLE,no);
	} else { button(SINGLE,true,p.mask,&p.primary); }
	out
}

pub(crate) fn page(g:&mut Gpu, pic:u64) -> bool {
	let mut guard = STATE.lock().unwrap();
	let Some(s) = guard.as_mut() else { return false };
	let view = [1,0].into_iter().find_map(|lag| s.frames.iter().rev()
		.find(|(k,_)| Some(*k)==pic.checked_sub(lag)).map(|(_,f)| f.clone())).flatten();
	let Some(view) = view.filter(|f| f.msg!=15).filter(|f| f.prompt.is_some() && crate::modern2_style::style().modern()) else {
		s.shown = None;
		return false;
	};
	let (w,h) = g.win_size();
	s.shown = Some((view.clone(),Scale::fit(w,h)));
	drop(guard);
	host_screens::device_frame();
	let bg = view.owner==Owner::Title && crate::modern2_title::bg_on();
	g.hud.retain(|q| (bg || q.tex!=RETAIL_OV_TEX) && q.tex!=RETAIL_HD_TEX);
	g.ui_gpu.set_scene(build(view.prompt.as_ref().unwrap(),host_screens::look()));
	true
}

fn hit(p:&Prompt, x:f32, y:f32) -> u16 {
	if p.secondary.is_some() {
		if PRIMARY.contains(x,y) { p.mask } else if SECONDARY.contains(x,y) { TRIANGLE } else { 0 }
	} else if SINGLE.contains(x,y) { p.mask } else { 0 }
}

// None continues normal window handling. Some bypasses any stale slot
// page hit targets. A click inside either button reaches its own menu bit.
pub(crate) fn event(pos:Option<(f32,f32)>, event:&WindowEvent) -> Option<bool> {
	if matches!(event,WindowEvent::MouseInput {state:ElementState::Released,button:MouseButton::Left,..}
		|WindowEvent::Focused(false)) { LEFT.store(0,Relaxed); }
	if CURRENT.load(Relaxed)==0 { return None; }
	if creating() || !custom() || !matches!(event,WindowEvent::MouseInput {state:ElementState::Pressed,button:MouseButton::Left,..}) {
		return Some(false);
	}
	let guard = STATE.lock().unwrap();
	let key = (|| {
		let s = guard.as_ref()?;
		let (shown,scale) = s.shown.as_ref()?;
		if s.frames.back()?.1.as_ref()?!=shown || s.release { return None; }
		let (x,y) = pos?;
		let (x,y) = scale.to_design(x,y);
		Some(hit(shown.prompt.as_ref()?,x,y))
	})().unwrap_or(0);
	LEFT.store(key,Relaxed);
	Some(key==0)
}

// Only PAL's "create missing game data" question. Overwrite is a different case.
pub(crate) fn creating() -> bool {
    CURRENT.load(Relaxed)!=0 && STATE.lock().unwrap().as_ref()
        .and_then(|s|s.frames.back()).and_then(|(_,v)|v.as_ref())
        .is_some_and(|d|d.msg==15)
}

pub(crate) fn failure(g:&mut Gpu,reason:&str) {
    use crate::l10n::word;
    let message=word(&[
        "Could not save: {}. Auto-save is off until the next successful save.",
        "Sauvegarde impossible : {}. La sauvegarde automatique reprendra apr\u{e8}s la prochaine sauvegarde r\u{e9}ussie.",
        "Speichern fehlgeschlagen: {}. Automatisches Speichern ist bis zum n\u{e4}chsten erfolgreichen Speichern aus.",
        "No se pudo guardar: {}. El autoguardado se reactivar\u{e1} cuando se guarde correctamente.",
        "Salvataggio non riuscito: {}. Il salvataggio automatico riprender\u{e0} al prossimo salvataggio riuscito."
    ]).replace("{}",reason.trim_end_matches('.'));
    let primary=word(&["Retry","R\u{e9}essayer","Erneut versuchen","Reintentar","Riprova"]);
    let secondary=Some(word(&["Continue","Continuer","Weiter","Continuar","Continua"]));
    g.ui_gpu.set_scene(build(&Prompt{message,primary,secondary,mask:CROSS},host_screens::look()));
}

pub(crate) fn mark(g:&mut Gpu) {
    let label=crate::l10n::word(&["Saving","Sauvegarde","Speichern","Guardando","Salvataggio"]);
    let mut v=g.ui_gpu.scene().unwrap_or_default().to_vec();
    v.push(Prim::RRect {rect:Rect::new(1076.,652.,174.,40.),radius:12.,fill:col::NAVY,border:None});
    v.push(Prim::RRect {rect:Rect::new(1090.,667.,10.,10.),radius:5.,fill:col::CYAN,border:None});
    k::text(&mut v,1170.,672.,FontRole::Regular,19.,col::WHITE,Align::Center,132.,0.,&label);
    g.ui_gpu.set_scene(v);
}
