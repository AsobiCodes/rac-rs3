//! The Galactic Map and Battle Missions both use picker zero. A second
//! table holds travel records with the planet, mission, map point and photo.
use super::{Facts, Photo, Site, addr, facts::{Row,text}, nh, rd};
use crate::modern2_pause::Look;
use rac_engine::ui::{input::Device,kit::skin2::{self as k,col},prim::{Align,FontRole,Prim,Rect,Symbol}};
use crate::kbm_prompts::lead;

#[derive(Clone,Debug)]
pub struct Chart {
	points: Vec<(f32,f32)>,
	levels: Vec<u32>,
	current: Option<usize>,
	pub(super) available: Vec<bool>,
    pub(super) cancel: String,
    pub(super) collectible: String,
}

pub(super) fn decode(ram:&[u8],page:u32,d:u32,input:u32) -> Option<Site> {
	let r = |a|rd(ram,a).unwrap_or_default();
	if !(0x400000..0x1800000).contains(&d) || input!=d+0x858 || r(input)!=0x27bdfff0
		|| r(d+0x11c)!=0x24040111 || r(d+0x1a0)!=0x240415c6 || r(d+0x744)>>16!=0x3c02
		|| r(d+0x74c)>>16!=0x2442 || r(d+0x151c)!=0x30620040 || r(d+0x157c)!=0x30620080
		|| r(d+0x15a4)!=0x24040001 || r(d+0x15ac)!=0x2405ffff || r(d+0x15b4)!=0x0200202d
		|| r(d+0x1600)!=0x30420910 || r(d+0x1760)!=0x34840027
		|| ![0x118,0x86c,0x149c,0x1594,0x159c,0x15a8,0x15b0].iter().all(|off| {
			let a = d+*off;
			r(a)>>26==3 && (0x100000..0x1fff000).contains(&nh::jal_of(&r,a))
		}) { return None; }
	let getter = nh::jal_of(&r,d+0x86c);
	if r(getter+0x10)>>16!=0x3c13 || r(getter+0x2c)>>16!=0x2671
		|| r(getter+0x98)!=0x8c82000c || r(d+0x14f8)!=r(d+0x86c) { return None; }
	let list = nh::hi_lo(&r,getter+0x10,getter+0x2c);
	let set = nh::jal_of(&r,d+0x149c);
	let ui = nh::hi_lo(&r,set+4,set+0x18);
	let planets = nh::hi_lo(&r,d+0x744,d+0x74c);
	if nh::hi_lo(&r,d+0x14ac,d+0x14b8)!=planets.checked_add(0x55)?
		|| ![list,ui,planets].iter().all(|v|(0x100000..0x400000).contains(v)) { return None; }
	Some(Site {page,input,list,ui,planets:Some(planets)})
}

// The two calls at picker +1380/+1398 count nonzero save bytes and
// look up the PAL totals. The amount widget follows a delayed cursor.
fn titanium(ram: &[u8], d: u32, level: u32) -> Option<String> {
    let r = |a| rd(ram, a).unwrap_or_default();
    if r(d+0x1380)>>26 != 3 || r(d+0x1398)>>26 != 3 { return None; }
    let found = nh::jal_of(&r, d+0x1380);
    let total = nh::jal_of(&r, d+0x1398);
    if r(found)>>16 != 0x3c02 || r(found+4) != 0x000420c0 || r(found+8)>>16 != 0x2442
        || r(found+20) != 0x24060007 || r(found+24) != 0x90830000
        || r(total) != 0x2c820024 || r(total+8)>>16 != 0x3c02
        || r(total+24)>>16 != 0x2442 || r(total+36) != 0x8c620000 {
        return None;
    }
    let flags = nh::hi_lo(&r, found, found+8) as usize;
    let counts = nh::hi_lo(&r, total+8, total+24);
    // PAL jump table at +13c4 groups the adjoining regions.
    let extra: &[u32] = match level {
        3 => &[6], 8 => &[27,28], 9 => &[29], 13 => &[23],
        16 => &[26], 20 => &[22], _ => &[],
    };
    let (mut n,mut cap) = (0usize,0u32);
    for id in std::iter::once(level).chain(extra.iter().copied()) {
        if !(1..36).contains(&id) { return None; }
        let start = flags + 8*id as usize;
        n += ram.get(start..start+8)?.iter().filter(|&&b| b != 0).count();
        let limit = rd(ram,counts.checked_add(4*id)?)?;
        if limit > 40 { return None; }
        cap += limit;
    }
    (n <= cap as usize).then(|| format!("{n}/{cap}"))
}

