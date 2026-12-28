//! Scenery the game moves or hides at run time (`Gpu::move_tie`, `Gpu::hide_tie`: landing ships, trucks, doors). The packet holds every
//! placement at its place in the level file. Each of the packet's instances that stands for such a tie follows the tie's affine in the
//! instance buffer, centre and extent included, and is put out while the game hides the tie. Holds for every map and every tie.
use super::sources::Packet;
use crate::viewer::{Scene,gpu::p5::LayerSet};
use std::{collections::{HashMap,HashSet},sync::Arc};
mod copies;
mod route;

/// World to a unit box: the file place of one instance with the local box of its mesh.
#[derive(Clone,Copy)]
pub(in crate::viewer) struct Cell {inv:[[f32;4];3],lo:[f32;3],hi:[f32;3],pub world:[[f32;3];2]}
impl Cell {
    fn new(row:&[f32;24],b:&[[f32;3];2])->Option<Self>{
        let m=|r:usize,c:usize|row[4*r+c] as f64;
        let cof=|r:usize,c:usize|{
            let (a,b,d,e)=((r+1)%3,(r+2)%3,(c+1)%3,(c+2)%3);
            m(a,d)*m(b,e)-m(a,e)*m(b,d)
        };
        let det=(0..3).map(|c|m(0,c)*cof(0,c)).sum::<f64>();
        if !det.is_finite() || det.abs()<1e-12 || (0..3).any(|j|!(b[0][j]<=b[1][j])) {return None;}
        let inv:[[f32;4];3]=std::array::from_fn(|r|{
            let a:[f64;3]=std::array::from_fn(|c|cof(c,r)/det);
            [a[0] as f32,a[1] as f32,a[2] as f32,-(0..3).map(|k|a[k]*m(k,3)).sum::<f64>() as f32]
        });
        // The margin is a hand's width in the world, whatever the scale of the instance is.
        let pad:[f32;3]=std::array::from_fn(|r|0.06*(0..3).map(|c|inv[r][c].powi(2)).sum::<f32>().sqrt());
        let world=[std::array::from_fn(|r|(0..3).map(|c|(row[4*r+c]*b[0][c]).min(row[4*r+c]*b[1][c])).sum::<f32>()+row[4*r+3]-0.06),
            std::array::from_fn(|r|(0..3).map(|c|(row[4*r+c]*b[0][c]).max(row[4*r+c]*b[1][c])).sum::<f32>()+row[4*r+3]+0.06)];
        Some(Self{inv,lo:std::array::from_fn(|j|b[0][j]-pad[j]),hi:std::array::from_fn(|j|b[1][j]+pad[j]),world})
    }
    pub(in crate::viewer) fn holds(&self,p:[f32;3])->bool {
        (0..3).all(|j|p[j]>=self.world[0][j] && p[j]<=self.world[1][j]) && (0..3).all(|r|{
            let i=&self.inv[r];
            let v=i[0]*p[0]+i[1]*p[1]+i[2]*p[2]+i[3];
            v>=self.lo[r] && v<=self.hi[r]
        })
    }
}
/// A tie the game has elsewhere, for the ray tracing room.
#[derive(Clone)]
pub(in crate::viewer) struct Guest {pub tie:usize,pub at:Option<[f64;12]>,pub cells:std::sync::Arc<Vec<Cell>>}

