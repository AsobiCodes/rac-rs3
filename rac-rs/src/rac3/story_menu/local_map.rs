//! Local map. The overlay paints the explored terrain, player and objective
//! markers inside a scissor. Read that scissor, including its live video
//! scale, instead of assuming a fixed PAL height or reconstructing the map.
pub(super) mod labels;
use super::{Content, Site, View, facts, imm, nh, rd};
use crate::{icons::Img, menu_sites::{Photo, widgets}, modern2_pause::Look};
use rac_engine::{input::{glyph_text, kbm}, ui::{font::FontMeasure, kit::area_map::{self as map, Btn}, prim::Symbol}, viewer::Gpu};
use std::sync::Arc;

const ART:u32 = 0xb841;

#[derive(Debug,Clone,PartialEq,Eq)]
pub(super) struct Data {
	pub(super) location:String,
    selected:u32,
	previous:String,
	next:String,
	track_zoom:String,
	pub(super) missions:String,
	cancel:String,
	pub(super) image:Option<Arc<Img>>,
	// Physical bounds [left,top,right,bottom] and framebuffer size.
	window:[u32;6],
}

// Both rows of controls are drawn *inside* the scissor. The first is
// centered at the stick captions, the second at the two shoulder captions.
// End the crop half a row before the first baseline, in either video mode.
fn trim_hints(ram:&[u8], nodes:&[u32;10], window:&mut [u32;6]) -> Option<()> {
	let baseline = |i:usize| {
		let n = nodes[i];
		if n==0 || rd(ram,n+12)?&1==0 { return None; }
		let y = f32::from_bits(rd(ram,n+0x14)?);
		(0.0..1.0).contains(&y).then_some(y)
	};
	let mut bottom = window[3];
	for (a,b) in [(2,9),(3,8)] {
		let y = baseline(a)?;
		let step = baseline(b)?-y;
		if !(0.01..=0.1).contains(&step) { return None; }
		let limit = ((y-0.5*step)*window[5] as f32).floor() as u32;
		bottom = bottom.min(limit.checked_sub(2)?);
	}
	if bottom.checked_sub(window[1])?<48 { return None; }
	window[3] = bottom;
	Some(())
}

impl Data {
	pub(super) fn same_photo(&self, other:&Data) -> bool {
		self.image.as_ref().zip(other.image.as_ref()).is_some_and(|(a,b)| Arc::ptr_eq(a,b))
	}

	pub(super) fn source(&self) -> [f32;4] {
		let [x,y,r,b,w,h] = self.window.map(|n| n as f32);
		[x/w,y/h,(r-x)/w,(b-y)/h]
	}

	pub(super) fn aspect(&self) -> f32 {
		// Coordinates in the scissor and the markers are framebuffer pixels.
		// The presentation quad has already been stretched to the window.
		self.window[4] as f32 / self.window[5] as f32
	}
}

fn scissor(ram:&[u8], gp:u32, draw:u32) -> Option<[u32;6]> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let at = |i:u32| gp.wrapping_add(imm(r(draw+i)));
	if r(draw+0x208)>>16 != 0xc781 || r(draw+0x20c)>>16 != 0xc780 || r(draw+0x25c)>>16 != 0xc780
		|| r(draw+0x288)>>16 != 0x8f84 || r(draw+0x290)>>16 != 0x8f85 || r(draw+0x28c)>>26 != 3 { return None; }
	let cut = nh::jal_of(&r,draw+0x28c);
	if r(cut)>>16 != 0x3c02 || r(cut+12)>>16 != 0x2442
		|| r(cut+0x14)>>16 != 0x8449 || r(cut+0x1c)>>16 != 0x8448 { return None; }
	let mode = nh::hi_lo(&r,cut,cut+12);
	let dims = rd(ram,mode.wrapping_add(imm(r(cut+0x1c))))?;
	let (w,h) = (dims&65535,dims>>16);
	let scale = f32::from_bits(rd(ram,at(0x208))?);
	if !(128..=2048).contains(&w) || !(128..=2048).contains(&h) || !(0.5..=2.0).contains(&scale) { return None; }
	let (x,r) = (rd(ram,at(0x288))?,rd(ram,at(0x290))?);
	let y = (rd(ram,at(0x20c))? as f32*scale).round() as u32;
	let b = (rd(ram,at(0x25c))? as f32*scale).round() as u32;
	if r>=w || b>=h || r.checked_sub(x)?<96 || b.checked_sub(y)?<48 { return None; }
	// Inset the inclusive scissor by two pixels to exclude its outline.
	Some([x+2,y+2,r-1,b-1,w,h])
}

