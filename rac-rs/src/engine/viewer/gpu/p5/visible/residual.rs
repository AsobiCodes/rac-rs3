//! Preserve authored IDs when grouping by spatial cell, sorting materials
//! and substituting the original far detail of a placement group.
use super::{LayerSet,planes,append};
mod shell;
#[path="redone.rs"]
pub(in crate::viewer) mod redone;
use super::super::{Draft,CardPipes,Texture,Piece,Mesh};
use crate::viewer::{Scene,Draw,gpu::coverage::{self,Packet,Ledger}};
use std::collections::{BTreeMap,HashMap,HashSet};

#[derive(Default)]
pub(in crate::viewer::gpu::p5) struct Inventory {
    pub(super) placements:Vec<Option<(usize,usize,usize)>>,
    lens:Vec<bool>,spans:redone::Spans,places:Vec<[f32;12]>,open:Vec<f32>,
    surface_alpha:Vec<bool>,
    materials:Vec<(usize,u32,u32,u32)>,
    pages:Vec<u32>, pub(in crate::viewer::gpu::p5) asset:String,count:usize,
}
impl Inventory {
    pub(in crate::viewer::gpu::p5) fn new(d:&Draft,textures:&HashMap<u32,Texture>)->Self {
        if !coverage::enabled() && !coverage::logging(){return Self::default();}
        let mut placements=vec![None;d.matrices.len()];
        for r in &d.runs {
            for j in r.start as usize..r.end as usize {
                if let Some(&(id,piece))=d.placement_ids.get(j){placements[j]=Some((id,r.mesh,piece));}
            }
        }
        let materials=d.mats.iter().take(d.material_count).map(|m|{
            let mut crc=crc32fast::Hasher::new();
            if coverage::logging() && let Some(t)=m.pixels.as_ref().or_else(||textures.get(&m.page)){
                for pixel in &t.rgba {crc.update(&pixel[..3]);}
            }
            (m.flags,m.surface_id,crc.finalize(),m.page)
        }).collect();
        // Thin co-planar, untextured lens surfaces need their original
        // vertex response. Keep the two returns in their original order.
        let lens=d.parts.iter().map(|part|{
            let mut extent=part.bounds.radius();
            extent.sort_unstable_by(f32::total_cmp);
            extent[0]<0.05*extent[1] && extent[1]>=0.98*extent[2] &&
                part.spans.len()>=2 && part.spans.iter().all(|(m,_)|
                    d.mats[*m].page==u32::MAX && !d.mats[*m].glow)
        }).collect();
        let alpha:Vec<_>=d.mats.iter().map(|m|m.gain[3]<1. ||
            m.pixels.as_ref().or_else(||textures.get(&m.page)).is_some_and(|t|
                t.rgba.iter().any(|pixel|pixel[3]!=255))).collect();
        // How much of each picture is cut out.
        let open=d.mats.iter().map(|m|m.pixels.as_ref().or_else(||textures.get(&m.page)).map_or(0.,|t|
            t.rgba.iter().filter(|x|x[3]<92).count() as f32/t.rgba.len().max(1) as f32)).collect();
        let surface_alpha=d.parts.iter().map(|part|
            part.spans.iter().any(|(m,_)|alpha[*m]) &&
            !part.spans.iter().any(|(m,_)|d.mats[*m].glow)).collect();
        Self{surface_alpha,open,spans:redone::spans(d),places:if d.matrices.len()<=8000 {d.matrices.clone()} else {Vec::new()},lens,materials,placements,pages:d.mats.iter().map(|m|m.page).collect(),asset:d.asset.clone(),count:d.material_count}
    }
}
#[derive(Default)]
pub(in crate::viewer::gpu::p5) struct Resident {
    // Sorted exactly as SceneCtx::batch_spare, with placement boundaries kept.
    world:Vec<(usize,u32,u32)>,pub(super) ties:Vec<(usize,usize)>,pub(super) shrubs:Vec<(usize,usize)>,
    /// The disc's clear panes: the packet's bodies for them are not drawn (own.rs `panes`).
    panes:std::sync::Arc<HashSet<usize>>,
    /// The disc's soft sheets whose stones are ours: the faces left in the scene are drawn, our body too.
    sheets:HashSet<usize>,
}
/// For the log: [draws, triangles] of the full forms by (piece of the disc in the list, reason), and the first the older renderer draws.
#[derive(Default)]
struct Tally {sums:BTreeMap<(bool,&'static str),[usize;2]>,first:Vec<(usize,u32,Option<usize>,Option<usize>,Option<bool>)>}
impl Tally {
    fn add(&mut self,p:&Packet,piece:usize,key:u32,count:u32,id:Option<u32>,reason:&'static str){
        let bare=crate::shrubs::bare_key(key);
        let own=p.own_ties.get(&(piece,bare)).copied();
        let sum=self.sums.entry((own.is_some(),reason)).or_default();
        sum[0]+=1;sum[1]+=count as usize/3;
        if own.is_some() && !reason.is_empty() && id.is_some() && self.first.len()<5 {
            self.first.push((piece,key,p.keys.get(&bare).copied(),p.twice.get(&bare).copied(),own));
        }
    }
}
impl Resident {
    pub(in crate::viewer::gpu::p5) fn new(pieces:&[Piece],terrain:&[Mesh],panes:std::sync::Arc<HashSet<usize>>,sheets:HashSet<usize>)->Self {
        let mut out=Self{panes,sheets,..Self::default()};
        if !coverage::enabled() && !coverage::logging(){return out;}
        let mut pieces_by_mesh=HashMap::new();
        for (piece,p) in pieces.iter().enumerate(){
            match p.at {
                Some((0,i,_))=>{pieces_by_mesh.insert(i,piece);},
                Some((1,i,_))=>out.ties.push((i,piece)),
                Some((2,i,_))=>out.shrubs.push((i,piece)),
                _=>{}
            }
        }
        let mut spans=BTreeMap::new();
        for (i,t) in terrain.iter().enumerate(){
            for &(key,_) in &t.faces {*spans.entry((key,i)).or_insert(0u32)+=3;}
        }
        for ((key,i),size) in spans {
            out.world.push((*pieces_by_mesh.get(&i).unwrap_or(&usize::MAX),key,size));
        }
        out
    }
    fn route(&self,s:&Scene,p:&mut Packet,hide:&mut HashSet<u32>){
        let by_slot:HashMap<_,_>=s.tex_slots.iter().map(|(&k,&v)|(v,k&crate::mobies::KEY_MASK)).collect();
        // 1 = the disc's own pieces are asked by piece and picture, 2 = all others by the plain key too.
        let by_piece=crate::devtune::f32("own_ties",0.);
        let decision=|piece:usize,key:u32,kind:&'static str| {
            let Some(&id)=p.pal.get(&piece) else{return (None,kind)};
            if p.replaced.contains_key(&id){return (None,"");}
            let span=&p.batches[p.batch[id]];
            let has=p.keys.get(&(key&crate::mobies::KEY_MASK)).is_some_and(|k|span.pages.contains(k));
            // Keys of ties and shrubs carry the sharpness of their material too, and a picture can have two pages: both hid the owner.
            let bare=crate::shrubs::bare_key(key);
            let has=match p.own_ties.get(&(piece,bare)) {
                Some(&all) if by_piece>0.5 && kind=="tie-source"=>all,
                _=>has || by_piece>1.5 && [&p.keys,&p.twice].iter().any(|m|m.get(&bare).is_some_and(|k|span.pages.contains(k))),
            };
            let reason=if !has{
                kind
            } else if span.masked && !span.solid && kind!="world-source" {"masked-resident"} else {""};
            (Some(id as u32),reason)
        };
        let mut start=0;
        p.world.clear();p.ties.clear();p.shrubs=vec!["shrub-source";s.shrubs.draws.len()];
        let mut draws=s.world.draws.iter().peekable();
        for &(piece,key,count) in &self.world {
            while draws.peek().is_some_and(|d|d.start+d.count<=start){draws.next();}
            if let Some(&d)=draws.peek(){
                let (_,reason)=decision(piece,key,"world-source");
                p.world.push((Draw{start,count,..*d},piece,reason));
            }
            start+=count;
        }
        let mut tally=Tally::default();
        for &(i,piece) in &self.ties {
            let Some(lods)=s.tie_ranges.get(i) else{continue};
            for (tier,range) in lods.iter().enumerate(){
                for d in &s.tie_draws[range.start as usize..range.end as usize] {
                    let key=by_slot.get(&d.texture).copied().unwrap_or(u32::MAX);
                    let (id,mut reason)=decision(piece,key,"tie-source");
                    if tier>0 && reason=="tie-source" && let Some(n)=id {
                        let span=&p.batches[p.batch[n as usize]];
                        reason=if span.masked && !span.solid {"masked-resident"} else {""};
                    }
                    if reason=="masked-resident" {hide.extend(id);}
                    if tier==0 {tally.add(p,piece,key,d.count,id,reason);}
                    p.ties.insert(d.start,(piece,reason));
                }
            }
        }
        eprintln!("winner: ties by owner (own_ties={by_piece}; {} of {} have a piece): {:?}; not in the packet: {:x?}",self.ties.len(),s.tie_ranges.len(),tally.sums,tally.first);
        for (key,&id) in p.layers.values().flatten().filter(|(key,_)|self.panes.contains(&key.2)) {
            eprintln!("clear pane: body {id} of piece {} is not drawn",key.2);
            hide.extend([id as u32,p.replaced.get(&id).copied().unwrap_or(id) as u32]);
        }
        for &(i,piece) in &self.shrubs {
            let Some((range,_))=s.shrub_ranges.get(i) else{continue};
            for j in range.clone(){
                let d=&s.shrubs.draws[j];
                let key=by_slot.get(&d.texture).copied().unwrap_or(u32::MAX);
                let (id,reason)=if self.panes.contains(&piece) {(p.pal.get(&piece).map(|&id|id as u32),"pane")} else if self.sheets.contains(&piece) {(None,"sheet")} else {decision(piece,key,"shrub-source")};
                if reason=="pane" {hide.extend(id);}
                if reason=="masked-resident"{hide.extend(id);}
                p.shrubs[j]=reason;
            }
        }
    }
}
fn bounds(m:[[f32;4];4],(c,r):([f32;3],[f32;3]))->[i32;4] {
    let mut b=[i32::MAX,i32::MAX,i32::MIN,i32::MIN];
    for k in 0..8 {
        let p:[f32;3]=std::array::from_fn(|i|c[i]+if k&(1<<i)==0 {-r[i]}else{r[i]});
        let v=|j:usize|m[3][j]+(0..3).map(|i|m[i][j]*p[i]).sum::<f32>();
        let w=v(3);
        if w<=0. {return [0,0,2560,1440];}
        for (i,x) in [(0,1280.*(1.+v(0)/w)),(1,720.*(1.-v(1)/w))] {
            b[i]=b[i].min(x.floor() as i32);
            b[i+2]=b[i+2].max(x.ceil() as i32);
        }
    }
    b
}
impl LayerSet {
    /// (tie, source piece) of every tie, also of those whose faces a layer has replaced.
    pub(in crate::viewer) fn tie_pieces(&self)->&[(usize,usize)] {&self.resident.ties}
    /// The source piece of every placement: (piece, (layer, slot)).
    pub(in crate::viewer) fn piece_slots(&self)->impl Iterator<Item=(usize,(usize,usize))>+'_ {
        self.layers.iter().enumerate().flat_map(|(i,b)|b.inventory.placements.iter().enumerate().filter_map(move|(j,key)|Some((key.as_ref()?.2,(i,j)))))
    }
    /// The packet has a copy of this placement.
    pub(in crate::viewer) fn has_copy(&self,layer:usize,slot:usize,known:&HashMap<String,HashMap<(usize,usize,usize),usize>>)->bool {
        self.layers.get(layer).is_some_and(|b|b.inventory.placements.get(slot).copied().flatten().is_some_and(|k|known.get(&b.inventory.asset).is_some_and(|m|m.contains_key(&k))))
    }
    pub(in crate::viewer) fn far_slot(&self,layer:usize,run:usize)->Option<usize> {
        Some(self.layers.get(layer)?.runs.get(run)?.tier?.3 as usize)
    }
    pub(in crate::viewer) fn route(&self,s:&Scene,p:&mut Packet,r:&scene_winner::Renderer,q:&wgpu::Queue,recess:&[(usize,u32)]) {
        self.route_static(s,p,r,q,recess);
        p.follow_ties(self,s,r,q);
        p.leave_elsewhere(self,s,r,q);
    }
    pub(in crate::viewer) fn route_static(&self,s:&Scene,p:&mut Packet,r:&scene_winner::Renderer,q:&wgpu::Queue,recess:&[(usize,u32)]) {
        let identity=std::ptr::from_ref(self) as usize;
        if p.scene==Some(identity) {return;}
        self.make_routes(identity,s,p,r,q,recess);
        for (batch,routes) in self.layers.iter().zip(&p.routes) {
            batch.prepare_residual(routes);
        }
    }
    fn make_routes(&self,identity:usize,s:&Scene,p:&mut Packet,r:&scene_winner::Renderer,q:&wgpu::Queue,recess:&[(usize,u32)]) {
        p.scene=Some(identity);
        p.forget_copies();
        for switched in p.switches.drain(..).filter(|s|s.active) {p.hidden.extend(switched.ids);}
        p.active_layers.clear();
        let mut hide=HashSet::new();
        self.resident.route(s,p,&mut hide);
        let mut bases=HashMap::new();
        let mut base=p.page_count;
        for name in &p.order {
            let Some(b)=self.layers.iter().find(|b|&b.inventory.asset==name) else {break};
            for (mat,&info) in b.inventory.materials.iter().enumerate(){
                p.materials.insert((name.clone(),mat),info);
                if coverage::logging(){
                    let (flags,row,hash,page)=info;
                    eprintln!("GF_MAT asset={name} material={mat} slot={} flags={flags} glow={} local_rgb={hash:08x} host_row={row} page={page:08x}",base+mat,flags&4!=0);
                }
            }
            bases.insert(name,base);
            base+=b.inventory.count;
        }
        p.close(self,s,&bases,r,q);
        // The support of an inset may belong to a different layer. Compare
        // actual world bounds, not membership of the layer containing its rim.
        let insets:Vec<_>=recess.iter().filter_map(|&(layer,id)|{
            let b=self.layers.get(layer)?;
            let (_,part,_)=b.inventory.placements.get(id as usize).copied().flatten()?;
            if !b.inventory.lens[part]{return None;}
            b.boxes.get(id as usize).copied()
        }).collect();
        let shells=std::env::var("RAC_GF_SHELLS").unwrap_or_default();
        let new_bodies=crate::devtune::f32("new_bodies",1.)>0.5;
        // A picture that lies on the ground (a trodden path) is no shell: the older pass drew it with the disc's blurred picture.
        let ground=crate::devtune::f32("ground_pictures",1.)>0.5;
        let mut redone_n=[0usize;2];
        let mut made:HashMap<usize,(usize,usize,usize)>=HashMap::new();
        let routes=self.layers.iter().enumerate().map(|(i,b)|{
            let inv=&b.inventory;
            let ids=p.layers.get(&inv.asset);
            let mut out=vec!["layer-source";inv.placements.len()];
            let mut reasons=BTreeMap::new();
            for (j,place) in inv.placements.iter().enumerate(){
                let Some(key)=place else{continue};
                let Some(&id)=ids.and_then(|m|m.get(key)) else{continue};
                if p.replaced.contains_key(&id){out[j]="";continue;}
                let span=&p.batches[p.batch[id]];
                let complete=bases.get(&inv.asset).is_some_and(|&offset|
                    b.parts[key.1].spans.iter().all(|(mat,_)|span.pages.contains(&(offset+mat))) ||
                        new_bodies && {
                            let ok=inv.places.get(j).is_some_and(|place|redone::covered(&inv.spans[key.1],&|mat|!span.pages.contains(&(offset+mat)),&p.skins[p.batch[id]],&p.rows[id],place));
                            redone_n[usize::from(ok)]+=1;
                            if ok {made.entry(p.batch[id]).or_insert((i,key.1,offset));}
                            ok
                        });
                let lies=|j:usize|ground && b.boxes.get(j).is_some_and(|x|x.1[2]<0.16 && x.1[0]>0.7 && x.1[1]>0.7);
                let mixed=||{
                    if shells=="all"{return true;}
                    let spans=&b.parts[key.1].spans;
                    let local=spans.iter().filter(|(m,_)|inv.pages[*m]==u32::MAX).count();
                    if local==0 || (local==1 && shells=="one-local") ||
                        (local>1 && shells=="multi-local"){return false;}
                    spans.iter().filter(|(m,_)|inv.materials[*m].0&8!=0).count()>1
                };
                let why=if recess.contains(&(i,j as u32)) {"recess"}
                    else if !complete {"layer-material"}
                    else if inv.lens[key.1] && shells!="packet" {"lens-order"}
                    else if span.masked && span.solid && shells!="packet" && !lies(j) && mixed() {"mixed-shell"} else {""};
                if !why.is_empty(){hide.insert(id as u32);}
                out[j]=why;
                *reasons.entry(why).or_insert(0usize)+=1;
            }
            for (run_id,run) in b.runs.iter().enumerate() {
                if let Some((_,far,part,slot))=run.tier {
                    let range=run.start as usize..run.end as usize;
                    let why=out[range.clone()].iter().find(|why|!why.is_empty()).copied().unwrap_or("");
                    // Near alpha stays in the fast rasterizer. Far assemblies
                    // can replace a collection of opaque and masked spans with a
                    // different silhouette. Follow the actual source group switch
                    // rather than paying for its full near geometry every frame.
                    if why.is_empty() && shells!="packet" {
                        let group:Vec<_>=range.clone().filter_map(|j|{
                            let key=inv.placements[j]?;
                            let &id=ids?.get(&key)?;
                            Some(id)
                        }).collect();
                        // A far shell may belong to a different material family.
                        // Preserve registered rock LODs and solid assemblies whose
                        // substitute would turn opaque walls into sparse cutouts.
                        let complete=!group.is_empty() && group.len()==range.len()
                            && group.iter().all(|id|!p.replaced.contains_key(id));
                        let geometry=group.iter().all(|id|p.batches[p.batch[*id]].geological);
                        let lost_solid=!p.sparse_alpha.is_empty() && group.iter().all(|id|{
                            let span=&p.batches[p.batch[*id]];
                            span.solid && !span.masked
                        }) && b.parts[part].spans.iter().any(|(m,_)|
                            p.keys.get(&inv.pages[*m]).is_some_and(|s|p.sparse_alpha.contains(s)));
                        if complete && (geometry || lost_solid) {
                            out[slot as usize]="";
                            continue;
                        }
                        let layered=group.iter().any(|&id|{
                            let span=&p.batches[p.batch[id]];
                            span.solid && span.masked
                        });
                        let alpha=inv.surface_alpha[run.mesh] || inv.surface_alpha[part];
                        if !group.is_empty() {
                            out[slot as usize]=if layered || alpha {"far-silhouette"} else {"far-original"};
                            // The identity-space alternate uses original PAL texture keys.
                            // Accept the entire assembly only with all pages resident.
                            let native:Option<Vec<_>>=b.parts[part].spans.iter().map(|(material,ix)|{
                                let key=inv.pages[*material];
                                let slot=*p.keys.get(&key)?;
                                (slot<2048 && !ix.is_empty()).then_some((ix.clone(),slot as u32))
                            }).collect();
                            let (mid,half)=b.boxes[slot as usize];
                            let paired=insets.iter().any(|(c,r)|
                                (0..3).all(|j|(mid[j]-c[j]).abs() <= half[j]+r[j]+0.002));
                            let native=if paired {None}else{native};
                            if native.as_ref().is_some_and(|spans|!spans.is_empty()) {
                                out[slot as usize]="native-far";
                            }
                            p.switches.push(coverage::Alternate{
                                layer:i,run:run_id,native,
                                center:run.center,radius:run.radius,far,active:false,held:0,
                                ids:group.into_iter().map(|id|p.replaced.get(&id).copied().unwrap_or(id) as u32).collect()
                            });
                            continue;
                        }
                    }
                    out[slot as usize]=why;
                    if !why.is_empty() {
                        for j in range {
                            if !out[j].is_empty(){continue;}
                            if let Some(key)=inv.placements[j] && let Some(&id)=ids.and_then(|m|m.get(&key)) {
                                hide.insert(p.replaced.get(&id).copied().unwrap_or(id) as u32);
                                out[j]=why;
                            }
                        }
                    }
                }
            }
            if coverage::logging(){eprintln!("GF_LAYER {} total={} routes={reasons:?}",inv.asset,inv.placements.len());}
            p.active_layers.push(out.iter().any(|s|!s.is_empty() && *s!="native-far"));
            out
        }).collect();
        p.routes=routes;
        let shut=made.iter().map(|(&k,&(i,part,offset))|{
            let (b,cut)=(&self.layers[i],p.cut_pages(k));
            let open=|q:&usize|q.checked_sub(offset).and_then(|m|b.inventory.open.get(m)).copied();
            eprintln!("winner: body {k} made anew: cut out of its pictures {:?}; the older body's (page, cut out) {:?}; vertex colours {:?}",cut.map(|c|c.iter().map(|q|(*q,open(q))).collect::<Vec<_>>()),
                b.parts[part].spans.iter().map(|(m,_)|(offset+m,b.inventory.pages[*m],b.inventory.open[*m])).collect::<Vec<_>>(),p.skins[k].tint);
            (k,cut.is_some_and(|c|p.skins[k].whole || c.iter().all(|q|open(q).is_some_and(|x|x<0.002))))
        }).collect();
        p.shut(&shut,r,q);
        if redone_n!=[0;2] {eprintln!("winner: bodies with other materials than their layer: {} made anew (drawn), {} with a part lost (the layer draws them)",redone_n[1],redone_n[0]);}
        if coverage::enabled(){
            for &id in p.hidden.difference(&hide){r.set_fixture_visible(q,id,true);}
            for &id in hide.difference(&p.hidden){r.set_fixture_visible(q,id,false);}
            p.hidden=hide;
        }
    }
    /// Submit only the distant source groups that the current view selects.
    /// The mesh is already in world space. Keep the original material order.
    pub(in crate::viewer) fn distant(&self,p:&Packet,r:&mut scene_winner::Distant,m:[[f32;4];4],eye:[f32;3]){
        let level=crate::viewer::vegfx::want();
        let ps=planes(m);
        let mut pending=Vec::new();
        let mut prev=None;
        for g in &p.switches{
            if !g.active {continue;}
            let Some(spans)=&g.native else{continue};
            let b=&self.layers[g.layer];
            let run=&b.runs[g.run];
            let Some((_,_,_,slot))=run.tier else{continue};
            if level<run.low || level>run.high || ps.iter().any(|plane|super::distance(plane,run.center)< -run.radius)
                || super::norm(std::array::from_fn(|i|run.center[i]-eye[i]))>run.distance+run.radius
                || super::outside(&ps,b.boxes[slot as usize]) {continue;}
            if let Some(layer)=prev && layer!=g.layer {
                let prior:&super::Batch5=&self.layers[layer];
                prior.geometry.submit(r,std::mem::take(&mut pending));
            }
            prev=Some(g.layer);
            pending.extend(spans.iter().cloned());
        }
        if let Some(layer)=prev {
            let b=&self.layers[layer];
            b.geometry.submit(r,pending);
        }
    }