pub(super) fn read(ram:&[u8],s:Site,table:u32,rows:Vec<Row>,selected:usize,cache:&mut Photo) -> Option<Facts> {
	let r = |a|rd(ram,a).unwrap_or_default();
	let d = s.input-0x858;
	let get = nh::jal_of(&r,d+0x118);
	let lookup = nh::jal_of(&r,get+8);
	let slot = nh::hi_lo(&r,get+0x20,get+0x24);
	let bank = addr(ram,slot)?;
	let n = rd(ram,nh::hi_lo(&r,lookup,lookup+12).checked_add(0x2c)?)?;
	if !(1..=8192).contains(&n) || bank+16*n > ram.len() as u32 { return None; }
	let title = crate::modern2_vendor::label(ram,bank,n,0x111);
	let vendor = crate::modern2_vendor::button(ram,bank,n,0x15c6);
	if title.is_empty() || vendor.is_empty() { return None; }
	let nodes = crate::menu_sites::widgets::<41>(ram,s.ui,0x130000)?;
	if !crate::retail_ui::active() && (nodes[5]==0 || nodes[40]==0) { return None; }
	let mut chart = Chart { points:Vec::new(),levels:Vec::new(),current:None,available:Vec::new(), cancel:crate::modern2_vendor::button(ram,bank,n,0xcd5),
        collectible:crate::modern2_vendor::label(ram,bank,n,crate::modern2_items::LABEL_IDS[0]) };
	let mut picture = None;
	let mut brief = String::new();
	let current = rd(ram,crate::addrs::CUR_LEVEL)?;
	for i in 0..rows.len() {
		let row = table+i as u32*0xb0;
		let level = rd(ram,row)?;
        let enabled = *ram.get(row as usize+4)? != 0;
        if !enabled && crate::retail_ui::active() && (level == 0 || addr(ram,row+0xa8).is_none()) {
            chart.available.push(false);
            chart.levels.push(0);
            chart.points.push((0.5, 0.5)); // neutral camera only, no marker
            if i == selected { brief = text(ram,row+0x55,80).unwrap_or_default(); }
            continue;
        }
		let planet = addr(ram,row+0xa8)?;
		let coord = |off| {
			let v = f32::from_bits(rd(ram,planet+off)?);
			(0.0..=1.0).contains(&v).then_some(v)
		};
        if level>64 || (level==0 && enabled) || (!enabled && !crate::retail_ui::active()) { return None; }
        chart.available.push(enabled && rd(ram, row+0xac)? != 0);
		chart.levels.push(level);
		chart.points.push((coord(8)?,coord(12)?));
		if level==current || (crate::retail_ui::active() && current==6 && level==3) { chart.current = Some(i); }
		if i==selected {
			brief = text(ram,row+0x55,80)?;
			let slot = rd(ram,planet+4)?;
			if slot>0 && nodes[39]!=0 && rd(ram,nodes[39]+0x48)?==slot.checked_add(1)? {
				picture = cache.read(ram,nodes[39]);
			}
            if crate::retail_ui::active() && slot > 0 && picture.is_none() {
                picture = crate::modern2_ms::chart::photo(ram, d, nodes[39], slot);
            }
		}
	}
	let amount = if crate::retail_ui::active() {
        let level = *chart.levels.get(selected)?;
        let value = titanium(ram, d, level).unwrap_or_default();
        if rac_engine::draw_gate::diagnostic() {
            eprintln!("chart46 selected={selected} level={level} amount={value}");
        }
        value
    } else if nodes[10]!=0 { text(ram,rd(ram,nodes[10]+60)?,32).unwrap_or_default() } else { String::new() };
	Some(Facts {title,vendor,rows,selected,brief,amount,picture,galaxy:Some(chart),..Default::default()})
}

