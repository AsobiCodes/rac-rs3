//! Packet rows are emitted by the geometry compiler in source placement order
//! within each mesh. Material IDs are retained across the solid/cutout sort.
use super::{enabled,logging,HashMap};
use std::collections::HashSet;
use crate::viewer::Draw;
#[derive(Default)]
pub(in crate::viewer) struct Span {
    pub pages:HashSet<usize>,pub masked:bool,pub solid:bool,pub geological:bool,
}
#[derive(Default)]
pub(in crate::viewer) struct Packet {
    pub materials:HashMap<(String,usize),(usize,u32,u32,u32)>,
    pub layers:HashMap<String,HashMap<(usize,usize,usize),usize>>,
    pub page_count:usize,pub pal:HashMap<usize,usize>,pub keys:HashMap<u32,usize>,
    /// The mean colour (0..1) of the picture drawn for each terrain sheet.
    pub ground:HashMap<u32,[f32;3]>,
    pub structures:HashSet<usize>,
    pub sparse_alpha:HashSet<usize>,
    pub batches:Vec<Span>,pub batch:Vec<usize>,pub order:Vec<String>,
    pub valid:bool,pub(super) cuts:super::closed::Cuts,pub(super) near_done:bool,pub(super) alpha:Vec<[f32;3]>,
    pub switches:Vec<Alternate>,pub active_layers:Vec<bool>,
    /// (piece, picture) of the disc's own pieces in the packet: is every face with this picture there (studio/winner/own.rs)?
    pub own_ties:HashMap<(usize,u32),bool>,
    /// The older page of a picture that has a second one, made for a piece as large as a ship.
    pub twice:HashMap<u32,usize>,
    pub routes:Vec<Vec<&'static str>>,pub scene:Option<usize>,
    pub ties:HashMap<u32,(usize,&'static str)>,pub shrubs:Vec<&'static str>,
    pub world:Vec<(Draw,usize,&'static str)>,
    pub hidden:HashSet<u32>,pub replaced:HashMap<usize,usize>,
    pub(super) away:super::moved::Away,
    /// Groups with forms of our own (between.rs), and the factor of the draw distance row that is in their table.
    pub(super) floors:super::plate::Floors,pub(super) kept:super::pick::Kept,pub(super) moved:super::between::Moved,pub(super) paced:bool,pub(super) paces:f32,
    /// Plants: the depths of their last two forms as they stand in the packet, and the factor of the Draw distance row they carry now.
    pub(super) leaves:Vec<(usize,[f32;2])>,pub(super) leaf_pace:f32,
    /// Per group (its first batch in the packet) what its middle and far form lack, in local units (error.rs).
    pub(super) errors:HashMap<usize,[f32;2]>,
    /// The instances as the packet has them and the local box of each batch (moved.rs).
    pub(in crate::viewer) rows:Vec<[f32;24]>,pub(super) boxes:Vec<[[f32;3];2]>,
    /// Places on the surface of each batch (p5/visible/redone.rs).
    pub(in crate::viewer) skins:Vec<super::Skin>,
    /// The pages as the packet has them.
    pub(super) sheets:Vec<[f32;8]>,
    /// Bodies round the eye, and per batch whether its normals tell the side (inside.rs).
    pub(super) elsewhere:super::elsewhere::Elsewhere,
    /// Per body of our far scenery the middles of its faces (elsewhere.rs).
    pub(super) cliffs:Vec<(usize,Vec<[f32;3]>)>,
    pub(super) within:super::inside::Within,pub(super) sound:Vec<f32>,pub(super) shapes:super::inside::Shapes,
}
impl Packet {
    pub(in crate::viewer) fn new(data:&scene_winner::Data)->Self {
        if !enabled() && !logging(){return Self::default();}
        Self::read(data).unwrap_or_else(||{
            // [P83 INSTALL] A missing table has its own line (source_ids.rs); here one that is there and has a wrong row.
            crate::refused::note(std::path::Path::new("instances.tsv / catalog.tsv of the level's packet"),"a table is missing or has a wrong row: the level is drawn the slower way");
            Self::default()
        })
    }
    fn read(data:&scene_winner::Data)->Option<Self>{
        let mut p=Self::default();
        let table=|key:&str|std::str::from_utf8(data.get(key)?).ok();
        for (i,line) in table("catalog.tsv")?.lines().enumerate(){
            p.page_count+=1;
            p.keys.insert(u32::from_str_radix(line.split_whitespace().next()?,16).ok()?,i);
        }
        // Pages made for the disc's own pieces (studio/winner/own.rs).
        if let Some(more)=data.get("own_pages") {for k in more.chunks_exact(8) {let w=|i:usize|u32::from_le_bytes(k[i..i+4].try_into().unwrap());if let Some(was)=p.keys.insert(w(0),w(4) as usize) {p.twice.insert(w(0),was);}}}
        if let Some(own)=data.get("own_ties") {p.own_ties=own.chunks_exact(12).map(|k|{let w=|i:usize|u32::from_le_bytes(k[i..i+4].try_into().unwrap());((w(0) as usize,w(4)),w(8)!=0)}).collect();}
        p.ground=p.keys.iter().filter(|(k,_)|**k<0x100).filter_map(|(&k,&i)|Some((k,super::closed::mean(data,i)?))).collect();
        p.cuts=super::closed::Cuts::read(data);p.sound=super::inside::sound(data);
        if logging() {p.alpha=super::near::alpha(data);}
        p.sheets=data["pages"].chunks_exact(32).map(bytemuck::pod_read_unaligned).collect();
        p.sparse_alpha=super::detail::sparse_alpha(data,p.page_count);
        let word=|a:&[u8]|u32::from_le_bytes(a[..4].try_into().unwrap()) as usize;
        // Pages with another gain (studio/winner/tint.rs) count as the ones they were made from too.
        let twins:HashMap<usize,usize>=data.get("tint_pages").map_or_else(HashMap::new,|t|t.chunks_exact(8).map(|k|(word(k),word(&k[4..]))).collect());
        let v=&data["vertices"];
        let ix=&data["indices"];
        for b in data["batches"].chunks_exact(16){
            let mut span=Span{solid:word(&b[4..])>0,masked:word(&b[8..])>0,..Default::default()};
            let start=word(b)*4;
            let end=start+(word(&b[4..])+word(&b[8..]))*4;
            for tri in ix.get(start..end)?.chunks_exact(12){
                let at=word(tri)*32+12;
                let page=f32::from_bits(word(v.get(at..at+4)?) as u32) as usize;
                span.pages.insert(page);
                span.pages.extend(twins.get(&page));
            }
            let mut lohi=[[f32::INFINITY;3],[f32::NEG_INFINITY;3]];
            for i in ix.get(start..end)?.chunks_exact(4){
                let at=word(i)*32;
                for j in 0..3 {
                    let x=f32::from_bits(word(v.get(at+4*j..at+4*j+4)?) as u32);
                    lohi[0][j]=lohi[0][j].min(x);lohi[1][j]=lohi[1][j].max(x);
                }
            }
            p.boxes.push(lohi);
            // Plants and moss have their own rules; heavy bodies are never asked about.
            let corner=|i:&[u8]|->Option<[f32;3]> {let at=word(i)*32;let b=v.get(at..at+12)?;Some(std::array::from_fn(|j|f32::from_bits(word(&b[4*j..]) as u32)))};
            p.skins.push(if end-start<=12*4000 {
                super::Skin::of(ix.get(start..end)?.chunks_exact(12).filter_map(|t|Some([corner(&t[..4])?,corner(&t[4..8])?,corner(&t[8..])?])))
            } else {Default::default()});
            if let Some(s)=p.skins.last_mut() && !s.at.is_empty() {
                s.tint=[[255;4],[0;4]];
                let page=|t:&[u8]|->Option<usize> {let at=word(t)*32+12;Some(f32::from_bits(word(v.get(at..at+4)?) as u32) as usize)};
                let of=|r:std::ops::Range<usize>|->Option<HashSet<usize>> {Some(ix.get(r)?.chunks_exact(12).filter_map(page).collect())};
                let cut=start+word(&b[4..])*4;
                s.whole=of(cut..end)?.is_subset(&of(start..cut)?);
                for i in ix.get(start..end)?.chunks_exact(4) {
                    let c=v.get(word(i)*32+24..word(i)*32+28)?;
                    for j in 0..4 {s.tint[0][j]=s.tint[0][j].min(c[j]);s.tint[1][j]=s.tint[1][j].max(c[j]);}
                }
            }
            // Keep the entire rock model on its authored distance tiers. The
            // coarse source assembly uses different vertices and materials.
            span.geological = !span.pages.is_empty() && span.pages.iter().all(|&id| {
                let Some(at) = id.checked_mul(32).and_then(|n| n.checked_add(12)) else { return false };
                data["pages"].get(at..at.saturating_add(4)).is_some_and(|tag|
                    tag == (-79.0f32).to_le_bytes() || tag == (-80.0f32).to_le_bytes())
            });
            p.batches.push(span);
        }
        p.rows=data["instances"].chunks_exact(96).map(bytemuck::pod_read_unaligned).collect();
        if let Some(swaps)=data.get("source_replacements"){
            for record in swaps.chunks_exact(8){
                let dst=word(&record[4..]);
                let row=data["instances"].get(dst*96..dst*96+96)?;
                let k=f32::from_bits(word(&row[60..]) as u32) as usize;
                if word(&row[92..])==0 && !p.batches.get(k)?.pages.is_empty(){
                    p.replaced.insert(word(record),dst);
                }
            }
        }
        for (id,line) in table("instances.tsv")?.lines().skip(1).enumerate(){
            let mut row=line.split_whitespace();
            if row.next()?.parse::<usize>().ok()?!=id{return None;}
            let asset=row.next()?;
            let mesh=row.next()?;let placement=row.next()?;let piece=row.next()?;
            let a=data["instances"].get(id*96..id*96+96)?;
            let val=|i:usize|f32::from_bits(word(&a[4*i..]) as u32);
            let batch=val(15) as usize;
            p.batch.push(batch);
            // These source labels describe mesh families. Leaf clusters and loose
            // props intentionally change projected area at their authored tiers.
            // If a prototype is shared, any structural use protects it everywhere.
            if matches!(asset,"A/buildings"|"B/kit"){p.structures.insert(batch);}
            if (val(23)!=0. && !p.replaced.contains_key(&id)) || p.batches.get(batch)?.pages.is_empty(){continue;}
            if asset=="PAL" {
                p.pal.insert(piece.parse().ok()?,id);
            } else if mesh!="-" {
                if !p.layers.contains_key(asset){p.order.push(asset.to_owned());}
                let key=(placement.parse().ok()?,mesh.parse().ok()?,piece.parse().ok()?);
                if p.layers.entry(asset.to_owned()).or_default().insert(key,id).is_some(){return None;}
            }
        }
        p.shapes=super::inside::Shapes::read(data,&p.structures,&p.boxes);
        eprintln!("GF_INDEX instances={} pal={} assets={:?} replacements={}",p.batch.len(),p.pal.len(),p.order,p.replaced.len());
        p.valid=true;
        Some(p)
    }
    pub(in crate::viewer) fn tie(&self,d:&Draw)->(usize,&'static str){
        self.ties.get(&d.start).copied().unwrap_or((usize::MAX,"tie-source"))
    }
}

/// A group has one original distant representation. All of its primary
/// instances must change ownership together, at the same camera distance.
pub(in crate::viewer) struct Alternate {
    pub layer:usize,pub run:usize,pub native:Option<Vec<(std::ops::Range<u32>,u32)>>,
    pub center:[f32;3],pub radius:f32,pub far:f32,pub ids:Vec<u32>,pub active:bool,
    /// How many of its members the game has elsewhere: then the near form stays.
    pub held:u32,
}
impl Packet {
    pub(in crate::viewer) fn select_alternates(&mut self,eye:[f32;3],renderer:&scene_winner::Renderer,q:&wgpu::Queue){
        if !enabled(){return;}
        for group in &mut self.switches {
            let [x,y,z]=std::array::from_fn(|i|group.center[i]-eye[i]);
            let far=group.held==0 && (x*x+y*y+z*z).sqrt()-group.radius>group.far;
            if far==group.active {continue;}
            // What the game hides itself stays out when its group returns to the near form.
            for &id in group.ids.iter().filter(|&&id|far || !self.away.hides(id)) {renderer.set_fixture_visible(q,id,!far);}
            group.active=far;
        }
    }
}

impl Packet {
    /// The Draw distance row is the cost limit: High = `step_px`, where the change is not seen; Medium and Low by these factors.
    /// `zoom`: metres per pixel here against those of the plain view at 2560 x 1440, so aiming, scopes and film cameras and any size of the
    /// picture obey the same limit.
    pub(in crate::viewer) fn pace(&mut self,far:Option<crate::viewer::fardraw::Level>,zoom:f32,r:&scene_winner::Renderer,q:&wgpu::Queue) {
        use crate::viewer::fardraw::Level;
        let k=match (far,super::between::many()) {(Some(Level::High),_)=>1.,(Some(Level::Medium),new)=>if new {2.} else {1.5},(None,new)=>if new {4.} else {2.}};
        self.keep_leaves(k,r,q);
        let k=if super::error::all() && zoom.is_finite() {(k*zoom.clamp(0.05,4.)).min(8.)} else {k};
        if !self.paced || self.paces==k {return;}
        self.paces=k;
        q.write_buffer(&r.batches,r.batches.size()-16,&k.to_le_bytes());
    }
    /// The last two forms of a plant are a few flat sheets: the Draw distance row never brings those nearer. Their depths go out by the same
    /// factor by which the row shortens all of them, so Low and Medium only take the forms between them (fewer triangles, same leaves) earlier.
    fn keep_leaves(&mut self,k:f32,r:&scene_winner::Renderer,q:&wgpu::Queue) {
        if !self.paced || self.leaf_pace==k || (self.leaf_pace==0. && k==1.) {return;}
        self.leaf_pace=k;
        for (id,d) in &self.leaves {
            let far=d.map(|v|if v<1e9 {v*k} else {v});
            q.write_buffer(&r.instances,*id as u64*96+80,bytemuck::cast_slice(&far));
        }
    }
    /// Never let an empty tier or a changed set of surfaces
    /// replace a submitted solid or cutout. Keep the primary for mixed shells.
    pub(in crate::viewer) fn prepare_detail(&mut self,data:&mut scene_winner::Data){
        let safe_depth=super::detail::tiers(self,data);
        self.floors=super::plate::Floors::read(self,data);
        self.kept=super::pick::Kept::keep(data);
        self.cliffs=super::elsewhere::cliffs(data,&self.rows);
        // The middle form of a leaf is a few flat sheets, on screen from 9 m on. A plant and what stands in for it keep the finer forms further.
        let further=["plant_near","plant_mid"].map(|k|crate::devtune::f32(k,if k=="plant_near" {6.}else{4.}).max(1.));
        let plants:HashSet<usize>=self.layers.iter().filter(|(name,_)|name.ends_with("/plants")).flat_map(|(_,m)|m.values())
            .map(|id|self.replaced.get(id).copied().unwrap_or(*id)).collect();
        // step_exact=0: the older rule for all (nine of ten points), not only for plants.
        let exact=crate::devtune::f32("step_exact",1.)>0.5;
        // Plants under the rule of all others: flowers lost their petals and leaves by the older one (map 11).
        let strict=crate::devtune::f32("step_plants",f32::from(u8::from(super::between::many())))>0.5;
        let plant_groups:HashSet<usize>=self.rows.iter().enumerate().filter(|(id,_)|!exact || (plants.contains(id) && !strict)).map(|(_,row)|row[15] as usize).collect();
        let leafy:HashSet<usize>=plants.iter().filter_map(|id|self.rows.get(*id)).map(|r|r[15] as usize).collect();
        let cover:HashSet<usize>=self.layers.iter().filter(|(name,_)|name.ends_with("/moss") && crate::devtune::f32("step_cover",0.)<0.5).flat_map(|(_,m)|m.values())
            .map(|id|self.rows[self.replaced.get(id).copied().unwrap_or(*id)][15] as usize).collect();
        let rule=|first:usize|if plant_groups.contains(&first) {super::error::Rule::Leaves} else if cover.contains(&first) {super::error::Rule::Cover} else {super::error::Rule::Whole};
        let mut pushed=0usize;
        // What stands in for a placement has only round placeholder distances: it takes those of the placement.
        let mut authored:HashMap<usize,[f32;2]>=HashMap::new();
        if crate::devtune::f32("step_source",0.)>0.5 {
            for (&from,&to) in &self.replaced {
                let row=&self.rows[from];
                if row[22]>1. {
                    let e=authored.entry(to).or_insert([row[20],row[21]]);
                    *e=[e[0].max(row[20]),e[1].max(row[21])];
                }
            }
        }
        // Every coarser form waits until its outline is less than this many pixels off (0 = no such rule).
        let px=super::step_limit();
        super::error::table(self,data,"in the packet");
        let errors=if px>0. {super::error::measure(data,&rule)} else {None}.unwrap_or_default();
        let Some(items)=data.get_mut("instances") else{return};
        let mut protected=0usize;
        let mut counts=[0usize;2];
        let everywhere=super::error::all();
        for (id,row) in items.chunks_exact_mut(96).enumerate() {
            let item:&mut [f32;24]=bytemuck::from_bytes_mut(row);
            let first=item[15] as usize;
            let n=item[22] as usize;
            if n<=1 || item[23]<0.{continue;}
            let Some(tiers)=self.batches.get(first..first+n) else{continue};
            let primary=&tiers[0];
            let safe=primary.solid!=primary.masked && !primary.pages.is_empty()
                && tiers.iter().skip(1).all(|s|s.solid==primary.solid && s.masked==primary.masked && s.pages==primary.pages);
            if !safe {
                item[20]=f32::MAX;
                item[21]=f32::MAX;
            }
            // With one rule for all the measured error guards walls and facades too, better than a lock by class.
            if safe && !everywhere && primary.solid && self.structures.contains(&first) {
                let keep=safe_depth.as_ref().and_then(|d|d.get(&first)).copied().unwrap_or(1);
                if keep<n {
                    if keep<2 {item[20]=f32::MAX;}
                    item[21]=f32::MAX;
                    protected+=1;
                }
            }
            // Without the pixel rule: plants at least so much further.
            if safe && px<=0. && plants.contains(&id) {
                // Never past the distances that short packets reach this way: newer packets already have far ones of their own.
                item[20]=item[20].max((item[20]*further[0]).min(54.));
                item[21]=item[21].max((item[21]*further[1]).min(128.)).max(item[20]);
                pushed+=1;
            }
            if safe {
                let mut grow=|[a,b]:[f32;2]| {
                    item[20]=item[20].max(a);
                    item[21]=item[21].max(b).max(item[20]);
                };
                if let Some(&d)=authored.get(&id) {grow(d);}
                if let Some(&e)=errors.get(&first) {let d=super::error::depths(e,&self.rows[id],px); grow(if leafy.contains(&first) {d.map(super::between::loosen)} else {d});}
            }
            self.rows[id][20..22].copy_from_slice(&item[20..22]);
            counts[safe as usize]+=1;
        }
        super::error::table(self,data,"now");
        let lines=data.get("batches").cloned().unwrap_or_default();
        if let Some(items)=data.get_mut("instances") {super::ends::by_size(items,&mut self.rows,&lines);}
        self.errors=errors;
        if px>0. && crate::devtune::f32("step_between",1.)>0.5 {
            let fit=|first:usize,n:usize|self.batches.get(first..first+n).is_some_and(|t|{
                (everywhere || !self.structures.contains(&first)) && t[0].solid!=t[0].masked && !t[0].pages.is_empty() && !self.cuts.has_body(first..first+n)
                    && t[1..].iter().all(|s|s.solid==t[0].solid && s.masked==t[0].masked && s.pages==t[0].pages)
            });
            if let Some(moved)=super::between::insert(data,px,&fit,&rule,&|first|leafy.contains(&first),&self.errors) {
                self.moved=moved;
                // The depths of the packet's own forms, some moved out by it.
                if let Some(items)=data.get("instances") {
                    for (row,item) in self.rows.iter_mut().zip(items.chunks_exact(96)) {
                        row[20..22].copy_from_slice(&bytemuck::pod_read_unaligned::<[f32;24]>(item)[20..22]);
                    }
                }
                self.cuts.renew(data);
                self.paced=true;
            }
        }
        if self.paced && !strict && crate::devtune::f32("plant_pace",0.)<0.5 {
            let Some(items)=data.get("instances") else{return};
            self.leaves=items.chunks_exact(96).enumerate().filter(|(id,_)|plants.contains(id)).filter_map(|(id,row)|{
                let m:[f32;24]=bytemuck::pod_read_unaligned(row);
                (m[22]>1.).then_some((id,[m[20],m[21]]))
            }).collect();
        }
        eprintln!("winner: complete detail groups {}, locked to primary {}, protected surfaces {protected}, plants with finer forms {} / {} times as far {pushed}",counts[1],counts[0],further[0],further[1]);
    }
}
