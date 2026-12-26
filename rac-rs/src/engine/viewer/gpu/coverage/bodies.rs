//! The bodies of scenery as the renderer draws them, in world space, for the walls the player meets (`crate::solid`). Only the finest form
//! of a body counts, and only what is closed: leaves, grilles and wires (cutouts) stay open. Plants, moss and small things are no walls.
use super::sources::Packet;
use crate::solid::Soup;
use crate::solid::plan::{self,Ways};
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};

/// `--solid-scan`: bodies and faces by unnamed / soft / with cut out faces.
static KINDS:[(AtomicU64,AtomicU64);8]=[const{(AtomicU64::new(0),AtomicU64::new(0))};8];
use std::collections::HashMap;

/// A body that is narrower than the one and lower than the other, or flat, is clutter (metres).
const SMALL:[f32;3]=[0.7,1.,0.45];
fn soft_name(n:&str)->bool {n.ends_with("/plants") || n.ends_with("/moss")}

impl Packet {
    /// What stands where, as a number for the walls kept from an earlier visit.
    pub(in crate::viewer) fn sum(&self,data:&scene_winner::Data)->crate::solid::kept::Sum {
        let mut s=crate::solid::kept::Sum::default();
        for k in ["instances","batches","instances.tsv","source_replacements"] {if let Some(d)=data.get(k) {s.bytes(d);}}
        for k in ["vertices","indices"] {if let Some(d)=data.get(k) {s.some(d);}}
        s
    }
    /// The box of a body in the world.
    fn hull(&self,m:&[f32;24])->Option<[[f32;3];2]> {
        let b=self.boxes.get(m[15] as usize)?;
        let mid:[f32;3]=std::array::from_fn(|r|m[4*r+3]+(0..3).map(|j|m[4*r+j]*(b[0][j]+b[1][j])*0.5).sum::<f32>());
        let half:[f32;3]=std::array::from_fn(|r|(0..3).map(|j|(m[4*r+j]*(b[1][j]-b[0][j])*0.5).abs()).sum::<f32>());
        Some([std::array::from_fn(|j|mid[j]-half[j]),std::array::from_fn(|j|mid[j]+half[j])]).filter(|b|b.iter().flatten().all(|v|v.is_finite()))
    }
    /// Every placed body of the packet. `old`: the game's own shape of it, drawn or only kept for comparison.
    pub(in crate::viewer) fn bodies(&self,data:&scene_winner::Data,ways:&Ways)->Soup {
        let word=|k:&str|data.get(k).and_then(|d|bytemuck::try_cast_slice::<u8,u32>(d).ok()).unwrap_or(&[]);
        let (batches,ix,vx)=(word("batches"),word("indices"),word("vertices"));
        let mut name:HashMap<usize,&str>=HashMap::new();
        for (asset,m) in &self.layers {for &id in m.values() {name.insert(id,asset);}}
        for &id in self.pal.values() {name.insert(id,"PAL");}
        // What stands in for a placement: a body of its own, whatever the placement was.
        let stands:std::collections::HashSet<usize>=self.replaced.values().copied().collect();
        // It is as soft as that placement was: what stands in for a plant is a plant.
        let leafy:std::collections::HashSet<usize>=self.replaced.iter().filter(|(from,_)|name.get(from).is_some_and(|n|soft_name(n))).map(|(_,&to)|to).collect();
        let part=|from:usize,to:usize|{
            let mut out=Soup::default();
            for (id,m) in self.rows.iter().enumerate().take(to).skip(from) {
                let old=name.get(&id)==Some(&"PAL") && !stands.contains(&id);
                let shown=m[23]==0. && !self.replaced.contains_key(&id);
                if !shown && !old {continue;}
                let k=m[15] as usize;
                let Some(&[start,n,cut,_])=batches.get(4*k..4*k+4) else{continue};
                // Leaves and moss are soft. Something with many cut out faces is a plant, whoever made it.
                let soft=!old && (name.get(&id).is_some_and(|n|soft_name(n)) || leafy.contains(&id) || cut>n/3);
                if crate::solid::noting() && !old {
                    let c=&KINDS[usize::from(!name.contains_key(&id))*4+usize::from(soft)*2+usize::from(cut>0)];
                    c.0.fetch_add(1,Relaxed);c.1.fetch_add(n as u64,Relaxed);
                }
                if soft {continue;}
                let Some(b)=self.hull(m) else{continue};
                let wide=(b[1][0]-b[0][0]).max(b[1][1]-b[0][1]);
                let high=b[1][2]-b[0][2];
                if !old && (wide<SMALL[0] && high<SMALL[1] || high<SMALL[2]) || !ways.meets(&b) {continue;}
                let p=|i:usize|->Option<[f32;3]> {
                    let v=8*(*ix.get(i)?) as usize;
                    let v=[f32::from_bits(*vx.get(v)?),f32::from_bits(*vx.get(v+1)?),f32::from_bits(*vx.get(v+2)?)];
                    Some(std::array::from_fn(|r|m[4*r]*v[0]+m[4*r+1]*v[1]+m[4*r+2]*v[2]+m[4*r+3]))
                };
                // Fine meshes: about one face for every 5 cm square is enough for columns of 10 cm.
                let (start,n)=(start as usize,n as usize/3);
                let face=|i:usize|{let t=start+3*i;Some([p(t)?,p(t+1)?,p(t+2)?])};
                let size=(0..64).filter_map(|i|face(i*n/64)).map(|t|plan::area(&t)).sum::<f32>()/64.;
                let step=((0.0025/size.max(1e-9)) as usize).clamp(1,(n/200).max(1));
                out.add(id as u32,old,&mut (0..n).step_by(step).filter_map(face).filter(|t|ways.matters(t)));
            }
            out
        };
        // Small pieces: the heavy bodies lie side by side.
        const PIECE:usize=16;
        let next=std::sync::atomic::AtomicUsize::new(0);
        let mut all:Vec<(usize,Soup)>=std::thread::scope(|s|{
            let jobs:Vec<_>=(0..crate::solid::hands()).map(|_|s.spawn(||{
                let mut mine=Vec::new();
                loop {
                    let k=next.fetch_add(PIECE,std::sync::atomic::Ordering::Relaxed);
                    if k>=self.rows.len() {return mine;}
                    mine.push((k,part(k,k+PIECE)));
                }
            })).collect();
            jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
        });
        all.sort_by_key(|p|p.0);
        let mut out=Soup::default();
        out.room(all.iter().map(|p|&p.1));
        for (_,s) in all {out.join(s);}
        if crate::solid::noting() {
            eprintln!("solid scan: named, soft, cut: {:?}",KINDS.iter().enumerate().map(|(i,c)|(i<4,i&2!=0,i&1!=0,c.0.swap(0,Relaxed),c.1.swap(0,Relaxed)/3)).filter(|c|c.3>0).collect::<Vec<_>>());
        }
        out
    }
}
