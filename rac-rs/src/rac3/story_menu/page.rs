use super::{Action, Content, Frame, Kind, View, active, arena, picture, request};
use crate::host_screens;
use rac_engine::ui::{inline,input::Device,kit::{Scale,skin2::{self as k,col}},prim::{Align,FontRole,Prim,Rect,Symbol}};
use crate::modern2_pause::Look;
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::{event::{ElementState,MouseButton,WindowEvent},keyboard::{KeyCode, PhysicalKey}};

pub(super) const PRIMARY:Rect = Rect::new(694.0,533.0,450.0,61.0);
pub(super) const SECONDARY:Rect = Rect::new(136.0,533.0,518.0,61.0);
const ART:u32 = 0xb840;

struct Shown { view:Frame, scale:Scale, hover:Option<usize> }
static SHOWN:Mutex<Option<Shown>> = Mutex::new(None);
pub fn shown() -> bool { active() && SHOWN.lock().unwrap().is_some() }

fn build(f:&View, look:Look) -> Vec<Prim> {
	let mut out = vec![Prim::Backdrop {blur_px:6.0,scrim:col::NAVY_SCRIM}];
	k::frame_window(&mut out);
	let bar = Rect::new(84.0,65.0,1112.0,72.0);
	k::header(&mut out,bar);
	k::text(&mut out,136.0,bar.cy(),FontRole::Condensed,31.0,col::GOLD,Align::Left,810.0,0.04,&f.title);
	let panel = |out:&mut Vec<Prim>| k::side_panel(out,Rect::new(84.0,154.0,1112.0,488.0));
	if matches!(f.content,Content::Trophy {..}) {
		rac_engine::vendor_page::around_preview(&mut out,super::trophy::WINDOW,panel);
	} else { panel(&mut out); }
	let lang = look.lang.min(4);
	// [P90 UI] The fonts have no pad shapes: a chip, never a letter.
	let lead = |s,key:&str| crate::kbm_prompts::lead(look,s,key);
	let confirm = &lead(Symbol::Cross,"Enter");
	let (left,right) = if look.device==Device::Keyboard { ("Q".to_string(),"E".to_string()) }
		else { let (l,r) = look.glyphs.shoulders(); (inline::key(l),inline::key(r)) };
	match &f.content {
		Content::Map(_) => unreachable!("the map uses the shared live picture window"),
		Content::Trophy {rank,total,..} => {
			k::text(&mut out,1144.0,bar.cy(),FontRole::Condensed,23.0,col::TEXT,Align::Right,246.0,0.0,
				&format!("{left}    {rank} / {total}    {right}"));
			k::text(&mut out,640.0,596.0,FontRole::SemiBold,26.0,col::GOLD_LIGHT,Align::Center,998.0,0.0,&f.heading);
		}
		Content::Arena(data) => {
			arena::body(&mut out,f,data,&lead,lang);
			return out;
		}
		Content::Sketch {selected,total,image} => {
			let scale = (1000.0/image.0 as f32).min(454.0/image.1 as f32);
			let (w,h) = (image.0 as f32*scale,image.1 as f32*scale);
			let rect = Rect::new(640.0-w*0.5,398.0-h*0.5,w,h);
			out.push(Prim::Image {rect,id:ART,radius:0.0,tint:col::WHITE});
			k::text(&mut out,1144.0,bar.cy(),FontRole::Condensed,23.0,col::TEXT,Align::Right,246.0,0.0,
				&format!("{left}    {} / {total}    {right}",selected+1));
		}
		Content::Issue {selected,message,locked} => {
			let nav = inline::up_down();
			k::text(&mut out,1144.0,bar.cy(),FontRole::Condensed,23.0,col::TEXT,Align::Right,182.0,0.0,&format!("{nav}   {} / 5",selected+1));
			k::text(&mut out,136.0,221.0,FontRole::Condensed,33.0,col::GOLD_LIGHT,Align::Left,1008.0,0.01,&f.heading);
			k::fade_line(&mut out,136.0,1144.0,257.0);
			if !message.is_empty() {
				k::text(&mut out,640.0,374.0,FontRole::SemiBold,25.0,col::CYAN,Align::Center,980.0,0.01,message);
			}
			let back = ["Back","Retour","Zurück","Volver","Indietro"][lang];
			k::text(&mut out,136.0,563.0,FontRole::SemiBold,21.0,col::LABEL,Align::Left,490.0,0.0,
				&format!("{}   {back}",lead(Symbol::Triangle,"Esc")));
			if !locked { k::button(&mut out,PRIMARY,true,confirm,["Play","Jouer","Spielen","Jugar","Gioca"][lang]); }
		}
		Content::Result => {
			k::button(&mut out,PRIMARY,true,confirm,["Continue","Continuer","Weiter","Continuar","Continua"][lang]);
		}
		Content::Question {first,second,prompt,..} => {
			let ending = f.site.kind == Kind::Ending;
			let (a,b) = &if ending { (lead(Symbol::Circle,"Enter"),lead(Symbol::Square,"F")) }
				else { (confirm.clone(),lead(Symbol::Triangle,"Esc")) };
			let prompt = prompt.replace('○',a).replace('□',b);
			let lines = crate::modern2_grid_page::wrap(&prompt,80);
			let step = 34.0f32.min(274.0/lines.len().max(1) as f32);
			let y = 343.0-step*(lines.len() as f32-1.0)*0.5;
			for (i,line) in lines.iter().enumerate() {
				k::text(&mut out,640.0,y+step*i as f32,FontRole::Regular,step*0.68,col::BODY,Align::Center,990.0,0.0,line);
			}
			k::button(&mut out,SECONDARY,false,b,second);
			k::button(&mut out,PRIMARY,true,a,first);
		}
	}
	let result = matches!(f.content, Content::Result);
	for (i,(name,value)) in f.rows.iter().enumerate() {
		let y = if result { 249.0+i as f32*88.0 } else { 295.0+i as f32*58.0 };
		let rect = Rect::new(136.0,y-24.0,1008.0,48.0);
		k::row_box(&mut out,rect,k::CUT_ROW,false,false);
		k::text(&mut out,167.0,y,FontRole::SemiBold,19.0,col::LABEL,Align::Left,596.0,0.02,name);
		k::text(&mut out,1113.0,y,FontRole::Condensed,26.0,col::CYAN,Align::Right,330.0,0.0,value);
	}
	out
}

