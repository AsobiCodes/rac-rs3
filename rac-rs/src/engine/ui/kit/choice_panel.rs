//! A compact choice list or confirmation. Render just the active state so
//! a confirmation never inherits rows or hit targets from the previous page.
use super::{skin2 as k, Hint, HintKind};
use k::col;
use crate::ui::{Device, GlyphSet, font::FontMeasure, prim::{Align, FontRole, Prim, Rect}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit { Row(usize), Accept, Back }

#[derive(Default)]
pub struct Panel {
	pub prims: Vec<Prim>,
	pub hits: Vec<(Rect, Hit)>,
}

impl Panel {
	pub fn hit(&self, x:f32, y:f32) -> Option<Hit> {
		self.hits.iter().find(|(r,_)| r.contains(x,y)).map(|(_,h)| *h)
	}
}

pub struct Choices<'a> {
	pub title: &'a str,
	pub rows: &'a [(&'a str, bool)],
	pub current: usize,
	pub question: Option<&'a str>,
	pub accept: &'a str,
	pub back: &'a str,
}

pub fn draw(c: Choices<'_>, device: Device, glyphs: GlyphSet) -> Panel {
	let mut panel = Panel::default();
	let out = &mut panel.prims;
	let h = if c.question.is_some() { 250.0 } else { 162.0 + 62.0*c.rows.len() as f32 };
	let body = Rect::new(380.0,360.0-h*0.5,520.0,h);
	k::scrim(out);
	k::frame_window(out);
	k::side_panel(out,body);
	let (x,w) = (body.x+46.0,body.w-92.0);
	k::text(out,body.cx(),body.y+49.0,FontRole::Condensed,31.0,col::GOLD,Align::Center,w,0.06,&c.title.to_uppercase());
	k::fade_line(out,x,x+w,body.y+77.0);
	if let Some(q) = c.question {
		k::text(out,body.cx(),body.y+115.0,FontRole::SemiBold,20.0,col::TEXT,Align::Center,w,0.0,q);
		let half = (w-14.0)*0.5;
		for (i,(text,hit)) in [(c.accept,Hit::Accept),(c.back,Hit::Back)].into_iter().enumerate() {
			let rect = Rect::new(x+i as f32*(half+14.0),body.bottom()-91.0,half,46.0);
			let kind = if i==0 { HintKind::Change } else { HintKind::Back };
			let leads = super::layout::leads(kind, device, glyphs);
			let (keys, end) = k::place_leads(&FontMeasure, &leads, rect.x+14.0, rect.cy(), 24.0);
			let ink = k::button_bg(out, rect, i==0);
			for key in keys { k::lead(out,&key,glyphs); }
			k::text(out,(end+rect.right())*0.5,rect.cy(),FontRole::Condensed,18.0,ink,Align::Center,rect.right()-end-18.0,0.03,&text.to_uppercase());
			panel.hits.push((rect,hit));
		}
	} else {
		for (i,&(text,enabled)) in c.rows.iter().enumerate() {
			let rect = Rect::new(x,body.y+96.0+i as f32*62.0,w,54.0);
			let selected = c.current==i && enabled;
			k::row_box(out,rect,k::CUT_ROW,selected,!enabled);
			let (ink,_) = k::row_colours(selected,!enabled);
			k::text(out,rect.cx(),rect.cy(),FontRole::Condensed,23.0,ink,Align::Center,w-32.0,0.03,&text.to_uppercase());
			if enabled { panel.hits.push((rect,Hit::Row(i))); }
		}
		let hints = [Hint { kind: HintKind::Change,text:c.accept.into() }, Hint { kind: HintKind::Back,text:c.back.into() }];
		let boxes = k::hint_boxes(&FontMeasure,&hints,device,glyphs,body.cx(),body.bottom()-44.0);
		k::draw_hints(out,&boxes,glyphs);
		for b in boxes {
			panel.hits.push((b.rect,if b.kind==HintKind::Change { Hit::Accept } else { Hit::Back }));
		}
	}
	panel
}

#[test]
fn choices_suppress_disabled_and_confirmed_rows() {
	let build = |question| draw(Choices {
		title:"Pause", rows:&[("A",true),("B",false)], current:0,
		question, accept:"Yes", back:"No",
	}, Device::Keyboard, GlyphSet::default());
	let open = build(None);
	assert!(open.hits.iter().any(|(_,h)| *h==Hit::Row(0)));
	assert!(!open.hits.iter().any(|(_,h)| *h==Hit::Row(1)));
	let ask = build(Some("Continue?"));
	assert_eq!(ask.hits.len(),2);
	for &(r,h) in &ask.hits {
		assert_eq!(ask.hit(r.cx(),r.cy()),Some(h));
		assert!(!matches!(h,Hit::Row(_)));
	}
}
