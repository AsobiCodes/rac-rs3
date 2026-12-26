//! Scenery of another part of the map (`Occlusion::place`): the packet draws nothing of it. A level file can hold separate places in one
//! space, a station over a desert, and the game keeps them apart by its camera cells alone, so from the other one a piece hung in the sky.
//! A body goes when every tie it stands for is away. A body without a tie (the disc's terrain, pieces of ours) goes with the tie next to it.
//! Far scenery of our own that runs through a place where the game's camera goes is left out for good: the original has nothing there.
use super::Packet;
use crate::viewer::{Scene,gpu::p5::LayerSet};
use std::collections::HashMap;

/// `Item.h.w` of a body that is left out (visibility.wgsl `cull`); no end of the packet has this value.
const AWAY:f32=1./1024.;
/// Metres between the spheres within which a body without a tie of its own belongs to the tie next to it.
const AMONG:f32=15.;
/// Metres a body's own sphere counts at most: a huge sheet belongs to nobody.
const WIDE:f32=40.;
/// Side of a square of the plan in which the ties are looked up, metres.
const SQUARE:f32=32.;

#[derive(Default)]
pub(super) struct Elsewhere {
    scene:Option<usize>,
    changes:u32,
    /// Per instance the ties it stands for.
    ties:HashMap<usize,Vec<usize>>,
    away:Vec<bool>,
    /// Per body without a tie the tie next to it, and the far scenery that stands in the camera's way.
    next:Vec<Option<u32>>,
    buried:std::collections::HashSet<usize>,
}

type V=[f32;3];
fn square(x:f32)->i32 {(x/SQUARE).floor() as i32}

/// Per body without a tie of its own the tie next to it. `at`: centre and radius; `ties`: centre and radius. Once a map.
fn next(at:&[(V,f32)],own:&HashMap<usize,Vec<usize>>,ties:&[(V,f32)])->Vec<Option<u32>> {
    let mut plan:HashMap<(i32,i32),Vec<usize>>=HashMap::new();
    for (i,(c,r)) in ties.iter().enumerate() {
        let r=r+AMONG+WIDE;
        for x in square(c[0]-r)..=square(c[0]+r) {for y in square(c[1]-r)..=square(c[1]+r) {plan.entry((x,y)).or_default().push(i);}}
    }
    at.iter().enumerate().map(|(id,(p,size))|{
        if own.contains_key(&id) {return None;}
        let reach=size.min(WIDE)+AMONG;
        plan.get(&(square(p[0]),square(p[1])))?.iter().map(|&i|{
            let (c,r)=ties[i];
            ((0..3).map(|k|(c[k]-p[k]).powi(2)).sum::<f32>().sqrt()-r,i as u32)
        }).filter(|t|t.0<reach).min_by(|a,b|a.0.total_cmp(&b.0)).map(|t|t.1)
    }).collect()
}
/// Per body whether it goes.
fn choose(own:&HashMap<usize,Vec<usize>>,next:&[Option<u32>],away:&[bool])->Vec<bool> {
    let gone=|i:usize|away.get(i)==Some(&true);
    let mut all:Vec<bool>=next.iter().map(|n|n.is_some_and(|i|gone(i as usize))).collect();
    for (&id,ties) in own {if let Some(a)=all.get_mut(id) {*a=!ties.is_empty() && ties.iter().all(|&i|gone(i));}}
    all
}

/// The bodies of our far scenery (style word 0x80000000 of their pages, studio/winner.rs) with the middles of their faces.
pub(super) fn cliffs(data:&scene_winner::Data,rows:&[[f32;24]])->Vec<(usize,Vec<V>)> {
    let get=|k:&str|data.get(k).map_or(&[][..],|v|&v[..]);
    let (style,v,ix,batches)=(get("style"),get("vertices"),get("indices"),get("batches"));
    let word=|b:&[u8],i:usize|b.get(4*i..4*i+4).map(|w|u32::from_le_bytes([w[0],w[1],w[2],w[3]]));
    let vertex=|i:u32|->Option<[f32;4]> {Some(bytemuck::pod_read_unaligned(v.get(i as usize*32..i as usize*32+16)?))};
    let body=|m:&[f32;24]|->Option<Vec<V>> {
        let k=m[15] as usize;
        let (start,count)=(word(batches,4*k)? as usize,(word(batches,4*k+1)?+word(batches,4*k+2)?) as usize);
        let page=vertex(word(ix,start)?)?[3] as usize;
        if word(style,48+page)?!=0x8000_0000 {return None;}
        (start..start+count).step_by(3).map(|t|{
            let p=[vertex(word(ix,t)?)?,vertex(word(ix,t+1)?)?,vertex(word(ix,t+2)?)?];
            let c:V=std::array::from_fn(|i|(p[0][i]+p[1][i]+p[2][i])/3.);
            Some(std::array::from_fn(|r|(0..3).map(|i|m[4*r+i]*c[i]).sum::<f32>()+m[4*r+3]))
        }).collect()
    };
    rows.iter().enumerate().filter_map(|(id,m)|Some((id,body(m)?))).collect()
}

