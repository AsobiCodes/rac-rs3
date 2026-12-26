//! The packet sorts triangles into a solid and a cut part by the alpha of their picture. On a material the game draws opaque that channel is
//! no coverage but the weight of a gloss layer: cut by it, a closed glass ball stood open. The live scene names, per tie, the textures the
//! game draws opaque (`Scene::tie_closed`). A batch whose cut part holds only such materials, for every instance of it, is drawn solid.
//! A wall that fades out at its foot (viewer/feetmist_near.rs) often shares its batch with real cut-outs: the triangles of the game's fading
//! strips are put first in the cut part, so that they alone go over to the solid one.
use super::Packet;
use crate::viewer::{Scene,gpu::p5::LayerSet};
use std::collections::{HashMap,HashSet};

/// The pages of the cut part of each batch, and the pages whose picture never reaches half coverage: no cut-out picture is like that.
#[derive(Default)]
pub(super) struct Cuts {batches:Vec<[u32;4]>,
    /// The lines that were changed on the card (`put`).
    drawn:std::sync::Mutex<HashMap<usize,[u32;4]>>,
    pages:Vec<HashSet<usize>>,faint:HashSet<usize>,
    /// The triangles of the cut part of each batch with their page (levels with faded feet only need them: `stand_down`).
    parts:HashMap<usize,Vec<(usize,[u32;3])>>,
    /// Batches all of whose pictures are like that: a body of glass.
    bodies:HashMap<usize,(super::shell::Body,super::shell::Look)>,
    /// Their finer surfaces, at the end of the packet.
    rounds:HashMap<usize,super::shell::Round>}