    pub(in crate::viewer::gpu) fn residual(&self,pass:&mut wgpu::RenderPass<'_>,pipe:&wgpu::RenderPipeline,
        depth:Option<&wgpu::RenderPipeline>,shells:Option<&crate::viewer::worldz::Shell>,cards:Option<&CardPipes>,m:[[f32;4];4],eye:[f32;3],packet:&Packet,log:&mut Option<Ledger>) {
        let ps=planes(m);
        let level=crate::viewer::vegfx::want();
        let draw=coverage::enabled();
        let mut pending=Vec::new();
        for (i,b) in self.layers.iter().enumerate() {
            if log.is_none() && packet.active_layers.get(i)==Some(&false){continue;}
            let mut list=Vec::new();
            let owners=if log.is_none(){packet.routes.get(i).map(Vec::as_slice)}else{None};
            for cmd in b.visible_for(&ps,eye,level,owners) {
                for id in cmd.instances {
                    let j=id as usize;
                    let reason=packet.routes.get(i).and_then(|v|v.get(j)).copied().unwrap_or("unknown");
                    if reason=="native-far" {
                        if let Some(l)=log {l.claim("native-far",1);}
                        continue;
                    }
                    if reason.is_empty() {
                        if let Some(l)=log {l.claim("packet",1);}
                        continue;
                    }
                    if draw {
                        append(&mut list,cmd.material,&cmd.indices,id..id+1);
                        if let Some(l)=log {
                            l.residual(reason,1);
                            if reason!="layer-source" && let Some((source,mesh,piece))=b.inventory.placements[j]{
                                eprintln!("GF_HANDOFF field={} asset={} mesh={mesh} source={source} piece={piece} material={} reason={reason}",l.field,b.inventory.asset,cmd.material);
                            }
                        }
                    } else if let Some(l)=log {
                        if reason!="recess" {
                            let mesh=b.inventory.placements[j].map(|a|a.1).or_else(||
                                b.runs.iter().find(|r|r.tier.is_some_and(|v|v.3==id)).map(|r|r.mesh))
                                .unwrap_or(usize::MAX);
                            l.missing(reason,mesh,cmd.material,b.inventory.pages[cmd.material],bounds(m,b.boxes[j]));
                        } else {l.claim("recess",1);}
                    }
                }
            }
            if draw && !list.is_empty(){pending.push((i,b,list));}
        }
        // Depth and colour consume one immutable list. Fully occluded fragments
        // never need to execute the forward lighting shader.
        let marked=shells.is_some_and(|s|shell::draw(pass,s,packet,&pending,log.is_some()));
        if !marked && !pending.is_empty(){
            if let Some(z)=depth{
                pass.set_pipeline(z);
                for (_,b,list) in &pending {b.issue(pass,list,None,false);}
            }
            pass.set_pipeline(pipe);
            for (_,b,list) in &pending {b.issue(pass,list,None,false);}
        }
        if let Some(c)=cards {
            for b in &self.layers {
                if draw {b.cards.draw(pass,&c.colour);}
                if let Some(l)=log {l.residual("cards",b.cards.list.len());}
            }
        }
    }
}