pub fn page(g:&mut Gpu, pic:u64) -> bool {
	let Some(view) = picture(pic).filter(|_|crate::modern2_style::style().modern()) else {
		*SHOWN.lock().unwrap() = None;
		return false;
	};
	host_screens::device_frame();
	let look = host_screens::look();
	if let Content::Trophy {model,..} = &view.content {
		if !super::trophy::show(g,model) {
			*SHOWN.lock().unwrap() = None;
			return false;
		}
	}
	if let Content::Sketch {image,..} = &view.content {
		let guard = SHOWN.lock().unwrap();
		let same = guard.as_ref().is_some_and(|s| matches!(&s.view.content,
			Content::Sketch {image:old,..} if std::sync::Arc::ptr_eq(old,image)));
		if !same { crate::icons::put(ART,(**image).clone()); }
	}
	if let Content::Arena(data) = &view.content {
		if let Some(image) = &data.picture {
			let guard = SHOWN.lock().unwrap();
			let same = guard.as_ref().is_some_and(|s| matches!(&s.view.content,
				Content::Arena(old) if old.picture.as_ref().is_some_and(|p| std::sync::Arc::ptr_eq(p,image))));
			if !same { crate::icons::put(arena::ART,(**image).clone()); }
		}
	}
	if let Content::Map(data) = &view.content {
		let guard = SHOWN.lock().unwrap();
		let same = guard.as_ref().is_some_and(|s| matches!(&s.view.content,
			Content::Map(old) if data.same_photo(old)));
		drop(guard);
		if !super::local_map::show(g,&view,data,look,same,pic) {
			*SHOWN.lock().unwrap() = None;
			return false;
		}
	} else {
		let mut prims=build(&view,look);
		if crate::orbit::enabled(){
			let mut p=rac_engine::ui::orbit::Page::new(85);
			p.window=matches!(view.content,Content::Trophy{..});
			p.tilt=!p.window;
			rac_engine::ui::orbit::paint::adapt(&mut prims);
            if matches!(view.content,Content::Issue{..}){rac_engine::ui::orbit::pages::issue(&mut p,&mut prims);}
			g.ui_gpu.orbit.show(p);
		}
		host_screens::commit_page(g,prims);
	}
	let (w,h) = g.win_size();
	let mut guard = SHOWN.lock().unwrap();
	let hover = guard.as_ref().filter(|s|s.view.site==view.site).and_then(|s|s.hover);
	*guard = Some(Shown { view, scale:Scale::fit(w,h), hover });
	true
}