fn selection(ram:&[u8], s:Site) -> Option<(u32,u32,[u32;6])> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let d = s.draw;
	if r(d+4)!=0x24040116 || r(d+0x60)!=0x240d15c6 || r(d+0x64)!=0x240e0177
		|| r(d+0x1fc)!=0x2404011a || r(d+0x250)!=0x2404011b || r(d+0x4dc)>>26!=3
		|| r(d+0x4f0)!=0x30420d10 || r(d+0x52c)!=0x30420080 || r(d+0x5f0)>>26!=3 { return None; }
	let update = nh::jal_of(&r,d+0x4dc);
	let draw = nh::jal_of(&r,d+0x5f0);
	if r(update+0xc)>>16!=0x3c10 || r(update+0x38)>>16!=0x2610 || r(update+0x40)!=0x8e040410
		|| r(update+0xac)>>16!=0x3c05 || r(update+0xb4)>>16!=0x24a3
		|| r(update+0x190)!=0x30420008 || r(update+0x20c)!=0x30420004
		|| r(draw+4)>>16!=0x9382 || r(draw+0x50)>>16!=0x3c03 || r(draw+0x54)>>16!=0x2465
		|| r(draw+0x58)!=0x8ca20024 || r(draw+0x64)!=0x8ca30414 || r(draw+0x68)!=0x2862003d { return None; }
	let m = nh::hi_lo(&r,update+12,update+0x38);
	if !(0x100000..0x400000).contains(&m) || nh::hi_lo(&r,draw+0x50,draw+0x54)!=m
		|| *ram.get(s.gp.wrapping_add(imm(r(draw+4))) as usize)?!=0 || rd(ram,m+0x24)?!=1 { return None; }
	let selected = rd(ram,m+0x410)?;
	// The stream can be a map behind the cursor. Never relabel the old picture.
	if selected>=60 || rd(ram,m+0x414)?!=selected { return None; }
	let names = nh::hi_lo(&r,update+0xac,update+0xb4);
	if !(0x100000..0x400000).contains(&names) { return None; }
	Some((names+8*selected.max(1),selected,scissor(ram,s.gp,draw)?))
}

pub(super) fn read(ram:&[u8], s:Site, photo:&mut Photo) -> Option<View> {
	facts::active(ram,s)?;
	let (row,selected,mut window) = selection(ram,s)?;
	let label = |id| facts::label(ram,s,id);
	let location = label(rd(ram,row)?)?;
	let heading = label(rd(ram,row+4)?)?;
	let nodes = widgets::<10>(ram,s.ui,0x180000)?;
	trim_hints(ram,&nodes,&mut window)?;
	let name = facts::visible(ram,nodes[7])?;
	if !name.contains(&location) || !name.contains(&heading) { return None; }
	let button = |id| facts::button_label(ram,s,id);
	let image = photo.read(ram,nodes[6]);
	// The caption begins with the two stick names and their glyphs. The kit
	// already draws both bindings. Keep the localized action after them.
	let p = facts::label_ptr(ram,s,0x11c)?;
	let bytes = ram.get(p as usize..p as usize+128)?;
	let end = bytes.iter().position(|&b| b==0)?;
	let track_zoom = bytes[..end].iter().rposition(|&b| b==0x19)
		.and_then(|i| facts::text(ram,p+i as u32+1,None)).or_else(|| label(0x11c))?;
	let data = Data { location,selected,window,image,track_zoom,previous:button(0x11a)?,next:button(0x11b)?,
		missions:button(0x15c6)?,cancel:button(0x177)? };
	Some(View {site:s,title:label(0x116)?,heading,rows:vec![],content:Content::Map(data)})
}

fn keys() -> map::Keys {
	let axis = |id| kbm::table().index(id).map(glyph_text::action_name).unwrap_or_default();
	map::Keys {
		square:"Enter".into(),triangle:"Esc".into(),l1:"Q".into(),r1:"E".into(),
		lstick:glyph_text::stick_name(true),rstick:format!("{}/{}",axis("camera_up"),axis("camera_down")),
		..Default::default()
	}
}

pub(super) fn show(g:&mut Gpu, view:&View, data:&Data, look:Look, same:bool, pic:u64) -> bool {
    let locked=crate::retail_ui::locked(pic);
	if !locked && map::overlay_aspect(g).is_none() { return false; }
	let picture = if let Some(img) = &data.image {
		if !same { crate::icons::put(ART,(**img).clone()); }
		map::Illustration::Photo { id:ART,width:img.0,height:img.1 }
	} else { map::Illustration::Loading };
	let keys = keys();
	let controls = map::Controls { device:look.device,glyphs:look.glyphs,keys:&keys };
	let footer = [(Btn::L1,data.previous.as_str()),(Btn::R1,data.next.as_str()),
		(Btn::Sticks,data.track_zoom.as_str()),(Btn::Face(Symbol::Triangle),data.cancel.as_str())];
	let built = map::build(map::Map {
		title:&view.title,heading:&view.heading,planet:&data.location,location:"",
		source:Some(data.source()),picture,unavailable:"",aspect:Some(data.aspect()),
		action:Some((Btn::Face(Symbol::Square),&data.missions)),
	},&controls,&FontMeasure,&footer);
	let mut prims=built.prims;
	if crate::orbit::enabled(){
		let mut p=rac_engine::ui::orbit::Page::new(84);
		p.window=true; p.tilt=false;
		rac_engine::ui::orbit::paint::adapt(&mut prims);
		g.ui_gpu.orbit.show(p);
	}
	if locked {
        if let Some(hole)=built.holes.last() {
            crate::retail_ui::local_area::draw(pic,data.selected,&mut prims,hole);
        }
    } else {
        map::place(g,&built.holes,false);
    }
    g.ui_gpu.set_scene(prims);
	true
}