impl Cuts {
    /// A line of the batch table as it is now.
    pub(super) fn line(&self,k:usize)->[u32;4] {self.batches.get(k).copied().unwrap_or_default()}
    /// A line as the card has it now.
    pub(super) fn stands(&self,k:usize)->[u32;4] {self.drawn.lock().ok().and_then(|d|d.get(&k).copied()).unwrap_or_else(||self.line(k))}
    fn put(&self,r:&scene_winner::Renderer,q:&wgpu::Queue,k:usize,line:[u32;4]) {
        q.write_buffer(&r.batches,k as u64*16,bytemuck::cast_slice(&line));
        if let Ok(mut d)=self.drawn.lock() {d.insert(k,line);}
    }
    pub(super) fn has_body(&self,mut group:std::ops::Range<usize>)->bool {group.any(|k|self.bodies.contains_key(&k))}
    /// The table again after new forms have come into it (between.rs).
    pub(super) fn renew(&mut self,data:&scene_winner::Data) {
        self.batches=data["batches"].chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
        self.gather(data);
    }
    fn gather(&mut self,data:&scene_winner::Data) {
        self.parts.clear();
        if !crate::viewer::feetmist::near::shared() {return;}
        let (v,ix)=(&data["vertices"],&data["indices"]);
        for (k,b) in self.batches.iter().enumerate().filter(|(_,b)|b[2]>0) {
            let from=(b[0]+b[1]) as usize*4;
            let list=ix.get(from..from+b[2] as usize*4).unwrap_or(&[]).chunks_exact(12).filter_map(|t|{
                let t:[u32;3]=bytemuck::pod_read_unaligned(t);
                let at=t[0] as usize*32+12;
                Some((bytemuck::pod_read_unaligned::<f32>(v.get(at..at+4)?) as usize,t))
            }).collect::<Vec<_>>();
            if list.len()*3==b[2] as usize {self.parts.insert(k,list);}
        }
    }
    pub(super) fn read(data:&scene_winner::Data)->Self {
        let word=|a:&[u8]|u32::from_le_bytes(a[..4].try_into().unwrap());
        let (v,ix)=(&data["vertices"],&data["indices"]);
        let batches:Vec<[u32;4]>=data["batches"].chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
        let pages:Vec<HashSet<usize>>=batches.iter().map(|b|{
            let (from,n)=((b[0]+b[1]) as usize*4,b[2] as usize*4);
            ix.get(from..from+n).unwrap_or(&[]).chunks_exact(12).filter_map(|t|{
                let at=word(t) as usize*32+12;
                Some(f32::from_bits(word(v.get(at..at+4)?)) as usize)
            }).collect()
        }).collect();
        let used:HashSet<usize>=pages.iter().flatten().copied().collect();
        let mut faint:HashSet<usize>=used.into_iter().filter(|&p|peak(data,p).is_some_and(|a|a<128)).collect();
        let mut bodies=HashMap::new();
        for (k,b) in batches.iter().enumerate().filter(|(k,_)|!pages[*k].is_empty() && pages[*k].is_subset(&faint)) {
            let solid=ix.get(b[0] as usize*4..(b[0]+b[1]) as usize*4).unwrap_or(&[]).chunks_exact(4)
                .filter_map(|i|{let at=word(i) as usize*32+12;Some(f32::from_bits(word(v.get(at..at+4)?)) as usize)}).collect::<HashSet<_>>();
            if !solid.iter().all(|&p|peak(data,p).is_some_and(|a|a<128)) {continue;}
            let Some(body)=super::shell::Body::read(data,b) else{continue};
            if let Some(look)=super::shell::Look::read(data,body.main_page()) {bodies.insert(k,(body,look));}
        }
        faint.shrink_to_fit();
        Self{batches,drawn:Default::default(),pages,faint,bodies,parts:HashMap::new(),rounds:HashMap::new()}
    }
}
/// The highest alpha of a page's picture, of a small mip.
fn peak(data:&scene_winner::Data,page:usize)->Option<u8> {
    small(data,page)?.chunks_exact(4).map(|p|p[3]).max()
}
/// The mean colour (0..1) of a page's picture.
pub(super) fn mean(data:&scene_winner::Data,page:usize)->Option<[f32;3]> {
    let px=small(data,page)?;
    Some(std::array::from_fn(|k|px.chunks_exact(4).map(|p|p[k] as f32).sum::<f32>()/(px.len() as f32/4.*255.)))
}
fn small(data:&scene_winner::Data,page:usize)->Option<&[u8]> {
    let [bank,layer,..]:[f32;8]=bytemuck::pod_read_unaligned(data.get("pages")?.get(page*32..page*32+32)?);
    let (key,side,mip)=match bank {0.=>("bank0",128usize,2usize),1.=>("bank1",512,4),2.=>("bank2",1280,5),_=>return None};
    if !(layer>=0.) || layer.fract()!=0. {return None;}
    let size=|k:usize|4*(side>>k)*(side>>k);
    let start=layer as usize*(0..8).map(size).sum::<usize>()+(0..mip).map(size).sum::<usize>();
    data.get(key)?.get(start..start+size(mip))
}
impl Packet {
    /// Before the packet goes to the card: room for the round form of every body of glass.
    pub(in crate::viewer) fn round_bodies(&mut self,data:&mut scene_winner::Data) {
        self.cuts.gather(data);
        let mut list:Vec<usize>=self.cuts.bodies.keys().copied().collect();
        list.sort_unstable();
        for k in list {
            if let Some(r)=self.cuts.bodies[&k].0.round(data) {self.cuts.rounds.insert(k,r);}
        }
    }
    /// Once per scene, with the routes. `bases`: the first page of each layer's materials.
    pub(in crate::viewer) fn close(&self,layers:&LayerSet,s:&Scene,bases:&HashMap<&String,usize>,r:&scene_winner::Renderer,q:&wgpu::Queue){
        let tie_of:HashMap<usize,usize>=layers.tie_pieces().iter().map(|&(tie,piece)|(piece,tie)).collect();
        let none=Vec::new();
        let closed=|piece:usize|tie_of.get(&piece).and_then(|&i|s.tie_closed.get(i)).unwrap_or(&none);
        // The texture of a page; none for a picture of the layer's own.
        let mut key_of:HashMap<usize,u32>=self.keys.iter().map(|(&k,&p)|(p,k)).collect();
        for ((name,mat),info) in &self.materials {
            if let Some(base)=bases.get(name) && info.3!=u32::MAX {key_of.insert(base+mat,info.3);}
        }
        let plain=|k:u32|k&!rac_formats::shrubs::MATERIAL_BITS;
        let mut source:HashMap<usize,Vec<usize>>=HashMap::new();
        let all=self.pal.iter().map(|(&piece,&id)|(id,piece)).chain(self.layers.values().flatten().map(|(k,&id)|(id,k.2)));
        for (id,piece) in all {source.entry(self.replaced.get(&id).copied().unwrap_or(id)).or_default().push(piece);}
        let mut verdict:HashMap<usize,bool>=HashMap::new();
        let mut feet:HashMap<usize,HashSet<usize>>=HashMap::new();
        let mut shown:HashSet<(usize,u32)>=HashSet::new();
        for (id,row) in self.rows.iter().enumerate() {
            if self.replaced.contains_key(&id) {continue;}
            let first=row[15] as usize;
            for k in first..first+(row[22] as usize).max(1) {
                let Some(pages)=self.cuts.pages.get(k).filter(|p|!p.is_empty()) else{continue};
                let ok=source.get(&id).is_some_and(|from|from.iter().all(|&piece|{
                    let list=closed(piece);
                    !list.is_empty() && pages.iter().all(|p|match key_of.get(p) {
                        Some(&key)=>list.contains(&plain(key)),
                        None=>self.cuts.faint.contains(p),
                    })
                }));
                *verdict.entry(k).or_insert(true)&=ok;
                if let Some(mist)=&s.mist {
                    let own=pages.iter().filter(|p|key_of.get(p).is_some_and(|&key|mist.ground(plain(key)))).copied().collect::<Vec<_>>();
                    if !own.is_empty() {feet.entry(k).or_default().extend(own);}
                    // One free foot is enough: where the same piece stands on ground its strip runs into it.
                    for &t in source.get(&id).into_iter().flatten().filter_map(|piece|tie_of.get(piece)) {
                        for (&p,key) in pages.iter().filter_map(|p|Some((p,plain(*key_of.get(p)?)))).filter(|&(_,key)|mist.strip(t,key)) {
                            shown.insert((t,key));
                            feet.entry(k).or_default().insert(p);
                        }
                    }
                }
            }
        }
        let mut n=0;
        for (&k,_) in verdict.iter().filter(|v|*v.1) {
            let [start,solid,cut,list]=self.cuts.batches[k];
            self.cuts.put(r,q,k,[start,solid+cut,0,list]);
            n+=1;
        }
        let stand=s.mist.as_ref().is_some_and(|f|f.judge(|tie,key|shown.contains(&(tie,key))));
        if stand && crate::viewer::feetmist::near::shared() {self.stand_down(&verdict,&feet,r,q);}
        // A group with forms of our own: they hold the same materials.
        for (&first,&(to,forms)) in &self.moved {
            if (first..first+3).any(|k|verdict.get(&k)!=Some(&true)) {continue;}
            for k in to..to+forms {
                let [start,solid,cut,list]=self.cuts.batches[k];
                self.cuts.put(r,q,k,[start,solid+cut,0,list]);
            }
        }
        self.shells(&verdict,r,q);
        eprintln!("winner: {n} of {} cut batches are drawn closed, as the game does ({} ties with opaque materials)",verdict.len(),s.tie_closed.iter().filter(|c|!c.is_empty()).count());
    }
    /// The strips of `feet` (batch, their pages) go over to the solid part; the cut-outs that share the batch stay.
    fn stand_down(&self,verdict:&HashMap<usize,bool>,feet:&HashMap<usize,HashSet<usize>>,r:&scene_winner::Renderer,q:&wgpu::Queue){
        let (mut m,mut n)=(0,0);
        for (&first,own) in feet.iter().filter(|f|verdict.get(f.0)!=Some(&true)) {
            let forms=self.moved.get(&first).map_or(0..0,|&(to,forms)|to..to+forms);
            for k in std::iter::once(first).chain(forms) {
                let Some(part)=self.cuts.parts.get(&k) else{continue};
                let (strips,rest):(Vec<&(usize,[u32;3])>,Vec<&(usize,[u32;3])>)=part.iter().partition(|t|own.contains(&t.0));
                let lead=strips.len() as u32*3;
                let sorted:Vec<[u32;3]>=strips.into_iter().chain(rest).map(|t|t.1).collect();
                let [start,solid,cut,list]=self.cuts.batches[k];
                q.write_buffer(&r.indices,u64::from(start+solid)*4,bytemuck::cast_slice(&sorted));
                self.cuts.put(r,q,k,[start,solid+lead,cut-lead,list]);
                (m,n)=(m+1,n+lead/3);
            }
        }
        eprintln!("winner: {m} more batches stand down to their faded foot ({n} triangles)");
    }
    /// The pages of the cut part of a batch.
    pub(in crate::viewer) fn cut_pages(&self,k:usize)->Option<&HashSet<usize>> {self.cuts.pages.get(k).filter(|p|!p.is_empty())}
    /// Bodies made anew: drawn whole where the game draws their pictures whole, or where they show the same picture on their solid part (a
    /// fringe in a repeated picture is a slit then). Their vertex colours are paint, not baked light: said to the shader by the page.
    pub(in crate::viewer) fn shut(&self,list:&HashMap<usize,bool>,r:&scene_winner::Renderer,q:&wgpu::Queue){
        let mut done=0;
        for (&first,_) in list.iter().filter(|x|*x.1) {
            let n=self.rows.iter().find(|row|row[15] as usize==first).map_or(1,|row|(row[22] as usize).max(1));
            let own=self.moved.get(&first).map_or(0..0,|&(to,forms)|to..to+forms);
            for k in (first..first+n).chain(own) {
                let [start,solid,cut,list]=self.cuts.batches[k];
                self.cuts.put(r,q,k,[start,solid+cut,0,list]);
            }
            done+=1;
        }
        if crate::devtune::f32("new_ink",1.)>0.5 {
            let group=|first:usize|{let n=self.rows.iter().find(|row|row[15] as usize==first).map_or(1,|row|(row[22] as usize).max(1));first..first+n};
            let own:HashSet<usize>=list.keys().flat_map(|&k|group(k)).collect();
            let mut ink:HashSet<usize>=list.keys().flat_map(|&k|self.batches[k].pages.iter().copied()).collect();
            let all=ink.len();
            ink.retain(|p|self.batches.iter().enumerate().all(|(k,b)|own.contains(&k) || !b.pages.contains(p)));
            for &p in &ink {
                // The row number stays, the shader reads it as a whole number; the half says paint.
                let Some(s)=self.sheets.get(p).filter(|s|s[7]>=0. && s[7]<4e6) else{eprintln!("winner: picture {p} has no room for the mark");continue};
                q.write_buffer(&r.pages,p as u64*32+28,bytemuck::bytes_of(&(s[7].floor()+0.5)));
            }
            if all>0 {eprintln!("winner: {} of {all} pictures of bodies made anew take the vertex colours as paint, the others are used elsewhere too",ink.len());}
        }
        if !list.is_empty() {eprintln!("winner: {done} of {} bodies made anew are drawn closed",list.len());}
    }
    /// The bodies of glass among the closed batches. The distance tiers of one body share the picture of the finest.
    fn shells(&self,verdict:&HashMap<usize,bool>,r:&scene_winner::Renderer,q:&wgpu::Queue){
        let mut list:Vec<usize>=self.cuts.bodies.keys().copied().filter(|k|verdict.get(k)==Some(&true)).collect();
        list.sort_unstable();
        let alone=|page:usize|self.batches.iter().enumerate().all(|(k,b)|!b.pages.contains(&page) || list.binary_search(&k).is_ok());
        let mut looks:Vec<&super::shell::Look>=Vec::new();
        // A far tier of a handful of faces describes no round form: it takes the one of the tier before it.
        let tiers=|k:usize|self.rows.iter().any(|row|{let a=row[15] as usize;a<k && k<a+row[22] as usize});
        let mut form:Option<(usize,[u32;2])>=None;
        for &k in &list {
            let (own,Some(round))=(&self.cuts.bodies[&k].1,self.cuts.rounds.get(&k)) else{continue};
            if round.forms[0]==round.forms[1] {form=Some((k,[round.start,round.count]));}
            let [start,count]=match form {
                Some((last,range)) if last!=k && (last+1..=k).all(|j|tiers(j)) => {form=Some((k,range));range}
                _=>[round.start,round.count],
            };
            let look=match looks.iter().find(|l|self.cuts.pages[k].contains(&l.page()) || self.batches[k].pages.contains(&l.page())) {
                Some(l)=>*l,None=>{looks.push(own);own}
            };
            let (at,bytes)=round.dressed(look,alone(look.page()));
            q.write_buffer(&r.vertices,at,&bytes);
            self.cuts.put(r,q,k,[start,count,0,self.cuts.batches[k][3]]);
            eprintln!("winner: batch {k}, a round body of glass: {} faces, {} of {} pieces are ellipsoids",count/3,round.forms[0],round.forms[1]);
        }
        for look in looks {
            let page=look.page();
            let alone=alone(page);
            if alone {q.write_buffer(&r.pages,page as u64*32,bytemuck::cast_slice(&look.glass()));}
            eprintln!("winner: closed body of glass, batches {list:?}, page its own {alone}: {look:?}");
        }
    }
}