impl Packet {
    /// Once a frame, after the routes were made.
    pub(in crate::viewer) fn leave_elsewhere(&mut self,layers:&LayerSet,s:&Scene,r:&scene_winner::Renderer,q:&wgpu::Queue) {
        if !super::enabled() {return;}
        let fresh=self.elsewhere.scene!=self.scene;
        if !fresh && self.elsewhere.changes==s.occ.place.changes {return;}
        let start=std::time::Instant::now();
        if fresh {
            // The buffer of a new scene has the packet's own ends again.
            let mut of:HashMap<usize,Vec<usize>>=HashMap::new();
            for &(tie,piece) in layers.tie_pieces() {of.entry(piece).or_default().push(tie);}
            let mut ties:HashMap<usize,Vec<usize>>=HashMap::new();
            for (id,piece) in self.pal.iter().map(|(&p,&id)|(id,p)).chain(self.layers.values().flatten().map(|(k,&id)|(id,k.2))) {
                let Some(t)=of.get(&piece) else{continue};
                ties.entry(id).or_default().extend(t);
                if let Some(&dst)=self.replaced.get(&id) {ties.entry(dst).or_default().extend(t);}
            }
            let at:Vec<(V,f32)>=self.rows.iter().map(|m|([m[12],m[13],m[14]],(m[16]*m[16]+m[17]*m[17]+m[18]*m[18]).sqrt())).collect();
            let spheres:Vec<(V,f32)>=s.tie_cull.iter().map(|c|(c.centre,c.radius)).collect();
            let buried=self.buried(&s.occ);
            let same=self.elsewhere.away.len()==self.rows.len();
            self.elsewhere=super::elsewhere::Elsewhere{scene:self.scene,changes:0,next:next(&at,&ties,&spheres),buried,ties,away:if same {std::mem::take(&mut self.elsewhere.away)} else {vec![false;self.rows.len()]}};
        }
        self.elsewhere.changes=s.occ.place.changes;
        let mut away=choose(&self.elsewhere.ties,&self.elsewhere.next,&s.occ.place.away);
        for &id in &self.elsewhere.buried {away[id]=true;}
        let mut n=0;
        for (id,(now,was)) in away.iter().zip(&self.elsewhere.away).enumerate() {
            if now==was && !(fresh && *now) {continue;}
            n+=1;
            q.write_buffer(&r.instances,id as u64*96+76,bytemuck::bytes_of(if *now {&AWAY} else {&self.rows[id][19]}));
        }
        if crate::devtune::f32("elsewhere_log",0.)>0.5 && n>0 {
            eprintln!("elsewhere: {} of {} ties and {} of {} bodies belong to another part of the map, {n} changed, {:.2} ms",
                s.occ.place.away.iter().filter(|a|**a).count(),s.occ.place.away.len(),away.iter().filter(|a|**a).count(),away.len(),start.elapsed().as_secs_f64()*1e3);
        }
        self.elsewhere.away=away;
    }
    /// Far scenery with more than `cliff_room` of its faces in cells of the game's camera (4 m cubes). RAC_TUNE cliff_room=1: none.
    fn buried(&self,occ:&rac_formats::occlusion::Occlusion)->std::collections::HashSet<usize> {
        let most=crate::devtune::f32("cliff_room",0.03);
        let log=crate::devtune::f32("elsewhere_log",0.)>0.5;
        let mut all=std::collections::HashSet::new();
        for (id,faces) in &self.cliffs {
            let inside=faces.iter().filter(|p|{let c=p.map(|v|(v*0.25).floor() as i32);occ.cell(c[0],c[1],c[2]).is_some()}).count();
            let goes=inside as f32>most*faces.len() as f32;
            if log && inside>0 {eprintln!("elsewhere: far scenery {id}: {inside} of {} faces in the camera's room, goes {goes}",faces.len());}
            if goes {all.insert(*id);}
        }
        eprintln!("winner: far scenery in the camera's room: {} of {} bodies left out",all.len(),self.cliffs.len());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_body_goes_with_its_ties_and_an_added_one_with_its_neighbours() {
        let (ties,away)=([([0.,0.,0.],5.),([600.,0.,0.],5.),([700.,0.,0.],5.),([708.,0.,0.],5.)],[false,true,true,false]);
        let at=[[0.;3],[600.,0.,0.],[610.,0.,0.],[701.,0.,0.],[300.,0.,0.],[600.,0.,0.],[640.,0.,0.]].map(|p|(p,if p[0]==640. {30.} else {1.}));
        let own=HashMap::from([(0,vec![0]),(1,vec![1]),(5,vec![0,1])]);
        assert_eq!(choose(&own,&next(&at,&own,&ties),&away),[false,true,true,true,false,false,true]);
    }
}