impl Chart {
	/// [P84 GATE] The map row `i` flies to; None where the player is, or a closed one.
	pub(super) fn target(&self, i: usize) -> Option<u32> { self.available.get(i).filter(|a| **a)?; self.levels.get(i).copied().filter(|&l| l != 0 && Some(i) != self.current) }
	fn xy(&self, i:usize) -> (f32,f32) {
		let (x,y) = self.points[i];
		(629.0+323.0*x,230.0+269.0*y)
	}
	pub fn hit(&self,x:f32,y:f32,selected:usize)->Option<usize> {
		let dist = |i| { let (px,py)=self.xy(i); (px-x).hypot(py-y) };
		if dist(selected)<=10.0 { return None; }
		(0..self.points.len()).filter(|&i|dist(i)<=13.0).min_by(|&a,&b|dist(a).total_cmp(&dist(b)))
	}
}

pub fn details(out:&mut Vec<Prim>,f:&Facts,chart:&Chart,look:Look,image:Option<u32>) {
	let lang = look.lang.min(4);
	let here = chart.current==Some(f.selected);
	let action = if here { ["Here","Ici","Hier","Aquí","Qui"] } else { ["Travel","Voyager","Reisen","Viajar","Viaggia"] };
	k::text(out,623.0,166.0,FontRole::Condensed,31.0,col::GOLD_LIGHT,Align::Left,559.0,0.02,&f.rows[f.selected].name);
	k::fade_line(out,623.0,1182.0,198.0);
	k::art_box(out,Rect::new(623.0,227.0,333.0,274.0));
	for i in (0..chart.points.len()).filter(|i|*i!=f.selected).chain([f.selected]) {
		let (x,y)=chart.xy(i);
		let (radius,fill) = if i==f.selected {(8.0,col::GOLD_LIGHT)}
			else if chart.current==Some(i) {(6.0,col::WHITE)} else {(4.0,col::CYAN)};
		out.push(Prim::RRect {rect:Rect::new(x-radius,y-radius,2.0*radius,2.0*radius),radius,fill,border:None});
	}
	if let Some(id) = image {
		out.push(Prim::Image {rect:Rect::new(975.0,232.0,207.0,207.0),id,radius:0.0,tint:col::WHITE});
	}
	k::text(out,1078.0,472.0,FontRole::Condensed,24.0,col::GOLD,Align::Center,205.0,0.0,&f.amount);
	k::text(out,623.0,534.0,FontRole::SemiBold,18.0,col::BODY,Align::Left,559.0,0.0,&f.brief);
	k::button(out,Rect::new(623.0,569.0,266.0,49.0),false,&lead(look,Symbol::Square,"F"),&f.vendor);
	k::button(out,Rect::new(904.0,569.0,278.0,49.0),!here,&lead(look,Symbol::Cross,"Enter"),action[lang]);
}

pub(super) fn orbit<'a>(f:&'a Facts,map:&Chart,look:Look,photo:Option<u32>)->super::space::Chart<'a>{
    use super::{space,atlas};
    let lang=look.lang.min(4);
    let rows=f.rows.iter().enumerate().map(|(i,r)|space::Destination{
        name:&r.name,done:r.done,place:super::regions::place(map.levels[i],map.points[i]),surface:atlas::surface(map.levels[i]),
    }).collect();
    space::Chart{rows,selected:f.selected,here:map.current,title:&f.title,note:&f.brief,amount:&f.amount,
        photo,secondary:&f.vendor,keyboard:look.device==Device::Keyboard,
        leads:[lead(look,Symbol::Square,"F"),lead(look,Symbol::Cross,"Enter")],
        travel:["Travel","Voyager","Reisen","Viajar","Viaggia"][lang],
        local:["Here","Ici","Hier","Aquí","Qui"][lang]}
}
