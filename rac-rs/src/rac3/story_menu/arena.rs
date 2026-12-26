//! The arena and the Phoenix share a shell, with separate list callbacks.
//! Keep their navigation and acceptance intact and leave nested views alone.
use super::{Action, Content, Site, View, challenges, facts::{text,visible}, nh, rd, imm, page::{PRIMARY,SECONDARY}};
use ee_oracle::cpu::Cpu;
use rac_engine::ui::{kit::skin2::{self as k,col},prim::{Align,FontRole,Prim,Rect,Symbol}};
use std::sync::Arc;

pub(super) const ART:u32 = 0xb842;

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Data {
	pub slots:Vec<String>,
	pub brief:String,
	pub vendor:String,
	pub list:Option<challenges::List>,
	pub picture:Option<Arc<crate::icons::Img>>,
}

pub(super) fn read(ram:&[u8],s:Site,cache:&mut crate::menu_sites::Photo) -> Option<View> {
	let d = s.draw;
	let r = |a|rd(ram,a).unwrap_or_default();
	if r(d+0x38)!=0x24041936 || r(d+0x68)!=0x24041ad1 || r(d+0x14c)>>16!=0x9382
		|| r(d+0x90)!=(0xa3800000 | (r(d+0x14c)&65535)) || r(d+0x23c)!=0x30420080
		|| r(d+0x294)!=0x30420080 || r(d+0x248)!=r(d+0x2a0) || r(d+0x24c)!=0x24040004
		|| r(d+0x2a4)!=0x24040004 || r(d+0x2e0)!=0x0220202d
		|| ![0x248,0x2cc,0x2d4,0x2dc].iter().all(|off| {
			let a = d+*off;
			r(a)>>26==3 && (0x100000..0x1fff000).contains(&nh::jal_of(&r,a))
		}) || *ram.get(s.gp.wrapping_add(imm(r(d+0x14c))) as usize)? != 0 { return None; }
	if challenges::handles(ram,s)? {
		let mut view = challenges::read(ram,s)?;
		if let Content::Arena(data) = &mut view.content {
			// The game requests picture id + 10. Until that exact picture
			// finishes loading, leave the full panel to the current brief.
			data.picture = (|| {
				let id = data.list?.id;
				let node = crate::menu_sites::widgets::<29>(ram,s.ui,0x470000)?[28];
				if node==0 || rd(ram,node+0x48)?!=id+10 { return None; }
				cache.read(ram,node)
			})();
		}
		return Some(view);
	}
	let nodes = crate::menu_sites::widgets::<41>(ram,s.ui,0x470000)?;
	let title = visible(ram,nodes[7])?;
	let heading = visible(ram,nodes[15])?;
	if nodes[18]==0 || rd(ram,nodes[18]+12)?&1==0 { return None; }
	let brief = text(ram,rd(ram,nodes[18]+0x74)?,None)?;
	let slots = (36..41).filter_map(|i|visible(ram,nodes[i])).collect::<Vec<_>>();
	if !slots.contains(&heading) { return None; }
	// The button draws its own key.
	let vendor = visible(ram,nodes[10]).and_then(|_| super::facts::button(ram,rd(ram,nodes[10]+60)?)).unwrap_or_default();
	let mut rows = vec![];
	for (a,b) in [(25,26),(31,30)] {
		match (visible(ram,nodes[a]),visible(ram,nodes[b])) {
			(Some(k),Some(v)) => rows.push((k,v)),
			(None,None) => {},
			_ => return None,
		}
	}
	let data = Data {slots,brief,vendor,list:None,picture:None};
	Some(View {site:s,title,heading,rows,content:Content::Arena(data)})
}

// Direct call to the original Square branch after read() revalidated the
// phase, controller and vendor label on the game thread.
pub(super) fn vendor(c:&mut Cpu,s:Site) {
	let [mode,get,push,close] = [0x248,0x2cc,0x2d4,0x2dc].map(|off|nh::jal_of(&nh::reader(c),s.draw+off));
	let (r,pc,npc) = (c.r,c.pc,c.npc);
	nh::call(c,mode,&[4]);
	let page = nh::call(c,get,&[]);
	nh::call(c,push,&[page]);
	nh::call(c,close,&[s.page]);
	(c.r,c.pc,c.npc) = (r,pc,npc);
}

