//! Native story menus. The game keeps its page lifecycle and input handlers.
//! Only known states with complete, current backing data can own a picture.
mod facts;
mod arena;
pub(crate) mod card;
mod challenges;
mod trophy;
mod local_map;
mod page;
#[cfg(test)]
mod tests;
pub use page::{event, page, shown};
use crate::{nm2_pause::imm, nm3_hand as nh, pause_root::rd};
use ee_oracle::cpu::Cpu;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Kind { Selector, Results, Ending, Sketchbook, Arena, Trophy, Map }

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Site {
	kind: Kind, root: u32, page: u32, draw: u32, input: u32,
	gp: u32, ui: u32, bank: u32, count: u32,
}

fn decode(ram:&[u8], root:u32, kind:Kind) -> Option<Site> {
	if !(0x400000..0x1800000).contains(&root) { return None; }
	let r = |a| rd(ram,a).unwrap_or_default();
	let base = crate::menu_sites::origin(ram,root,0x15b68);
	let comic = base + 0x15b68;
	let h = root + 0x4408;
	if r(h+0x5a4)>>16 != 0x3c02 || r(h+0x5a8)>>16 != 0x2442 || r(h+0x4e0)>>16 != 0x2791
		|| r(h+0x738)>>26 != 3 || r(comic+0x60) != 0x240414ec || r(comic+0x68)>>26 != 3
		|| r(comic+0xd24)>>26 != 3 { return None; }
	let gp = nh::hi_lo(&r,h+0x5a4,h+0x5a8).checked_sub(12)?.wrapping_sub(imm(r(h+0x4e0)));
	let (draw,delta,call) = match kind {
		Kind::Selector => (comic,0xa10,comic+0x1328),
		Kind::Results => (root+0x4b60,0x568,root+0x4b60+0xa58),
		Kind::Ending => (root+0xb40,0x10,root+0xb40+0xb0),
		Kind::Sketchbook => (base+0x1e0c8,0x400,base+0x1e0c8-0x20),
		Kind::Arena => (base+0x16eb0,0x148,base+0x16eb0+0x4d0),
		Kind::Trophy => (base+0x1b348,0x420,base+0x1b348+0xcc8),
		Kind::Map => (root+0xf9a8,0x4c8,root+0xf9a8+0xd08),
	};
	let input = draw+delta;
	if r(call) != r(h+0x738) || r(call-4)>>16 != 0x2784
		|| nh::hi_lo(&r,call-40,call-20) != draw || nh::hi_lo(&r,call-32,call-12) != input {
		return None;
	}
	let page = gp.wrapping_add(imm(r(call-4)));
	let get = nh::jal_of(&r,comic+0x68);
	let lookup = nh::jal_of(&r,get+8);
	let ui = crate::menu_sites::from_selector(ram,comic)?;
	let bank = nh::hi_lo(&r,get+0x20,get+0x24);
	let count = nh::hi_lo(&r,lookup,lookup+12).checked_add(0x2c)?;
	if ![page,gp,ui,bank,count].iter().all(|v| (0x100000..0x400000).contains(v)) { return None; }
	Some(Site { kind,root,draw,input,page,gp,ui,bank,count })
}

#[derive(Clone,Debug,PartialEq,Eq)]
enum Content {
	Issue { selected:usize, message:String, locked:bool },
	Result,
	Sketch { selected:u32, total:u32, image:Arc<crate::icons::Img> },
	Arena(arena::Data),
	Trophy { rank:u32, total:u32, model:Arc<trophy::Model> },
	Map(local_map::Data),
	Question { prompt:String, first:String, second:String, done:u32 },
}

#[derive(Clone,Debug,PartialEq,Eq)]
struct View {
	site:Site, title:String, heading:String, rows:Vec<(String,String)>, content:Content,
}
type Frame = Arc<View>;

// A map participates in pause transitions like any other native child,
// but needs both source planes until the renderer has cropped its terrain.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Coverage { None, Replace, Crop }