pub fn event(pos:Option<(f32,f32)>, event:&WindowEvent) -> bool {
	let mut guard = SHOWN.lock().unwrap();
	let Some(s) = guard.as_mut() else { return false; };
	if !active() {
		// The last arena picture may outlive its controller by one field.
		return matches!(s.view.content,Content::Arena(_)) && matches!(event,
			WindowEvent::MouseInput { state:ElementState::Pressed,button:MouseButton::Left,.. });
	}
	match event {
		WindowEvent::CursorMoved {position,..} => {
			if let Content::Arena(data) = &s.view.content {
				let (x,y) = s.scale.to_design(position.x as f32,position.y as f32);
				let next = arena::hit(data,x,y);
				if let Some(i) = next.filter(|&i|Some(i)!=s.hover && data.list.is_some_and(|l|l.first+i!=l.selected)) {
					request(&s.view,Action::Hover(i));
				}
				s.hover = next;
			}
			false
		}
		WindowEvent::MouseInput { state:ElementState::Pressed,button:MouseButton::Left,.. } => {
			if matches!(s.view.content,Content::Sketch {..}|Content::Trophy {..}) { return false; }
			let Some((x,y)) = pos.map(|(x,y)|s.scale.to_design(x,y)) else { return true; };
			if matches!(s.view.content,Content::Map(_)) {
				// Only the primary hit goes through the physical menu binding.
				return !super::map_active() || !rac_engine::ui::kit::area_map::ACTION.contains(x,y);
			}
			if let Content::Arena(data) = &s.view.content {
				if let Some(action) = arena::click(data,x,y) { request(&s.view,action); }
				// Never also feed the unqualified button to the host Menu layer.
				return true;
			}
			let first = PRIMARY.contains(x,y);
			if matches!(s.view.content, Content::Question {..}) {
				if first || SECONDARY.contains(x,y) { request(&s.view,Action::Answer(first)); }
				return true;
			}
			// A real click inside the play/continue button reaches the regular
			// menu binding and all game-side checks. No injected button presses.
			!first || matches!(s.view.content,Content::Issue {locked:true,..})
		}
		WindowEvent::KeyboardInput {event,..} if matches!(&s.view.content,Content::Arena(data) if !data.vendor.is_empty())
			&& event.state==ElementState::Pressed && event.physical_key==PhysicalKey::Code(KeyCode::KeyF) => {
			if !event.repeat { request(&s.view,Action::Vendor); }
			true
		}
		WindowEvent::KeyboardInput {event,..} if s.view.site.kind==Kind::Ending && event.state==ElementState::Pressed => {
			let first = match event.physical_key {
				PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => true,
				PhysicalKey::Code(KeyCode::KeyF) => false,
				_ => return false,
			};
			if !event.repeat { request(&s.view,Action::Answer(first)); }
			true
		}
		_ => false,
	}
}