fn row(i:usize) -> Rect { Rect::new(136.0,198.0+i as f32*64.0,424.0,54.0) }

pub(super) fn hit(data:&Data, x:f32, y:f32) -> Option<usize> {
	data.list?;
	(0..data.slots.len()).find(|&i| row(i).contains(x,y))
}

pub(super) fn click(data:&Data, x:f32, y:f32) -> Option<Action> {
	if PRIMARY.contains(x,y) { return Some(Action::Select); }
	if SECONDARY.contains(x,y) { return (!data.vendor.is_empty()).then_some(Action::Vendor); }
	let index = hit(data,x,y)?;
	let list = data.list?;
	Some(if list.first+index==list.selected { Action::Select } else { Action::Hover(index) })
}

pub(super) fn body(out:&mut Vec<Prim>,f:&View,data:&Data,lead:&dyn Fn(Symbol,&str)->String,lang:usize) {
	if let Some(list) = data.list {
		k::text(out,1144.0,101.0,FontRole::Condensed,23.0,col::TEXT,Align::Right,182.0,0.0,
			&format!("{} / {}",list.selected+1,list.total));
	}
	for (idx,name) in data.slots.iter().enumerate() {
		let rect = row(idx);
		let selected = data.list.map_or(*name==f.heading,|list| list.first+idx==list.selected);
		k::row_box(out,rect,k::CUT_ROW,selected,false);
		if selected { k::marker(out,rect.x+16.0,rect.cy()); }
		let (colour,_) = k::row_colours(selected,false);
		let colour = if !selected && data.list.is_some_and(|list| list.first+idx>=list.fresh) { col::LABEL } else { colour };
		k::text(out,rect.x+38.0,rect.cy(),FontRole::SemiBold,19.0,colour,Align::Left,rect.w-58.0,0.0,name);
	}
	k::text(out,600.0,218.0,FontRole::Condensed,25.0,col::GOLD_LIGHT,Align::Left,544.0,0.01,&f.heading);
	k::fade_line(out,600.0,1144.0,248.0);
	let (cols,width) = if data.picture.is_some() {
		// The square arena textures are authored for a widescreen widget.
		let rect = Rect::new(896.0,270.0,248.0,140.0);
		out.push(Prim::Image {rect,id:ART,radius:0.0,tint:col::WHITE});
		(28,278.0)
	} else { (54,544.0) };
	let lines = crate::modern2_grid_page::wrap(&data.brief,cols);
	let step = 23.0f32.min(154.0/lines.len().max(1) as f32);
	for (i,line) in lines.iter().enumerate() {
		k::text(out,600.0,274.0+i as f32*step,FontRole::Regular,step*0.76,col::BODY,Align::Left,width,0.0,line);
	}
	for (i,(k1,v)) in f.rows.iter().enumerate() {
		let y = 449.0+i as f32*36.0;
		k::text(out,600.0,y,FontRole::SemiBold,18.0,col::LABEL,Align::Left,286.0,0.0,k1);
		let prize = data.list.is_some() && i==1;
		if prize { k::bolt_icon(out,1130.0,y,23.0); }
		let (right,colour) = if prize { (1106.0,col::GOLD) } else { (1144.0,col::CYAN) };
		k::text(out,right,y,FontRole::Condensed,23.0,colour,Align::Right,210.0,0.0,v);
	}
	if !data.vendor.is_empty() { k::button(out,SECONDARY,false,&lead(Symbol::Square,"F"),&data.vendor); }
	let back = ["Back","Retour","Zurück","Volver","Indietro"][lang];
	k::text(out,640.0,616.0,FontRole::SemiBold,16.0,col::LABEL,Align::Center,360.0,0.0,
		&format!("{}   {back}",lead(Symbol::Triangle,"Esc")));
	k::button(out,PRIMARY,true,&lead(Symbol::Cross,"Enter"),["Select","Choisir","Wählen","Elegir","Scegli"][lang]);
}
