//! The walls of the map the game is in: the loader gives the collision, the renderer the bodies, the game the things that must stay in
//! reach; one job in the background plans the walls, once: later visits read them from the cache folder (`kept`). Until they are there the
//! new scenery is as open as it was.
use super::plan::{self,Plan,Ways};
use super::{Face,Soup,V3,kept};
use rac_formats::physics::World;
use std::collections::{HashMap,HashSet};
use std::sync::{Arc,Mutex,MutexGuard};

#[derive(Default)]
struct Map {
    level:usize,
    /// The collision of every terrain chunk of the level.
    ground:Vec<Option<Arc<World>>>,
    plans:HashMap<usize,Arc<Plan>>,
    chunk:usize,
    /// Counts the levels: a job of an older one throws its result away.
    turn:u64,
    /// What the game has elsewhere now, what stays open because something the player goes to is in it, and both together.
    moved:Arc<HashSet<u32>>,open:HashSet<u32>,away:Arc<HashSet<u32>>,
    /// Chunks whose walls were compared with the things of the level.
    seen:HashSet<usize>,
    /// Chunks that are being planned.
    busy:HashSet<usize>,
}
static MAP:Mutex<Option<Map>>=Mutex::new(None);
fn map()->MutexGuard<'static,Option<Map>> {MAP.lock().unwrap_or_else(|e|e.into_inner())}

/// RAC_TUNE solid=0: off.
pub fn on()->bool {crate::devtune::f32("solid",1.)>0.5}

/// The loader: the collision of a level, by chunk.
pub fn ground(level:usize,ground:Vec<Option<Arc<World>>>) {
    if !on() {return;}
    let mut m=map();
    if let Some(m)=m.as_mut().filter(|m|m.level==level) {m.ground=ground;return;}
    let turn=m.as_ref().map_or(0,|m|m.turn)+1;
    *m=Some(Map{level,ground,turn,..Map::default()});
}
fn faces(w:&World)->Vec<Face> {w.tris.iter().map(|t|(t.v,t.kind)).collect()}
/// The renderer has the packet of a level: its bodies for the chunks it is good for.
pub(crate) fn scenery(level:usize,same:impl Fn(usize)->bool,mut sum:kept::Sum,bodies:impl FnOnce(&Ways)->Soup) {
    if !on() {return;}
    let (turn,all):(u64,Vec<(usize,Arc<World>)>)=match map().as_ref() {
        Some(m) if m.level==level=>(m.turn,m.ground.iter().enumerate().filter(|(k,g)|g.is_some() && !m.plans.contains_key(k) && !m.busy.contains(k) && same(*k)).filter_map(|(k,g)|Some((k,g.clone()?))).collect()),
        _=>return,
    };
    let t=std::time::Instant::now();
    for v in [super::plan::WIDE,super::plan::DEEP] {sum.word(v.to_bits() as u64);}
    for k in ["solid_wide","solid_deep"] {sum.word(crate::devtune::f32(k,0.).to_bits() as u64);}
    let mut ground=Vec::new();
    for (k,w) in all {
        let f=faces(&w);
        let mut sum=sum;
        for (t,kind) in &f {sum.word(*kind as u64);sum.bytes(bytemuck::cast_slice(t));}
        let sum=sum.end();
        match kept::read(level,k,sum) {
            Some(p)=>{
                eprintln!("solid: map {level} chunk {k}: walls read, {} columns, {:.0} ms",p.posts.all.len(),t.elapsed().as_secs_f32()*1e3);
                if let Some(m)=map().as_mut().filter(|m|m.turn==turn) {m.plans.insert(k,Arc::new(p));}
            }
            None=>ground.push((k,sum,f)),
        }
    }
    if ground.is_empty() {return;}
    if let Some(m)=map().as_mut().filter(|m|m.turn==turn) {m.busy.extend(ground.iter().map(|g|g.0));}
    let all:Vec<Face>=ground.iter().flat_map(|g|g.2.iter().copied()).collect();
    let s=bodies(&Ways::new(all.iter()));
    eprintln!("solid: map {level}: {} bodies, {} triangles near floors, {:.0} ms",s.bodies.len(),s.tris,t.elapsed().as_secs_f32()*1e3);
    let job=move||for (k,sum,f) in ground {
        let t=std::time::Instant::now();
        let p=plan::build(&f,&s,&[]);
        eprintln!("solid: map {level} chunk {k}: {} places are walls now, {} bodies left open, {} columns, {:.1} s",p.report.places.len(),p.report.opened.len(),p.posts.all.len(),t.elapsed().as_secs_f32());
        kept::write(level,k,sum,&p);
        // The player may be in another level by now.
        let mut g=map();
        let Some(m)=g.as_mut().filter(|m|m.turn==turn) else{return};
        m.plans.insert(k,Arc::new(p));
    };
    let _=std::thread::Builder::new().name("solid".into()).spawn(job);
}
/// The chunk the game stands in now.
pub fn here(level:usize,chunk:usize) {
    if let Some(m)=map().as_mut().filter(|m|m.level==level) {m.chunk=chunk;}
}
/// The bodies the game has moved or hidden: they are no walls at the place of the level file.
pub(crate) fn away(ids:Arc<HashSet<u32>>)->Arc<HashSet<u32>> {
    let mut guard=map();
    let Some(m)=guard.as_mut() else{return ids};
    // An immutable set republished by the same packet needs no second scan.
    if Arc::ptr_eq(&m.moved,&ids) {return ids;}
    // Reuse the published allocation even after a route change with the same IDs.
    if *m.moved==*ids {return m.moved.clone();}
    m.away=Arc::new(ids.union(&m.open).copied().collect());
    m.moved=ids.clone();
    ids
}
/// Once for new walls: a body with something in it that the player goes to stays open. False: `things` is not known yet.
pub fn reach(level:usize,things:impl FnOnce()->Vec<V3>)->bool {
    let (chunk,plan)=match map().as_ref() {
        Some(m) if m.level==level=>match m.plans.get(&m.chunk) {Some(p) if !m.seen.contains(&m.chunk)=>(m.chunk,p.clone()),Some(_)=>return true,None=>return false},
        _=>return false,
    };
    let things=things();
    if things.is_empty() {return false;}
    let open:HashSet<u32>=things.iter().flat_map(|p|plan.holds(*p)).collect();
    eprintln!("solid: map {level} chunk {chunk}: {} things looked at, {} bodies stay open for them",things.len(),open.len());
    if let Some(m)=map().as_mut().filter(|m|m.level==level) {
        m.seen.insert(chunk);
        m.open.extend(open);
        m.away=Arc::new(m.moved.union(&m.open).copied().collect());
    }
    true
}
/// The walls where the game is, and the bodies of them that do not count now.
pub fn walls(level:usize)->Option<(Arc<Plan>,Arc<HashSet<u32>>)> {
    let g=map();
    let m=g.as_ref().filter(|m|m.level==level)?;
    Some((m.plans.get(&m.chunk)?.clone(),m.away.clone()))
}
