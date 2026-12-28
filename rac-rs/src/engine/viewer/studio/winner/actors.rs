//! Bind each immutable vertex stream to one live, opaque slot. Empty spans
//! become degenerate triangles at the origin. Never render a reference pose.
use super::{backend,load};
use std::path::Path;
use crate::viewer::{Scene,studio::snapshot::Live};
mod joints;
mod uploads;
pub(super) use uploads::{Times, Uploads};

struct Span {
    instance:u32,id:u64,first:usize,len:usize,flags:u32,part:u32,slot:Option<usize>,reported:bool,
}
pub(super) struct Cast {
    pub(super) crowd:Option<super::crowd::Crowd>,
    uploads:Uploads,
    policy:super::policy::Policy,
    handed:super::handed::Handed, // [P88 HELMET]
    spans:Vec<Span>,rows:Vec<[f32;20]>, enabled:u32, costume:(u64,u32),
}
impl Cast {
    pub(super) fn empty()->Self{
        Self {uploads:Default::default(),policy:Default::default(),handed:Default::default(),spans:Vec::new(),rows:Vec::new(),enabled:0,costume:(0,0),crowd:None}
    }
    pub(super) fn load(d:&wgpu::Device,dir:&Path,rig:&Path,g:&mut backend::Data,mut lines:std::str::Lines<'_>)->Option<Self>{
        let enabled=crate::devtune::f32("winner_actors",0.) as u32;
        if enabled==0 {return None;}
        let mut data=backend::Data::new();
        for name in ["skin_count","skin","skin_indices","skin_pages","skin_bank0","skin_bank1","skin_bank2"]{
            let (key,stamp)=lines.next()?.split_once('\t')?;
            let v=load(dir,dir,name,128<<20)?;
            if name!=key || crc32fast::hash(&v)!=u32::from_str_radix(stamp,16).ok()? {return None;}
            data.insert(name.into(),v);
        }
        let c:&[u32]=bytemuck::try_cast_slice(&data["skin_count"]).ok()?;
        let h:&[u32]=bytemuck::try_cast_slice(&g["counts"]).ok()?;
        if c.len()!=7 || c[2]==0 || c[2]>8192 || c[6].checked_add(h[7])?>2048 ||
            c[0] as usize*64!=data["skin"].len() || c[1] as usize*12!=data["skin_indices"].len() ||
            c[6] as usize*32!=data["skin_pages"].len() ||
            data["skin"].len()>d.limits().max_storage_buffer_binding_size as usize {return None;}
        for (i,w) in [128usize,512,1280].into_iter().enumerate(){
            let bytes=(0..8).map(|k|(w>>k).pow(2)*4).sum::<usize>();
            if c[3+i].checked_add(h[3+i])?>d.limits().max_texture_array_layers ||
                data.get(&format!("skin_bank{i}"))?.len()!=bytes*c[3+i] as usize {return None;}
        }
        for page in data["skin_pages"].chunks_exact(32) {
            let bank=f32::from_le_bytes(page[..4].try_into().ok()?);
            if !matches!(bank,0.0|1.0|2.0) {
                static WARN:std::sync::Once=std::sync::Once::new();
                WARN.call_once(||eprintln!("winner: invalid skin bank, retaining host actors"));
                return None;
            }
        }
        super::packet::check_pages(&data["skin_pages"],h,c)?;
        let t=super::packet::text(&dir.join("palettes.tsv"),2<<20)?;
        let mut row=lines.next()?;
        if row.starts_with("joints\t"){row=lines.next()?;}
        let (key,stamp)=row.split_once('\t')?;
        if key!="palettes" || crc32fast::hash(t.as_bytes())!=u32::from_str_radix(stamp,16).ok()? {return None;}
        let mut spans=Vec::new();
        let mut next=0;
        for l in t.lines().skip(1) {
            let v:Vec<_>=l.split('\t').collect();
            if v.len()<9 {return None;}
            let first=v[6].parse::<usize>().ok()?;
            let len=v[8].parse::<usize>().ok()?;
            if first!=next || len==0 || len>256 {return None;}
            spans.push(Span{id:u64::from_str_radix(v[1],16).ok()?,instance:u32::from_str_radix(v[2],16).ok()?,
                part:v[4].parse().ok()?,flags:v[5].parse().ok()?,first,len,slot:None,reported:false});
            next+=len;
        }
        if next!=c[2] as usize {return None;}
        let info=super::packet::text(rig,4096)?;
        let (id,crc)=info.trim().split_once('\t')?;
        let costume=(u64::from_str_radix(id,16).ok()?,u32::from_str_radix(crc,16).ok()?);
        g.append(&mut data);
        Some(Self {uploads:Default::default(),policy:Default::default(),handed:Default::default(),spans,enabled,costume,crowd:None,rows:vec![[0.;20];next]})
    }
    /// Optional pack-local relocation of a verified bind mesh. Never accept a donor
    /// with a different recipient page layout, or overwrite an original palette.
    pub(super) fn supplement(d:&wgpu::Device,level:usize,g:&mut backend::Data)->Option<Self>{
        let root=std::env::var_os("RAC_STUDIO_RESPONSE")?;
        let dir=Path::new(&root).join(format!("{level:02}/rig"));
        let meta=std::fs::read_to_string(dir.join("rig.tsv")).ok()?;
        let mut lines=meta.lines();
        let stamps=lines.next()?.split_whitespace().map(|s|u32::from_str_radix(s,16)).collect::<Result<Vec<_>,_>>().ok()?;
        let flags=load(&dir,&dir,"flags",8192)?;
        let rig=dir.join("costume.rig");
        if stamps!=[crc32fast::hash(&g["counts"]),crc32fast::hash(&g["pages"]),crc32fast::hash(&flags),
            crc32fast::hash(&crate::slim::read(&rig).ok()?)] {return None;}
        let h:&[u32]=bytemuck::try_cast_slice(&g["counts"]).ok()?;
        let start=192+4*h[7] as usize;
        let mut src=backend::Data::new();
        src.insert("counts".into(),g["counts"].clone());
        let cast=Self::load(d,&dir,&rig,&mut src,lines)?;
        if flags.len()!=src["skin_pages"].len()/8 {return None;}
        g.get_mut("style")?.get_mut(start..start+flags.len())?.copy_from_slice(&flags);
        g.append(&mut src);
        eprintln!("winner: verified live rig supplement for room {level}");
        Some(cast)
    }
    fn clear(&mut self){
        self.policy.clear();
        self.handed.clear();
        if let Some(c)=&mut self.crowd{c.clear();}
        self.rows.fill([0.;20]);
        for s in &mut self.spans {s.slot=None;}
    }
    fn place(&mut self,mut a:Live<'_>,q:&crate::viewer::GatedQueue,r:&mut backend::Renderer,scroll:Option<[f32;2]>){
        self.handed.note(&a,self.crowd.as_ref().and_then(|c|c.pivot)); // [P88 HELMET]
        // Do not let a signed span suppress a display before its entire live
        // draw, including the current secondary coordinates, is resident.
        if self.policy.native_picture(&a) {return;}
        if super::crowd::picture_key(a.id).is_some() {
            if let Some(c)=&mut self.crowd {
                c.picture(&a,r,q,&mut self.rows,scroll.unwrap_or_default());
            }
            return;
        }
        if self.policy.retain(&a,scroll.is_some()){return;}
        if a.costume_crc!=0 && self.policy.raw { a.tint=a.raw_tint.map(|x|x&0xffffff); }
        let key=if a.costume_crc!=0 && a.costume_crc==self.costume.1 {self.costume.0}else{a.id};
        let split=self.policy.split(&a);
        if !split && a.alpha==128 && !a.additive && !a.stretched && !super::super::approved(a.id) &&
            (a.costume_crc==0 || a.costume_crc==self.costume.1) &&
            let Some(s)=self.spans.iter_mut().find(|s|s.instance==a.record && s.id==key && s.part==a.part && s.flags&self.enabled!=0) {
            if s.slot.is_none() && world_rows(&a,&mut self.rows[s.first..s.first+s.len]){
                s.slot=Some(a.slot);
                if !s.reported && crate::devtune::f32("winner_report",0.)>0.5{
                    s.reported=true;
                    eprintln!("winner signed: slot={} record={:x} class={:x} part={} mesh={key:016x} first={} count={} flags={}",a.slot,a.record,a.class_id,a.part,s.first,s.len,s.flags);
                }
                return;
            }
        }
        if let Some(c)=&mut self.crowd{
            if a.alpha==128 && !a.additive {c.place(&a,r,q,&mut self.rows);}
            else if !c.fade(&a,r,q,&mut self.rows) {c.blend(&a,r,q);}
        }
    }
    /// Another picture of page `key`: what was decided by its cover is decided again when the class is another one. Pages no answer
    /// depends on, and most animated ones (their bodies stay with the old draw), end at the first test.
    pub(super) fn repainted(&mut self,key:u32,image:&rac_formats::level::Texture){
        if self.check_cover(key) {self.apply_cover(key,super::crowd::veil::cover_of(image));}
    }
    pub(super) fn check_cover(&self,key:u32)->bool{
        super::crowd::veil::fresh() && (self.policy.uses(key) || self.crowd.as_ref().is_some_and(|c|c.uses(key)))
    }
    pub(super) fn apply_cover(&mut self,key:u32,now:super::crowd::veil::Cover){
        self.policy.forget(key,now);
        if let Some(c)=&mut self.crowd {c.forget(key,now);}
    }
    pub(super) fn covered(&self,slot:usize)->bool {self.spans.iter().any(|s|s.slot==Some(slot)) || self.crowd.as_ref().is_some_and(|c|c.covered(slot))}
    pub(super) fn upload(&mut self,q:&wgpu::Queue,r:&mut backend::Renderer,scene:&Scene) {
        self.uploads.begin();
        let times=self.uploads.times;
        let filter=times.span("cast_filter");
        for s in &mut self.spans {
            if s.slot.is_some_and(|slot|!scene.winner_slot(slot)) {
                s.slot=None;
                self.rows[s.first..s.first+s.len].fill([0.;20]);
            }
        }
        drop(filter);
        self.policy.report();
        if let Some(c)=&mut self.crowd{
            if self.uploads.sparse {
                let _joints=times.span("cast_joints");
                c.clear_vacated(&mut self.rows);
            }
            let prior=c.prior_skin(r);
            c.upload(q,r,scene,&mut self.uploads);
            if let Some(end)=prior {
                let buffer=r.joints.clone();
                c.skip_hidden(q,r,end,|first,len|self.uploads.joints.previous(buffer.as_ref(),&self.rows,first,len));
            }
        }
        // [P88 HELMET] What was handed back must be drawn by the old draw.
        let mut handed=std::mem::take(&mut self.handed);
        handed.check(scene,|s|self.covered(s) || self.crowd.as_ref().is_some_and(|c|c.blended(s)));
        self.handed=handed;
        self.uploads.joints.upload(q,r,&self.rows,self.uploads.sparse,times);
    }
}
impl super::Stage {
    pub(in crate::viewer) fn reset_scene_keys(&mut self){
        if let Some(c)=&mut self.actors {
            c.clear();
            c.policy.reset_keys();
            if let Some(live)=&mut c.crowd {live.reset_keys(&mut c.rows);}
        }
    }
    pub(in crate::viewer) fn has_cast(&self)->bool {self.actors.is_some()}
    pub(in crate::viewer) fn clear_cast(&mut self)->bool{
        if let Some(c)=&mut self.actors {c.clear();true}else{false}
    }
    pub(in crate::viewer) fn pose(&mut self,a:Live<'_>,q:&crate::viewer::GatedQueue,scroll:Option<[f32;2]>){if let Some(c)=&mut self.actors {c.place(a,q,&mut self.renderer,scroll);}}
    pub(in crate::viewer) fn animated_frame(&mut self,key:u32){
        if let Some(c)=&mut self.actors {c.policy.changed(key);}
    }
    // The host shades against this very same current-frame anchor (metal[14]).
    pub(in crate::viewer) fn surface_anchor(&mut self,anchor:[f32;4],eye:[f32;3],trace:Option<&crate::viewer::studio::trace::Trace>){
        self.primary_frame=None;
        let near = match trace.and_then(|t| t.scenery.as_ref()) {
            Some(super::Scenery::Query(Some(r))) if crate::devtune::f32("primary_span",0.)>=1.5 => {
                // Hold this frame's published room until the jittered camera is known.
                self.primary_frame=Some((r.clone(),self.shown==0));
                [0.;2]
            }
            Some(super::Scenery::Query(Some(r))) => r.words(eye, self.shown == 0),
            _ => [0.; 2],
        };
        self.renderer.set_primary_near(near);
        if let Some(live)=self.actors.as_mut().and_then(|c|c.crowd.as_mut()){
            live.pivot=Some([anchor[0],anchor[1],anchor[2]]);
            live.boxes.clear();
            if let Some(t)=trace {t.caster_boxes(&mut live.boxes);}
        }
    }
    pub(in crate::viewer::studio) fn configure_materials(&mut self,level:usize,data:&[u8]){
        if let Some(c)=&mut self.actors {c.policy.configure(level,data);
            c.handed.level=level;
            if let Some(live)=&mut c.crowd {live.configure_surface(level,data);}
        }
    }
}

pub(super) fn world_rows(a:&Live<'_>,rows:&mut [[f32;20]])->bool{
        let rigid=[[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.]];
        let pose=a.pose.unwrap_or(&rigid);
        if pose.len()!=rows.len() || !a.scale.is_finite() || (!(0.0001..=64.).contains(&a.scale) && !super::admission::rigid_scale(a)){return false;}
        let warp=a.warp.unwrap_or([1.;3]);
        let mut k=0;
        let basis=a.axes.map(|v|{
            let scale=warp[k]*a.scale/v.iter().map(|x|x*x).sum::<f32>().sqrt().max(0.001);
            k+=1;
            v.map(|x|x*scale)
        });
        // Pose.pivot (skin.wgsl): what the bind normals are multiplied with; 0 = as they are.
        let normal=a.warp.map_or([0.;3],|w|{let low=w[0].min(w[1]).min(w[2]);w.map(|s|(low/s)*(low/s))});

        for (out,m) in rows.iter_mut().zip(pose){
            for r in 0..3 {
                for k in 0..4 {
                    out[4*r+k]=basis[0][r]*m[k]+basis[1][r]*m[4+k]+basis[2][r]*m[8+k];
                }
                out[4*r+3]+=a.origin[r];
            }
            out[12..15].copy_from_slice(&normal);
        }
        if rows.iter().flatten().all(|x|x.is_finite() && x.abs()<1e5){true}else{rows.fill([0.;20]);false}
    }