fn coverage(view:Option<&View>) -> Coverage {
	match view.map(|v|v.site.kind) {
		None => Coverage::None,
		Some(Kind::Map) => Coverage::Crop,
		Some(_) => Coverage::Replace,
	}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action { Answer(bool), Vendor, Hover(usize), Select }

#[derive(Default)]
struct State {
	sites:Vec<Site>,
	photo:crate::menu_sites::Photo,
	trophy:trophy::Cache,
	frames:VecDeque<(u64,Option<Frame>)>,
	request:Option<(Frame,Action)>,
	pending:Option<(Frame,Action)>,
}
static ACTIVE:AtomicBool = AtomicBool::new(false);
static MAP:AtomicBool = AtomicBool::new(false);
static STATE:Mutex<Option<State>> = Mutex::new(None);
pub fn active() -> bool { ACTIVE.load(Ordering::Relaxed) }
pub fn map_active() -> bool { MAP.load(Ordering::Relaxed) }

fn collect_sites(ram:&[u8], roots:&[u32]) -> Vec<Site> {
	let mut sites = Vec::new();
	for &root in roots {
		for kind in [Kind::Selector,Kind::Results,Kind::Ending,Kind::Sketchbook,Kind::Arena,Kind::Trophy,Kind::Map] {
			if let Some(site) = decode(ram,root,kind) { sites.push(site); }
		}
	}
	sites
}

pub fn flushed(c:&mut Cpu, roots:&[u32]) {
	let sites = collect_sites(&c.mem.ram,roots);
	for site in &sites {
		if matches!(site.kind,Kind::Ending | Kind::Selector | Kind::Arena) { nh::install(c,site.input,"rc3_story_action",hand); }
		if site.kind==Kind::Map { local_map::labels::install(c,*site); }
	}
	STATE.lock().unwrap().get_or_insert_with(Default::default).sites = sites;
}

fn matches_request(view:&View, action:Action, live:Option<&Frame>) -> bool {
	let Some(fresh) = live else { return false };
	if action==Action::Select {
		let (Content::Arena(a),Content::Arena(b)) = (&view.content,&fresh.content) else { return false };
		// Streaming the preview does not change the selection. Compare the
		// controller, cursor, challenge ID and both ordered sets of rows.
		if a.list.is_some() {
			return view.site==fresh.site && a.list==b.list && a.slots==b.slots && view.rows==fresh.rows;
		}
	}
	view==fresh.as_ref()
}

fn request(view:&Frame, action:Action) {
	let mut guard = STATE.lock().unwrap();
	let Some(s) = guard.as_mut() else { return };
	if matches!(action,Action::Hover(_)) && s.request.as_ref().is_some_and(|(_,a)| !matches!(a,Action::Hover(_))) { return; }
	if matches_request(view,action,s.frames.back().and_then(|(_,v)|v.as_ref())) {
		s.request = Some((view.clone(),action));
	}
}

fn consume(s:&mut State, live:Option<&Frame>, shut:bool, buttons:&mut u16) {
	s.pending = None;
	let Some((view,action)) = s.request.take() else { return };
	if shut || !matches_request(&view,action,live) { return; }
	match action {
		// Evaluate this left press once, after sampling the live controller.
		// The original input callback retains its own lock and start checks.
		Action::Select => {
			if *buttons==0 { *buttons = crate::menu_keys::RETAIL.alt; }
			return;
		}
		Action::Hover(_) if *buttons!=0 => return,
		Action::Hover(_) => {}
		Action::Vendor | Action::Answer(_) => {
			crate::nm2_pause::hold_eat(*buttons);
			*buttons = 0;
		}
	}
	s.pending = Some((view,action));
}

static ARENA: Mutex<[Option<(u64, Frame)>; 64]> = Mutex::new([const { None }; 64]);

pub(crate) fn sample_arena(ram: &[u8], pic: u64, root: u32, record: u32) {
    let Some(site) = decode(ram, root, Kind::Arena).filter(|s| s.page == record) else { return };
    let mut guard = STATE.lock().unwrap();
    let state = guard.get_or_insert_with(Default::default);
    // The dispatcher already proved this initialized record and its input.
    // Read the full challenge table, exact selection, prize and live photo.
    if let Some(view) = arena::read(ram, site, &mut state.photo) {
        if rac_engine::draw_gate::diagnostic() && let Content::Arena(ref a) = view.content {
            eprintln!("arena46 pic={pic} list={} photo={}",a.list.is_some(),a.picture.is_some());
        }
        ARENA.lock().unwrap()[pic as usize % 64] = Some((pic, Arc::new(view)));
    }
}

pub(crate) fn begin_arena(pic: u64) {
    let mut ring = ARENA.lock().unwrap();
    if pic == 1 { ring.fill_with(|| None); }
    ring[pic as usize % 64] = None;
}

pub(crate) fn pending_preview(pic: u64) -> bool {
    picture(pic).is_some_and(|f| matches!(&f.content, Content::Arena(d) if d.list.is_some() && d.picture.is_none()))
}

pub(crate) fn arena_picture(pic: u64) -> bool {
    picture(pic).is_some_and(|f| matches!(&f.content, Content::Arena(_)))
}

fn picture(pic:u64) -> Option<Frame> {
    if crate::retail_ui::locked(pic) {
        let ring = ARENA.lock().unwrap();
        if let Some((at, f)) = &ring[pic as usize % 64] && *at == pic {
            return Some(f.clone());
        }
    }
	let guard = STATE.lock().unwrap();
	let s = guard.as_ref()?;
	[1,0].into_iter().find_map(|lag| s.frames.iter().rev()
		.find(|(k,_)| Some(*k)==pic.checked_sub(lag)).map(|(_,f)| f.clone())).flatten()
}

fn route(s:&mut State, ram:&[u8], top:u32, root:u32, hooked:impl Fn(u32)->bool) -> Option<Frame> {
	let photo = &mut s.photo;
	let trophy = &mut s.trophy;
	let view = s.sites.iter()
		.filter(|site| (top==0 || top==site.page) && (root==0 || root==site.root))
		.find_map(|&site| if site.kind==Kind::Sketchbook {
			facts::sketchbook(ram,site,photo)
		} else if site.kind==Kind::Map {
			local_map::read(ram,site,photo)
		} else if site.kind==Kind::Trophy {
			trophy::read(ram,site,trophy)
		} else { facts::read_cached(ram,site,photo) })
		.filter(|v| !matches!(v.content,Content::Question {..}|Content::Arena(_)) || hooked(v.site.input))
		.map(Arc::new);
	if trophy.is_some() && view.as_ref().is_none_or(|v| v.site.kind!=Kind::Trophy) { *trophy = None; }
	if photo.pic_is_set() && view.as_ref().is_none_or(|v| !matches!(v.site.kind,Kind::Sketchbook|Kind::Map|Kind::Arena)) { *photo = Default::default(); }
	view
}

pub(crate) fn field(ram:&[u8], field:u64, top:u32, root:u32, modern:bool, shut:bool, buttons:&mut u16) -> Coverage {
	let mut guard = STATE.lock().unwrap();
	let s = guard.get_or_insert_with(Default::default);
	if !modern || s.frames.back().is_some_and(|(k,_)| *k>=field || field-*k>64) {
		s.frames.clear();
		s.photo = Default::default();
		s.trophy = Default::default();
		s.request = None;
	}
	let view = modern.then(|| route(s,ram,top,root,nh::hooked)).flatten();
	let cover = coverage(view.as_deref());
	MAP.store(!shut && cover==Coverage::Crop,Ordering::Relaxed);
	let live = cover!=Coverage::None;
	let was = ACTIVE.swap(live,Ordering::Relaxed);
	consume(s,view.as_ref(),shut,buttons);
	if live || was {
		if s.frames.len()==64 { s.frames.pop_front(); }
		s.frames.push_back((field,view));
	}
	cover
}

// Mouse answers use the original dialog result words. Its own caller
// handles starting, skipping, saving or returning to the completed game.
fn hand(c:&mut Cpu) -> bool {
	let mut guard = STATE.lock().unwrap();
	let Some(state) = guard.as_mut() else { return false };
	let Some((v,action)) = state.pending.take() else { return false };
	let site = v.site;
	if c.pc != site.input || c.g(4) as u32 != site.page || decode(&c.mem.ram,site.root,site.kind) != Some(site)
		|| facts::read_cached(&c.mem.ram,site,&mut state.photo).as_ref() != Some(v.as_ref()) { return false; }
	drop(guard);
	match (&v.content,action) {
		(Content::Question { done,.. },Action::Answer(first)) => {
			c.mem.wr32(*done,1);
			c.mem.wr32(*done+4,if first { 1 } else { 2 });
		}
		(Content::Arena(data),Action::Vendor) if !data.vendor.is_empty() => arena::vendor(c,site),
		(Content::Arena(data),Action::Hover(i)) if i<data.slots.len() => {
			if let Some(list) = data.list { challenges::point(c,list,i); }
		}
		_ => {}
	}
	false
}