#[derive(Default)]
struct Taken {
    /// The instances that stand for it.
    ids:Vec<u32>,
    /// Layer copies the host would draw at the file place: (layer, slot, route before).
    routes:Vec<(usize,usize,&'static str)>,
    /// Far groups it belongs to: they stay on their near form while it is away.
    groups:Vec<usize>,
    cells:std::sync::Arc<Vec<Cell>>,
    /// What was written last: hidden, and the affine.
    now:Option<(bool,Option<[f64;12]>)>,
}
#[derive(Default)]
pub(in crate::viewer) struct Away {scene:Option<usize>,taken:HashMap<usize,Taken>,
    route:route::Route,
    /// Bodies whose floor lies above the one the feet stand on (plate.rs), metres: from their first move on they stay in `taken`, also at home.
    low:HashMap<usize,f64>,
    /// Bodies whose floor was measured. The game may hide one first and move it later.
    sized:HashSet<usize>,
    /// Metres and agreeing cells by the body one stands on: several pieces of scenery on one (hull, inside) go down together.
    sunk:HashMap<u32,(usize,f32)>,
    /// What a sea of our own stands in the place of (`drown`), and the scene it was taken from.
    sea:Option<Taken>,sea_scene:Option<usize>,
    /// What stands for which piece, made at the first one that is asked for (copies.rs).
    copies:Option<Arc<copies::Copies>>}
impl Away {
    /// Something of our own stands in its place (`drown`): the game may turn it, it stays unseen.
    fn drowned(&self,id:u32)->bool {self.sea.as_ref().is_some_and(|t|t.ids.contains(&id))}
    /// The game hides the tie this instance stands for.
    pub(super) fn hides(&self,id:u32)->bool {self.sea.as_ref().is_some_and(|t|t.ids.contains(&id)) || self.taken.values().any(|t|t.now.is_some_and(|n|n.0) && t.ids.contains(&id))}
}

const IDENTITY:[f64;12]=[1.,0.,0.,0.,1.,0.,0.,0.,1.,0.,0.,0.];
/// The first 19 words of an instance (three rows, centre with the batch, half extent) under `a`.
fn placed(row:&[f32;24],a:&[f64;12])->[f32;19] {
    let mut out:[f32;19]=std::array::from_fn(|i|row[i]);
    for r in 0..3 {
        let mix=|f:&dyn Fn(usize)->f64|(0..3).map(|k|a[3*k+r]*f(k)).sum::<f64>();
        for c in 0..4 {out[4*r+c]=(mix(&|k|row[4*k+c] as f64)+if c==3 {a[9+r]}else{0.}) as f32;}
        out[12+r]=(mix(&|k|row[12+k] as f64)+a[9+r]) as f32;
        out[16+r]=(0..3).map(|k|a[3*k+r].abs()*row[16+k] as f64).sum::<f64>() as f32;
    }
    out
}
impl Packet {
    /// The routes are made anew: far groups and slots are others.
    pub(in crate::viewer) fn forget_copies(&mut self) {self.away.copies=None;self.away.route=Default::default();}
    fn copies(&mut self,layers:&LayerSet)->Arc<copies::Copies> {
        if let Some(c)=&self.away.copies {return c.clone();}
        let c=Arc::new(copies::Copies::new(layers.tie_pieces(),self.layers.values().flatten().map(|(k,&id)|(k.2,id)),&self.replaced,layers.piece_slots(),
            self.switches.iter().map(|g|&g.ids[..]),|id|self.rows[id][12]));
        self.away.copies=Some(c.clone());
        c
    }
    /// Metres this tie is drawn lower than the game has it (`Away::low`).
    pub(in crate::viewer) fn lowered(&self,tie:usize)->f64 {self.away.low.get(&tie).copied().unwrap_or(0.)}
    /// Once a frame, after the routes were made.
    pub(in crate::viewer) fn follow_ties(&mut self,layers:&LayerSet,s:&Scene,r:&scene_winner::Renderer,q:&wgpu::Queue){
        if !super::enabled(){return;}
        let fresh=self.away.scene!=self.scene;
        let keep=crate::devtune::f32("route_keep",0.)>0.5;
        if fresh || !keep {self.away.route=Default::default();}
        if fresh {self.corners(layers,s);}
        let hid=|i:usize|s.tie_hid.get(i).copied().unwrap_or(false);
        let any=!s.tie_home.is_empty() || (fresh || self.away.sized.len()<s.tie_stand.len()) && !s.tie_stand.is_empty() || s.tie_hid.iter().any(|&h|h);
        if !any && self.away.taken.is_empty() {self.away.scene=self.scene;return;}
        let same=keep && self.away.route.same_members(s);
        if same && self.away.route.stationary(s) && let Some(ids)=self.away.route.walls.take() {
            // Another packet or a newly loaded collision map may have run since our last view.
            self.away.route.walls=Some(crate::solid::live::away(ids));
            return;
        }
        let mut old=std::mem::take(&mut self.away.taken);
        self.away.scene=self.scene;
        if fresh {self.away.low.clear();self.away.sized.clear();self.away.sunk.clear();}
        if !same {
            self.away.route.walls=None;
            self.reconcile(layers,s,r,q,fresh,&mut old);
        }
        for (i,t) in &mut old {
            let mut want=(hid(*i),s.tie_home.get(i).map(|h|h.want));
            if let Some(d)=self.away.low.get(i) {want.1.get_or_insert(IDENTITY)[11]-=d;}
            if t.now==Some(want) {continue;}
            let a=want.1.unwrap_or(IDENTITY);
            for &id in &t.ids {
                let row=&self.rows[id as usize];
                let mut live=placed(row,&a);
                self.restore_batch(row,&mut live);
                self.kept.note(id,Some(*i),live);
                q.write_buffer(&r.instances,id as u64*96,bytemuck::cast_slice(&live));
                if t.now.is_none_or(|n|n.0!=want.0) {r.set_fixture_visible(q,id,!want.0 && !self.away.drowned(id));}
            }
            let was_gone=keep && t.gone();
            t.now=Some(want);
            if keep && was_gone!=t.gone() {self.away.route.walls=None;}
        }
        let ids=self.away.route.walls.take().unwrap_or_else(||
            Arc::new(old.values().filter(|t|t.gone()).flat_map(|t|t.ids.iter().copied()).collect()));
        let ids=crate::solid::live::away(ids);
        if keep {
            self.away.route.remember(s,&old,&self.away.low,same);
            self.away.route.walls=Some(ids);
        }
        self.away.taken=old;
    }
    fn reconcile(&mut self,layers:&LayerSet,s:&Scene,r:&scene_winner::Renderer,q:&wgpu::Queue,
                 fresh:bool,old:&mut HashMap<usize,Taken>){
        let hid=|i:usize|s.tie_hid.get(i).copied().unwrap_or(false);
        // A body with a floor of the game's is looked at once, wherever it stands: a tram may wait at its place in the level file.
        let now:HashSet<usize>=s.tie_home.keys().chain(self.away.low.keys()).chain(s.tie_stand.keys().filter(|i|!self.away.sized.contains(i))).copied().chain((0..s.tie_hid.len()).filter(|&i|hid(i))).collect();
        let back:Vec<usize>=old.keys().copied().filter(|i|fresh || !now.contains(i)).collect();
        // Release all returning owners before deciding which ties still need
        // a shared ornament. A second owner going home is not a survivor.
        if !back.is_empty() && !fresh && crate::devtune::f32("tie_restore",0.)>=1.5 {
            let released:Vec<_>=back.iter().filter_map(|i|old.remove(i)).collect();
            for t in released {self.home(t,fresh,r,q,Some(old));}
        }else{
            for i in back {if let Some(t)=old.remove(&i) {self.home(t,fresh,r,q,None);}}
        }
        let new:Vec<usize>=now.iter().copied().filter(|i|!old.contains_key(i)).collect();
        if !new.is_empty() {
            let (copies,start,many)=(self.copies(layers),std::time::Instant::now(),new.len());
            let mut shown=0;
            for i in new {
                let t=self.take(layers,i,&copies.pieces(i),many<=8);
                shown+=t.ids.len();
                old.insert(i,t);
            }
            if many>8 {eprintln!("winner: {many} ties are not at their file place, shown {shown}, found in {:.1} ms",start.elapsed().as_secs_f64()*1e3);}
        }
        for (i,t) in old.iter() {
            let Some((key,floor))=s.tie_stand.get(i) else{continue};
            if !self.away.sized.insert(*i) {continue;}
            if let Some(d)=self.sunk(*i,floor,&t.ids) && self.away.sunk.get(key).is_none_or(|o|d.0>o.0) {self.away.sunk.insert(*key,d);}
        }
        if !self.away.sunk.is_empty() {
            for i in old.keys() {
                if let Some(d)=s.tie_stand.get(i).and_then(|f|self.away.sunk.get(&f.0)) {self.away.low.insert(*i,d.1 as f64);}
            }
        }
    }
    /// These pieces of the level and all copies of them are not drawn while `on`. Every picture, after the routes were made.
    pub(in crate::viewer) fn drown(&mut self,layers:&LayerSet,pieces:&HashSet<usize>,on:bool,r:&scene_winner::Renderer,q:&wgpu::Queue){
        if !super::enabled(){return;}
        let fresh=self.away.sea_scene!=self.scene;
        if on==self.away.sea.is_some() && !fresh {return;}
        if let Some(t)=self.away.sea.take() {self.home(t,fresh,r,q,None);}
        if on {
            let t=self.take(layers,usize::MAX,pieces,true);
            for &id in &t.ids {r.set_fixture_visible(q,id,false);}
            self.away.sea=Some(t);
        }
        self.away.sea_scene=self.scene;
    }
    // The CPU retains the original group for coverage. between::insert
    // relocated three-form groups on the GPU and changed word 22. Our
    // 19-word writes include word 15, which must keep the matching base.
    fn restore_batch(&self,row:&[f32;24],live:&mut [f32;19]){
        if row[22]==3. && let Some(&(base,_))=self.moved.get(&(row[15] as usize))
            && crate::devtune::f32("tie_restore",0.)>=0.5 {
            live[15]=base as f32;
        }
    }
    fn home(&mut self,t:Taken,fresh:bool,r:&scene_winner::Renderer,q:&wgpu::Queue,remaining:Option<&HashMap<usize,Taken>>){
        let restore=!fresh && crate::devtune::f32("tie_restore",0.)>=1.5;
        let owners=remaining.unwrap_or(&self.away.taken);
        for id in t.ids {
            let row=&self.rows[id as usize];
            let mut live:[f32;19]=std::array::from_fn(|j|row[j]);
            let mut visible=!self.hidden.contains(&id);
            let mut owner=None;
            if restore {
                // A surviving tie with an unchanged transform skips its next
                // write. Restore it now, including on removal of a sea mask.
                // Multiple surviving owners are ambiguous. Do not select one
                // by hash iteration order.
                let mut held=owners.iter().filter(|(_,other)|other.ids.contains(&id));
                if let Some((&tie,other))=held.next() && held.next().is_none()
                    && let Some((hidden,at))=other.now {
                    owner=Some(tie);
                    live=placed(row,&at.unwrap_or(IDENTITY));
                    visible=!hidden;
                }
            }
            self.restore_batch(row,&mut live);
            self.kept.note(id,owner,live);
            q.write_buffer(&r.instances,id as u64*96,bytemuck::cast_slice(&live));
            r.set_fixture_visible(q,id,visible && !self.away.drowned(id));
        }
        if fresh {return;} // routes and groups were made anew
        for (layer,slot,why) in t.routes {if let Some(e)=self.routes.get_mut(layer).and_then(|v|v.get_mut(slot)) {*e=why;}}
        for g in t.groups {if let Some(g)=self.switches.get_mut(g) {g.held=g.held.saturating_sub(1);}}
    }
    fn take(&mut self,layers:&LayerSet,tie:usize,own:&HashSet<usize>,say:bool)->Taken{
        let copies=self.copies(layers);
        let mut t=Taken::default();
        let mut raw:Vec<usize>=own.iter().filter_map(|p|self.pal.get(p).copied()).collect();
        let pal=raw.len();
        raw.extend(copies.copies(own));
        // One compacted copy may stand for several placements: moved only if all of them belong to this tie.
        let mine:HashSet<usize>=raw.iter().copied().collect();
        let mut shared=0;
        for (n,&id) in raw.iter().enumerate() {
            let shown=match self.replaced.get(&id) {
                Some(&dst) if copies.only_for(dst,&mine)=>dst,
                Some(_)=>{shared+=1;id},
                None=>id,
            } as u32;
            // A masked original stays with the resident mesh, which follows the game by itself.
            if n<pal && self.hidden.contains(&shown) {continue;}
            if !t.ids.contains(&shown) {t.ids.push(shown);}
        }
        let cells=|p:&Self,ids:&mut dyn Iterator<Item=usize>|ids.filter_map(|id|{
            let row=&p.rows[id];Cell::new(row,p.boxes.get(row[15] as usize)?)}).collect::<Vec<_>>();
        let mut room=cells(self,&mut raw.iter().copied().chain(t.ids.iter().map(|&i|i as usize)));
        // Ornaments without a source of their own that lie wholly in one of its boxes.
        let extra=copies.held(room.iter().map(|c|[c.world[0][0],c.world[1][0]]),|c,id|{
            let row=&self.rows[id];
            (0..8).all(|n|room[c].holds(std::array::from_fn(|j|row[12+j]+if n&(1<<j)==0 {-row[16+j]}else{row[16+j]})))
        });
        room.extend(cells(self,&mut extra.iter().copied()));
        t.ids.extend(extra.iter().map(|&id|self.replaced.get(&id).copied().unwrap_or(id) as u32).filter(|id|!self.hidden.contains(id)));
        let mut alone=0;
        for (layer,slot) in copies.slots(own) {
            let Some(e)=self.routes.get_mut(layer).and_then(|v|v.get_mut(slot)) else{continue};
            alone+=usize::from(say && !layers.has_copy(layer,slot,&self.layers));
            if !e.is_empty() {t.routes.push((layer,slot,std::mem::replace(e,"")));}
        }
        let mut far=0;
        for n in copies.groups(&t.ids) {
            let Some(g)=self.switches.get_mut(n) else{continue};
            g.held+=1;t.groups.push(n);far+=1;
            if let Some(slot)=layers.far_slot(g.layer,g.run) && let Some(e)=self.routes.get_mut(g.layer).and_then(|v|v.get_mut(slot)) {
                t.routes.push((g.layer,slot,std::mem::replace(e,"")));
            }
        }
        if say {eprintln!("winner: tie {tie} is not at its file place: pieces {}, original {pal}, layer copies {}, shown {} (shared {shared}, ornaments {}, without a copy {alone}), host routes {}, far groups {far}, cells {}",
            own.len(),raw.len()-pal,t.ids.len(),extra.len(),t.routes.len(),room.len());}
        t.cells=std::sync::Arc::new(room);
        t
    }
    /// What the ray tracing room holds at the file place although the game has it elsewhere, by tie number.
    pub(in crate::viewer) fn guests(&self)->Vec<Guest>{
        let mut out:Vec<Guest>=self.away.taken.iter().filter(|(_,t)|!t.cells.is_empty()).filter_map(|(&tie,t)|{
            let (hidden,at)=t.now?;
            Some(Guest{tie,at:(!hidden).then_some(at.unwrap_or(IDENTITY)),cells:t.cells.clone()})
        }).collect();
        out.sort_unstable_by_key(|g|g.tie);
        out
    }
}
