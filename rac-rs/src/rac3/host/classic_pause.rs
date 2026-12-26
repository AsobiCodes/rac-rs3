//! Only replace the list inside the gold pause frame. The retail border,
//! background, F6 hint and child pages stay in the original picture.
//! PC Options is a host row. The guest has storage for either eight
//! ordinary rows or nine including End Challenge and must never index ten.
use crate::{modern2_pause::{self, Look}, pause_root::Facts};
use rac_engine::ui::{kit::{layout::Line, page::{MenuBox, MenuButton, PageLayout, PageScreen}, skin2, text, Scale},
	prim::{Align, FontRole, Prim, Rect, Rgba}, skin::Skin};

pub(super) fn page(f: &Facts, look: Look, win: (u32, u32), picture: [f32;4]) -> (PageScreen, PageLayout, Vec<Prim>) {
	let mut menu = modern2_pause::game_rows(f, look);
	menu.push(MenuButton {
		text: modern2_pause::PC_OPTIONS[look.lang.min(4)].into(),
		live: true, selected: f.cur == f.rows.len(),
	});
	let page = PageScreen { menu, device: look.device, glyphs: look.glyphs, ..Default::default() };
	let mut layout = PageLayout {
		menu: Vec::new(), panel: None, dialog: None, hints: Vec::new(), footer: None, shell: None, skin: Skin::V2,
	};
	// Use the very same viewport as the guest overlay, including letterbox
	// and ultrawide side gutters. The root scales vertically by 0.09 per row.
	let sc = Scale::fit(win.0,win.1);
	let [x,y,w,h] = picture;
	let (l,t) = sc.to_design(x,y);
	let (r,b) = sc.to_design(x+w,y+h);
	let height = (b-t) * (0.517 + 0.030 * (f.rows.len() as f32 - 8.));
	let body = Rect::new(l+(r-l)*0.264, (b+t-height)*0.5, (r-l)*0.472, height);
	let pitch = (body.h-10.) / page.menu.len() as f32;
	let mut out = Vec::new();
	let fill = |rect,hex| Prim::RRect { rect, radius:0., fill:Rgba::rgb(hex), border:None };
	out.push(fill(body,0x492609));
	for (i,item) in page.menu.iter().enumerate() {
		let row = Rect::new(body.x+5., body.y+5.+pitch*i as f32, body.w-10., pitch);
		let bar = Rect::new(row.x+row.w*0.03,row.bottom()-1.,row.w*0.94,1.8);
		if i+1 < page.menu.len() { out.push(fill(bar,0x764618)); }
		if item.selected {
			out.push(fill(row.inset(2.),0x875215));
			out.push(fill(Rect::new(row.x+2.,row.y+2.,row.w-4.,1.),0xc5882d));
			for x in [row.x + 8., row.right()-11.] {
				out.push(fill(Rect::new(x,row.cy()-pitch*0.24,3.,pitch*0.48),0xffcf65));
			}
		}
		let colour = if !item.live { 0x908274 } else if item.selected { 0xfff6d8 } else { 0xffcf72 };
		let label = text::upper(&item.text);
		for (d,hex) in [(1.8,0x251002),(0.,colour)] {
			skin2::text(&mut out,row.cx()+d,row.cy()+d,FontRole::SemiBold,pitch*0.62,
				Rgba::rgb(hex),Align::Center,row.w-44.,0.105,&label);
		}
		layout.menu.push(MenuBox {rect:row,bar,text:Line {text:label,x:row.cx(),y:row.cy()}});
	}
	(page,layout,out)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::pause_root::{Row,UP,DOWN,CROSS};
	use crate::nm2_pause::{Act,Root};
	use rac_engine::ui::kit::page::PageHit;

	#[test]
	fn classic_pc_row_is_live_after_special_with_or_without_end_challenge() {
		for n in [8,9] {
			let mut f=Facts { cur:n, ..Default::default() };
			if n==9 { f.rows.push(Row{text:0x1663,live:true}); }
			for text in [0x174,0x102,0x103,0x104,0x105,0x107,0x106,0x522] {
				f.rows.push(Row{text,live:text!=0x104});
			}
			for (win,rect) in [((2560,1440),[0.,0.,2560.,1440.]),((3440,1440),[440.,0.,2560.,1440.]),((1280,960),[0.,0.,1280.,960.])] {
				let (p,l,prims) = page(&f,Look::default(),win,rect);
				assert_eq!(p.menu.len(),n+1);
				assert_eq!(l.menu[n].text.text,"PC OPTIONS");
				assert!(p.menu[n].selected && !prims.is_empty());
				for (i,m) in l.menu.iter().enumerate() {
					assert_eq!(l.hit(&p,m.rect.cx(),m.rect.cy()),if p.menu[i].live {PageHit::Menu(i)} else {PageHit::None});
				}
				assert_eq!(l.hit(&p,640.,692.),PageHit::None);
				let on: Vec<_> = p.menu.iter().map(|m|m.live).collect();
				let mut root=Root::default();
				let step=|root:&mut Root,mut b| root.field(&on,0,&mut b,None,|_|{});
				step(&mut root,0);
				step(&mut root,UP);
				assert_eq!(root.sel,n);
				step(&mut root,0);
				assert_eq!(step(&mut root,CROSS),Some(Act::Row(n as u32)));
				step(&mut root,0);
				step(&mut root,DOWN);
				assert_eq!(root.sel,0);
			}
		}
	}
}
