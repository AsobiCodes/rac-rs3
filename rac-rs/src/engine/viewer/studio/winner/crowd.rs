//! Live bind meshes appended to the same visibility draw as the primary cast.
//! A slot is retired from the original pass only after a full successful upload.
use super::{backend,actors::world_rows};
use crate::viewer::metalfx;
use crate::viewer::{Scene,studio::snapshot::Live};
use std::collections::{HashMap,HashSet};
use rac_formats::{level::Texture,mobies::MobyClass};
use std::sync::{Arc,Weak};
const EXTRA_V:usize=1048576; // [P85] a suit of 228,000 + 360,000 of detailed bodies + weapon and arms
const EXTRA_I:usize=3145728;
/// Joint rows for live bodies. A body without room is drawn by the old draw, which lights it otherwise: with 8192 rows
/// hundreds of bodies of a full map changed between two looks when the camera turned. RAC_TUNE cast_joints: another number.
fn joint_room()->usize {
    static N:std::sync::OnceLock<usize>=std::sync::OnceLock::new();
    *N.get_or_init(||(crate::devtune::f32("cast_joints",32768.) as usize).clamp(8192,32768))
}
// Images (including ordered effects) are much larger than finish descriptors.
// Leave the next pivot at the very end of the descriptor pool, never in bank1.
const CAST_LAYERS:u32=192;
const PAGE_LIMIT:u32=2048;

// Only reuse a bind stream for the same immutable class allocation,
// costume, visual identity, part, skin mode and palette layout.
type Signature=(u64,u32,u32,usize,bool,bool);
// The lit packet and its emissive tail may use the same atlas. Only the
// authored tail carries the independent picture. PAL sources, not slot numbers.
pub(super) fn picture_key(id:u64)->Option<u32>{
    match id {
        0x3e24_dfb9_ae5a_2248=>Some(0x10021),
        0x589e_152f_659f_738d=>Some(0x1002f),
        0xe38c_2629_5d0e_7905=>Some(0x1009c),
        _=>None,
    }
}
#[derive(Clone,Copy)]
struct Picture { key:u32, min:[f32;2], size:[f32;2], page:u32 }
impl Picture {
    fn check(a:&Live<'_>,key:u32)->Option<Self>{
        let c=a.class;
        if a.alpha!=128 || a.additive || a.stretched || a.part!=0 || a.costume_crc!=0 ||
            !c.flat.is_empty() || !c.mesh.colours.is_empty() || a.tint.is_none(){return None;}
        let mut min=[f32::INFINITY;2];let mut max=[f32::NEG_INFINITY;2];
        for &(material,face) in &c.mesh.faces {
            if material&rac_formats::mobies::KEY_MASK!=material || !a.textures.contains_key(&material){return None;}
            let n=face.iter().filter(|&&i|i as usize>=c.colour_start).count();
            if n==0 {continue;}
            if n!=3 || material!=key{return None;}
            for i in face {
                let uv=c.mesh.uvs.get(i as usize)?;
                for j in 0..2 {
                    if !uv[j].is_finite(){return None;}
                    min[j]=min[j].min(uv[j]);max[j]=max[j].max(uv[j]);
                }
            }
        }
        if !min.iter().all(|x|x.is_finite()){return None;}
        let size=[(max[0]-min[0]).max(0.0001),(max[1]-min[1]).max(0.0001)];
        let pic=Self{key,min,size,page:0};
        for &(m,face) in &c.mesh.faces {
            if m==key && face[0] as usize>=c.colour_start {
                for i in face {pic.pack(c.mesh.uvs[i as usize])?;}
            }
        }
        Some(pic)
    }
    fn pack(&self,uv:[f32;2])->Option<f32>{
        backend::actor_picture_uv([(uv[0]-self.min[0])/self.size[0],(uv[1]-self.min[1])/self.size[1]])
    }
    fn update(&self,q:&crate::viewer::GatedQueue,r:&backend::Renderer,layer:u32,tint:u32,scroll:[f32;2]){
        let [red,green,blue,_]=tint.to_le_bytes();
        let [x,y,z]=[red,green,blue].map(|v|v as f32/128.);
        let l=layer as f32;let d=self.page+1;
        // The PAL atlas is also the emissive image. Its live GS replacement
        // uses the ordinary layer refresh. Drive the transform from the PAL
        // phase itself, so pause and discontinuous scrolls are exact.
        let data=[
            [1.,l,3.,-((d+1) as f32),x,y,z,0.],
            [1.,l,0.,0.,x*x,y*y,z*z,0.],
            [-1.,0.,0.,0.,0.,0.,0.,1.],
            [self.size[0],0.,self.min[0]+scroll[0],0.,0.,self.size[1],self.min[1]+scroll[1],0.]
        ];
        q.write_buffer(&r.pages,self.page as u64*32,bytemuck::cast_slice(&data));
    }
}
#[path="residency.rs"]
mod residency;
mod ids;
mod lists;
mod reserve_indices;
pub(super) use paged::halves;
mod mixed;
mod cover;
pub(crate) mod scan;
pub(super) mod veil;
mod apron;
mod paged; // [P85 BODY-MAT]
mod liquid;
mod coat;
mod known;
mod pack;
mod warm;
mod cold;
mod arrive;
mod prepare;
mod hidden;
mod resident;
mod incoming;
mod shelf;
#[path="../../gpu/plan64/body_install/winner.rs"]
pub(super) mod install;
struct Entry {
    /// Every packed face obtains a page from pack() before choosing the
    /// direct, batched or ordinary writer. Reusing the last signature reuses
    /// an already listed page. Contour interpolation and coat blades retain
    /// the source corner's word 3, as do cached copies, rebasing and tint.
    /// The private installer calls the same pack(). Thus used covers every
    /// raster index including hair, even when it is omitted from ray indices.
    used:Vec<u32>,seen:u32,
    /// Longer fur (coat.rs); none = the suit's own strands alone.
    worn:Option<coat::Worn>,furry:bool,
    split:Option<mixed::Materials>,
    /// What `split` was decided by (veil.rs); empty = a body that is never split.
    pages:cover::Pages,
    liquid:Option<liquid::Window>,
    /// Its class wears a liquid window (viewer/liquid.rs).
    wants:bool,
    start:u32,bind:resident::Resident,fresh:bool,
    /// Another one with every new `indices` (lists.rs).
    stamp:u64,
    picture:Option<Picture>,
    tint:Option<u32>,patches:Vec<TintRun>,
    mesh:Weak<MobyClass>,signature:Signature,indices:Vec<u32>,first:usize,len:usize,end:u32,
    /// Triangles (numbers in `indices`) that no ray sees: hair of figures and suits lies closer to the skin than a shadow ray starts.
    hair:Vec<u32>,
}
// Hardware skinning reads a 64-byte interleaved record. Preserve the
// immutable lanes, and coalesce successive tinted vertices into one write.
// Indices, material routes and the live palette are independent of colour.
#[derive(Clone)]
struct TintRun { offset:u32, len:u32 }
fn colour(t:Option<u32>)->f32 {
    t.map_or(0.,|v| {let [r,g,b,_]=v.to_le_bytes();backend::actor_tint([r,g,b])})
}
impl Entry {
    fn update_tint(&mut self,t:Option<u32>,r:&backend::Renderer,q:&crate::viewer::GatedQueue)->bool {
        if self.tint==t {return true;}
        if !self.patches.is_empty(){
            let Some(skin)=&r.skin else{return false;};
            let _span=crate::viewer::profile::span("cast_tint");
            let value=colour(t);
            for run in &self.patches {
                let range=run.offset as usize..(run.offset+run.len) as usize;
                let data=&mut self.bind[range];
                for vertex in data.iter_mut() {vertex[7]=value;}
                q.write_buffer(skin,u64::from(self.start+run.offset)*64,bytemuck::cast_slice(data));
            }
        }
        self.tint=t;
        true
    }
}
mod fade;
#[derive(Default)]
pub(super) struct Crowd {
    private:install::Reservations,
    hidden:hidden::Hidden,
    known:known::Cache,
    templates:prepare::Templates,
    overlap:prepare::Queue,
    has_ice:bool,shelf:shelf::Shelf,
    /// Points for live bodies, and the coats that were grown.
    room:usize,coats:coat::Coats,
    index_room:usize,
    index_counts:reserve_indices::Counts,
    faded:HashSet<usize>,reported_fade:bool,
    surface:Arc<surface::Registry>,
    pub(super) boxes:Vec<[f32;8]>,
    pub(super) pivot:Option<[f32;3]>,general:bool,base_v:u32,base_i:u32,base_j:usize,pub(super) first_page:u32,first_layer:u32,max_tex:u32,
    source_pages:HashMap<u32,u32>,rejected:HashSet<(usize,u64,&'static str)>,
    extra_descriptors:u32,page_slots:u32,equipment_end:u32,
    fault:Option<(u32,u32,u32,u32)>,report_pages:bool,
    layers:HashMap<u32,u32>,fx:HashMap<usize,u32>,slots:HashMap<usize,Entry>,pages:HashMap<(u32,u32),u32>,live:Vec<usize>,/** Joint rows of `live`. */live_joints:usize,
    /// Bodies of the last picture that have not come yet in this one, with their joint rows: nobody new takes their place.
    owed:HashMap<usize,usize>,owed_joints:usize,covered:HashSet<usize>,
    indices:Vec<u32>,last:Vec<usize>,dirty:bool,
    /// What the rays got last (`ray_indices` behind the room's own).
    rays:Vec<u32>,
    laid:Vec<lists::Laid>,stamps:u64,
    transparent:Vec<(usize,bool,Vec<[f32;12]>)>,blended:HashSet<usize>,
    /// A page of a body came or changed: windows that were not found are looked for again.
    new_page:std::cell::Cell<bool>,
}
#[path="live_surface.rs"]
mod surface;
impl Crowd {
    pub(super) fn configure_surface(&mut self,level:usize,data:&[u8]){
        self.known=Default::default();
        self.surface=Arc::new(surface::Registry::new(level,data));
    }
    pub fn reserve(d:&wgpu::Device,g:&mut backend::Data,source_pages:HashMap<u32,u32>)->Option<Self>{
        if crate::devtune::f32("winner_crowd",0.)<0.5{return None;}
        let h:&[u32]=bytemuck::cast_slice(&g["counts"]);
        let mut c=[0u32;7];
        if let Some(b)=g.get("skin_count"){c.copy_from_slice(bytemuck::cast_slice(b));}
        let (base_v,base_i,base_j)=(c[0],c[1]*3,c[2] as usize);
        let first_layer=h[4]+c[4];
        let first_page=h[7]+c[6];
        let general=crate::devtune::f32("winner_live_cast",1.)>0.5;
        let expanded=crate::devtune::f32("winner_cast_pages",0.)>0.5;
        let report_pages=expanded && crate::devtune::f32("winner_report",0.)>0.5;
        let limits=d.limits();
        let available=limits.max_texture_array_layers.saturating_sub(first_layer);
        let room=PAGE_LIMIT.saturating_sub(first_page);
        let legacy=96.min(available).min(room);
        let (max_tex,page_slots)=if expanded {(shelf::places().min(available),room)}else{(legacy,legacy)};
        let extra=coat::room();
        let bytes=(base_v as usize+extra)*64;
        let failure=if max_tex==0 {Some("no bank1 layers")}
            else if page_slots==0 {Some("no descriptors")}
            else if bytes>limits.max_storage_buffer_binding_size as usize {Some("vertex storage")}else{None};
        if let Some(reason)=failure {
            eprintln!("winner reserve: reason={reason} first_layer={first_layer} limit={} first_page={first_page} limit={PAGE_LIMIT} bytes={bytes} limit={}",limits.max_texture_array_layers,limits.max_storage_buffer_binding_size);
            return None;
        }
        // Keep the S06 tail and the old pivot when only the equipment switch is on.
        let equipment_end=if general && crate::devtune::f32("winner_equipment_pages",0.)>0.5 {
            (page_slots+8).min(room)
        }else{page_slots};
        if report_pages || (expanded && max_tex<CAST_LAYERS) {
            eprintln!("winner reserve: first_page={first_page} descriptors={page_slots} pivot={} first_layer={first_layer} layers={max_tex} requested={CAST_LAYERS}",u32::from(general));
        }
        let data=|name:&str|name.to_owned();
        if general && crate::devtune::f32("winner_fade",0.)>0.5 {
            g.insert(data("cast_fade"),Vec::new());
        }
        for i in 0..3{g.entry(format!("skin_bank{i}")).or_default();}
        g.entry(data("skin")).or_default().resize((base_v as usize+extra)*64,0);
        let index_room=reserve_indices::capacity(d,base_i);
        g.entry(data("skin_indices")).or_default().resize((base_i as usize+index_room)*4,0);
        g.entry(data("skin_pages")).or_default().resize((c[6]+equipment_end) as usize*32,0);
        g.entry(data("skin_bank1")).or_default().resize((c[4]+max_tex) as usize*1398080,0);
        c[0]+=extra as u32;c[1]+=(index_room/3) as u32;c[2]+=joint_room() as u32;c[4]+=max_tex;c[6]+=equipment_end;
        g.insert(data("skin_count"),bytemuck::cast_slice(&c).to_vec());
        let has_ice=g.get("pages")?.chunks_exact(32).any(|p|p[12..16]==(-80.0f32).to_le_bytes());
        Some(Self {private:install::Reservations::new(),hidden:Default::default(),known:Default::default(),templates:Default::default(),overlap:Default::default(),has_ice,shelf:Default::default(),room:extra,index_room,index_counts:Default::default(),coats:Default::default(),faded:Default::default(),reported_fade:false,surface:Default::default(),boxes:Vec::new(),pivot:None,general,page_slots,equipment_end,fault:None,report_pages,source_pages,rejected:HashSet::new(),base_v,base_i,base_j,first_page,first_layer,max_tex,
            extra_descriptors:0,layers:Default::default(),fx:Default::default(),slots:Default::default(),pages:Default::default(),live:Vec::new(),live_joints:0,owed:Default::default(),owed_joints:0,covered:Default::default(),
            indices:Vec::new(),last:Vec::new(),dirty:false,rays:Vec::new(),laid:Vec::new(),stamps:0,
            transparent:Vec::new(),blended:Default::default(),new_page:Default::default()})
    }
    pub(super) fn reset_keys(&mut self,rows:&mut Vec<[f32;20]>){
        self.clear();
        self.slots.clear();
        self.known=Default::default();
        self.layers.clear();
        self.fx.clear();
        self.pages.clear();
        self.forget_shelf();
        self.extra_descriptors=0;
        self.reset_reservations();
        self.fault=None;
        self.last.clear();
        self.laid.clear();
        self.indices.clear();
        self.rejected.clear();
        self.dirty=true;
        rows.truncate(self.base_j);
    }
    pub fn clear(&mut self){
        crate::portrait::reset();
        self.overlap.age();
        if self.private.armed {self.return_reservations();}
        self.owed.clear();self.owed_joints=0;
        let hold=crate::devtune::f32("cast_hold",1.)>0.5;
        for slot in self.live.drain(..) { if let Some(e)=self.slots.get_mut(&slot) {e.fresh=false;if hold {self.owed_joints+=e.len;self.owed.insert(slot,e.len);}} }
        self.live_joints=0;
        self.faded.clear();self.pivot=None;self.covered.clear();self.transparent.clear();self.blended.clear();
        self.next_round();}
    fn page(&mut self,key:u32,t:&Texture,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue)->Result<u32,&'static str>{
        self.material(key,t,r,q,None,0,false)
    }
    // A shell has several finishes on one relief map. Never overwrite the
    // descriptor for a different dye, or the actor/ordered texture flags.
    fn material(&mut self,key:u32,t:&Texture,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,
        style:Option<u32>,role:i32,holes:bool)->Result<u32,&'static str>{
        let result=if self.private.armed {
            let pair=style.is_some_and(crate::viewer::studio::body_page::tagged);
            let variant=if pair {style.unwrap()+1}else{style.map_or(0,|s|s+1)|(role.unsigned_abs()<<8)|(u32::from(holes)<<24)};
            if let Some(&v)=self.pages.get(&(key,variant)){
                self.ask(key);
                return Ok(v);
            }
            let needed=if pair && !self.layers.contains_key(&(key|paged::DATA)) {2}
                else {u32::from(!self.layers.contains_key(&key))};
            let limit=self.guard_layers();
            let result=self.install(key,t,r,q,style,role,holes);
            self.restore_layers(limit,needed,result.is_ok(),key);
            result
        }else{self.install(key,t,r,q,style,role,holes)};
        if result.is_err(){
            let index=self.pages.len() as u32+self.extra_descriptors;
            let layer=self.layers.get(&key).copied().unwrap_or_else(||self.next_layer());
            self.fault=Some((key,style.unwrap_or(u32::MAX),index,layer));
        }
        result
    }
    fn install(&mut self,key:u32,t:&Texture,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,
        style:Option<u32>,role:i32,holes:bool)->Result<u32,&'static str>{
        self.ask(key);
        if let Some(tag)=style.filter(|&s|crate::viewer::studio::body_page::tagged(s)) {return self.paged_material(key,tag,t,r,q);} // [P85 BODY-MAT]
        // Keep the private descriptor distinct even for a shared base layer.
        let variant=style.map_or(0,|s|s+1) | (role.unsigned_abs()<<8) | (u32::from(holes)<<24);
        if let Some(&v)=self.pages.get(&(key,variant)){return Ok(v);}
        let index=self.pages.len() as u32+self.extra_descriptors;
        let again=self.old_page(style==Some(39));
        let offset=if let Some(p)=again {
            p-self.first_page
        }else if index+u32::from(self.general)<self.page_slots {
            index
        }else if style==Some(39) && index+1<self.equipment_end {
            // The pivot at page_slots-1 is not in pages. Skip it even on the first spill.
            index+1
        }else{return Err("material descriptor capacity");};
        let page=self.first_page+offset;
        let done=self.dress(page,key,t,r,q,style,role,holes);
        // A record that was used before goes back when it was not taken; a new one was never counted.
        if done.is_err() && again.is_some() {self.give_page(page);}
        done?;
        self.pages.insert((key,variant),page);
        if self.report_pages {
            eprintln!("winner allocation: key={key:08x} variant={variant} page={page} layer={:?} finishes={} extra={} images={} fx={}",self.layers.get(&key),self.pages.len(),self.extra_descriptors,self.layers.len(),self.fx.len());
        }
        Ok(page)
    }
    /// Picture, flags and record of one page.
    fn dress(&mut self,page:u32,key:u32,t:&Texture,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,style:Option<u32>,role:i32,holes:bool)->Result<(),&'static str>{
        let _new_page = crate::viewer::framecsv::events::event("page", "material", page as usize);
        // Pages identify a finish. Bank layers identify local images. A
        // relief chart shared by ten finishes needs just one mip upload.
        let layer=if let Some(&v)=self.layers.get(&key){v}else{
            let layer=self.take_layer().ok_or("material layer capacity")?;
            let _span=crate::viewer::profile::span("page_mip");
            let _mip = crate::viewer::framecsv::events::event("page_mip", "layer", layer as usize);
            let done=match super::pages::early::take(key,false,t) {
                Some(v) if v.len()==1=>super::pages::upload_levels(q,&r.bank1,layer,&v[0]).ok_or("bank1 upload failed"),
                _=>Self::upload_layer(q,r,layer,t),
            };
            if let Err(why)=done {self.give_layer(layer);return Err(why);}
            self.layers.insert(key,layer);
            layer
        };
        let flags=Self::page_flags(t,style,role,holes).ok_or("actor page rejected")?;
        if !r.set_page_flags(page,flags){return Err(match style {
            None=>"page flags rejected",Some(1..=30)=>"subject page rejected",_=>"actor page rejected",
        });}
        let descriptor=self.descriptor(page,layer,key,t,style,role);
        q.write_buffer(&r.pages,page as u64*32,bytemuck::cast_slice(&descriptor));
        Ok(())
    }
    fn page_flags(t:&Texture,style:Option<u32>,role:i32,holes:bool)->Option<u32>{
        let bits=match style {
            None=>128,
            Some(0) if role== -126=>0x311080,
            Some(0) if role== -7=>0x801080,
            Some(0) if metalfx::active()=>{
                let flags=metalfx::texture_flag(Some(t));
                let kind=(flags>>metalfx::KIND_SHIFT)&3;
                let tag=if flags&metalfx::DRAW_FLAG!=0 {40+kind}else{0};
                0x1080 | (tag<<16)
            }
            Some(tag @ 1..=30)=>0x401080 | (tag<<16),
            Some(tag @ 0..=47)=>0x1080 | (tag<<16),
            _=>return None,
        };
        Some(bits | if holes {0x0400_0000}else{0})
    }
    fn descriptor(&self,page:u32,layer:u32,key:u32,t:&Texture,style:Option<u32>,role:i32)->[f32;8]{
        // Gain.w encodes -(absolute pivot index + 1), with the last
        // reserved page used exclusively for this frame's live wardrobe root.
        let ref_word=if matches!(style,Some(0|33)) {
            // The fraction: how far strong paint keeps its hue under a coloured light (surface_contract.rs).
            -((self.first_page+self.page_slots) as f32)-0.875*crate::devtune::f32("paint_hue",1.).clamp(0.,1.)
        }else if style==Some(46) {
            // A tail the game draws unlit in a bright or coloured word shows picture times word as light of its own (surface_contract.rs); the value is
            // its strength. The shader weighs it by the vertex' own word, so it follows a word that changes.
            crate::devtune::f32("tail_shine",1.25).max(0.)
        }else{0.};
        let role=if role== -5 || role== -7 || style==Some(46) {
            self.surface.encode(key,t,page,style.unwrap_or_default(),role)
        }else if role== -126 {
            // Reserve a fractional marker distinct from packed optical values.
            -126.4375
        }else{role as f32};
        [1f32,layer as f32,3.,role,1.,1.,1.,ref_word]
    }
    /// Has this picture no place yet? One of the room's own pages needs none.
    pub(super) fn wants(&self,key:u32,paged:bool)->bool {
        (!self.layers.contains_key(&key) && (paged || !self.source_pages.contains_key(&key))) || (paged && !self.layers.contains_key(&(key|paged::DATA)))
    }
    fn upload_layer(q:&crate::viewer::GatedQueue,r:&backend::Renderer,layer:u32,t:&Texture)->Result<(),&'static str>{
        super::pages::upload(q,&r.bank1,layer,t).ok_or_else(||{
            let (w,h)=(t.w as usize,t.h as usize);
            if w==0 || h==0 {"zero texture dimension"}
            else if w.checked_mul(h).is_none() {"texture dimensions overflow"}
            else if w*h!=t.rgba.len() {"texture pixel count"}
            else if layer>=r.bank1.depth_or_array_layers() {"bank1 layer out of range"}
            else {"bank1 upload failed"}
        })
    }
    fn insert(&mut self,a:&Live<'_>,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,rows:&mut Vec<[f32;20]>,mut picture:Option<Picture>)->Result<(),&'static str> {
        let _span=crate::viewer::profile::span("cast_insert");
        let c=a.class;
        let mesh=&c.mesh;
        let n=mesh.positions.len();
        let count=a.pose.map_or(1,|p|p.len());
        let suit=a.costume_crc!=0;
        let cover_span=crate::viewer::profile::span("cast_cover");
        let enabled=crate::devtune::f32("cast_known",1.)>0.5;
        let mut chart=self.known.chart(a,self.general,enabled)?;
        let known::Chart{figure,equipment,..}=chart;
        // Preserve the established path on standard launches, including
        // its UV decoder and untyped equipment pages.
        if !self.general && (suit || (!c.metal.is_empty() && (!equipment || a.part==0))) {return Err("live extension disabled");}
        if n<3 || mesh.faces.is_empty() || mesh.uvs.len()!=n || mesh.normals.len()!=n {return Err("mesh streams");}
        if !mesh.colours.is_empty() || !c.flat.is_empty(){return Err("vertex colour or flat faces");}
        if !c.skin.is_empty() && c.skin.len()!=n {return Err("skin length");}
        if count==0 || count>256 || (suit && a.pose.is_none()) {return Err("joint layout");}
        // What `allocate` would say at the end, asked before the work: on a full map hundreds of bodies were built anew in every picture for nothing.
        let owed=if self.owed.contains_key(&a.slot) {0}else{self.owed_joints};
        if self.live_joints+count+owed>joint_room() && crate::devtune::f32("cast_full_first",1.)>0.5 {return Err("joint capacity");}
        // Build validated slot-local data before assigning either GPU range.
        if self.live.contains(&a.slot){return Err("duplicate slot");}
        if mesh.faces.len()>EXTRA_I/3 {return Err("mesh index capacity");}
        if !enabled {chart.on_page=paged::has(mesh);}
        let on_page=chart.on_page;
        let fixture=super::policy::mixed_fixture(a.id);
        if let Some(pic)=picture.as_mut(){
            // Thrown away for its cover (veil.rs): the four pages it had are taken again.
            let had=self.slots.get(&a.slot).filter(|e|e.mesh.ptr_eq(&Weak::new()) && e.signature==signature(a)).and_then(|e|e.picture);
            if let Some(old)=had.filter(|p|p.key==pic.key) {pic.page=old.page;}
            else {
                if self.private.armed {self.guard_pages();}
                let index=self.pages.len() as u32+self.extra_descriptors;
                if index+4>=self.page_slots{return Err("picture descriptor capacity");}
                pic.page=self.first_page+index;
                if !r.set_picture_page(pic.page,pic.page+1){return Err("picture descriptor");}
                self.extra_descriptors+=4;
                // Allocate a normal layer for the local texture and all its mips.
                if let Err(why)=self.page(pic.key,&a.textures[&pic.key],r,q){
                    // Failed picture attempts must not consume four pages per redraw.
                    self.extra_descriptors-=4;
                    return Err(why);
                }
            }
        }
        let coat=self.coats.of(a);
        let cache=enabled && picture.is_none();
        let variant=known::Variant::new(a,coat.is_some());
        let warm=cache && count>1 && !suit && !figure && (equipment || on_page) && coat.is_none()
            && !fixture && crate::devtune::f32("cast_warm",0.)>0.5;
        let hit=if cache {self.known.get(a,&variant,warm)} else {None};
        let fast=crate::devtune::f32("cast_fast",0.)>0.5;
        let source=if let Some((saved,keys,tint))=hit {
            drop(cover_span);
            let _pack=crate::viewer::profile::span("cast_pack");
            let source=if fast {pack::Source::Cached(saved.clone(),tint,Vec::new())} else {
                let mut bind=saved.local();
                if tint!=a.tint {
                    let value=colour(a.tint);
                    for run in &bind.patches {
                        for v in &mut bind.vertices[run.offset as usize..(run.offset+run.len) as usize] {v[7]=value;}
                    }
                }
                pack::Source::Owned(bind)
            };
            let keys=keys.to_vec();
            for key in keys {self.ask(key);}
            source
        }else{
            let mut inputs=known::Inputs::default();
            let wet=liquid::Window::find(a,on_page);
            let mut open:Vec<(u32,f32)>=Vec::new();
            let eligible=enabled && veil::eligible_with(a,||on_page);
            if eligible {inputs.scans=scan::batch(a);}
            let holes=eligible && crate::devtune::f32("cast_holes",1.)>0.5;
            let (split,asked)=if fixture {
                (Some(mixed::Materials::classify(a).ok_or("ambiguous mixed fixture")?),Default::default())
            }else if !enabled {veil::split(a)}
            else if eligible {
                let (keys,kind,pages)=veil::keys_by(a,|key,t|{
                    let (kind,gap)=inputs.cover(&mut self.known,key,t);
                    open.push((key,if holes {gap}else{0.}));
                    kind
                });
                if let Some(key)=pages.missing() {inputs.track(&mut self.known,a,key);}
                ((kind==veil::Veil::Part).then(||mixed::Materials::veiled(a,keys)),pages)
            }else{Default::default()};
            let apron=count==1 && !suit && !figure && !equipment && picture.is_none() && !fixture;
            if cache && (fixture || (on_page && crate::viewer::liquid::worn(a.class_id,a.id)) ||
                (apron && !eligible && a.tint.is_none() && a.part==0 && (12..=8192).contains(&mesh.faces.len()))) {
                for &(m,_) in &mesh.faces {inputs.track(&mut self.known,a,m&rac_formats::mobies::KEY_MASK);}
            }
            drop(cover_span);
            let _pack=crate::viewer::profile::span("cast_pack");
            let bind=self.pack(a,|c,k,t,style,role,holes| c.material(k,t,r,q,style,role,holes),chart,picture,coat.as_ref(),&mut inputs,known::Plan{
                enabled,eligible,holes,apron,fixture,wet,open,split,asked,
            })?;
            if cache {self.known.save(a,variant,inputs,bind,fast,&self.slots,self.shelf.round)} else {pack::Source::Owned(bind.resident())}
        };
        let skin=r.skin.as_ref().ok_or("no skin buffer")?;
        let alloc=crate::viewer::profile::span("cast_alloc");
        let room=self.room;
        if self.private.armed {self.room=self.vertex_limit();}
        let range=self.allocate(a.slot,source.len(),count,rows,skin,q);
        self.room=room;
        let (start,first)=range?;
        drop(alloc);
        let _copy=crate::viewer::profile::span("cast_copy");
        let cold=cold::enabled();
        // Do not recycle the previous allocations before comparing their contents.
        let compare=warm && !self.private.armed && self.slots.get(&a.slot).is_some_and(|e|
            e.start==start && e.bind.len()==source.len() && e.signature.0==a.id);
        let spare=if cold && !compare {self.slots.get_mut(&a.slot)} else {None};
        let known::Bind{vertices,indices,patches,hair,used,worn,wet,split,asked}=source.place(start,first,a.tint,spare,&mut self.known);
        let end=start+vertices.len() as u32;
        let mut bind=vertices;
        let same=if compare {
            warm::reuse(&self.slots[&a.slot],&bind,&indices,&hair)
        }else{Default::default()};
        if !same.skin {
            let _upload=crate::viewer::profile::span("cast_skin_write");
            bind.upload(q,skin,start);
        }
        if self.private.armed && let Some(w)=wet.as_ref().filter(|w|w.page!=0) {
            self.invalidate_image(w.data & !paged::DATA);
        }
        self.rim(wet.as_ref(),a,r,q);
        let stamp=same.indices.unwrap_or_else(||self.next_stamp());
        self.slots.insert(a.slot,Entry{stamp,used,seen:self.shelf.round,worn,furry:self.room>EXTRA_V && coat.is_some(),split,pages:asked,liquid:wet.filter(|w|w.page!=0),wants:on_page && crate::viewer::liquid::worn(a.class_id, a.id),picture,tint:a.tint,patches,mesh:Arc::downgrade(c),signature:signature(a),
            indices,hair,first,len:count,start,end,bind,fresh:true});
        self.dirty=true;
        if rows.len()<first+count {rows.resize(first+count,[0.;20]);}
        if suit || equipment || on_page {
            eprintln!("winner live: slot={} record={:x} mesh={:016x} costume={:08x} equipment={} joints={count} triangles={} first={}{}",a.slot,a.record,a.id,a.costume_crc,equipment || (on_page && !figure),mesh.faces.len(),first,if on_page {" companion page"}else{""}); // [P85 BODY-MAT]
        }
        Ok(())
    }
    fn weights(a:&Live<'_>,i:usize,count:usize,v:&mut [f32;16])->Result<(),&'static str>{
        if let Some(s)=a.class.skin.get(i).filter(|_|a.pose.is_some()){
            if !s.weights.iter().all(|w|w.is_finite() && *w>=0.) {return Err("skin weight");}
            for k in 0..3 {
                if s.weights[k]<=0.000001{continue;}
                let j=s.joints[k] as usize;
                if j>=count{return Err("joint index");}
                v[10+k]=s.weights[k];v[13+k]=j as f32;
            }
            if (v[10]+v[11]+v[12]-1.).abs()>0.02{return Err("weight sum");}
        }else{v[10]=1.;v[13]=0.;}
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn face_gap(&mut self,a:&Live<'_>,key:u32,open:&mut Vec<(u32,f32)>,enabled:bool,eligible:bool,holes:bool,inputs:&mut known::Inputs)->f32 {
        match open.iter().find(|o|o.0==key) {
            Some(o)=>o.1,
            None=>{
                let g=if !enabled {
                    let _cover=crate::viewer::profile::span("cast_cover");
                    a.textures.get(&key).map_or(0.,|t|veil::holes(a,t))
                }
                else if eligible {
                    match a.textures.get(&key) {
                        Some(t)=>{let (_,gap)=inputs.cover(&mut self.known,key,t);if holes {gap}else{0.}}
                        None=>{inputs.track(&mut self.known,a,key);0.}
                    }
                }else{0.};
                open.push((key,g));g
            }
        }
    }
    fn pack(&mut self,a:&Live<'_>,mut assign:impl FnMut(&mut Self,u32,&Texture,Option<u32>,i32,bool)->Result<u32,&'static str>,
        chart:known::Chart,picture:Option<Picture>,coat:Option<&Arc<std::sync::OnceLock<coat::Coat>>>,
        inputs:&mut known::Inputs,plan:known::Plan)->Result<known::Bind,&'static str>{
        let known::Chart{base,figure,bias,equipment,on_page}=chart;
        let known::Plan{enabled,eligible,holes,apron,fixture,mut wet,mut open,split,asked}=plan;
        let c=a.class;
        let mesh=&c.mesh;
        let n=mesh.positions.len();
        let count=a.pose.map_or(1,|p|p.len());
        let suit=a.costume_crc!=0;
        let cache=enabled && picture.is_none();
        let floe=self.has_ice && self.general && mesh.name=="rigid/glacier" && count==1 &&
            !a.additive && a.tint.is_none() && !a.stretched && !suit && !figure && !equipment;
        let typed=self.general && (floe || on_page || fixture || suit || equipment || figure || !c.metal.is_empty() || c.colour_start<n || !c.skin.is_empty());
        let original=!typed && !suit && !equipment && !self.source_pages.is_empty() && !super::super::approved(a.id);
        let fast=!inputs.private && !floe && picture.is_none() && crate::devtune::f32("cast_fast",0.)>0.5;
        let mut direct=if fast && split.is_none() && !suit {
            self.overlap.take(a,chart,typed,wet.as_ref()).or_else(||self.templates.plan(a,chart,typed,wet.as_ref()))
        }else{None};
        let prepared=if fast && direct.is_none() {pack::prepare(a,chart)}else{None};
        let mut ids=ids::Ids::new(if direct.is_some(){0}else{n});
        let mut last:Option<((u32,u32,i32),u32)>=None;
        let mut logged=Vec::new();
        let mut used=Vec::<u32>::new();
        let report=crate::devtune::f32("winner_report",0.)>0.5;
        let cold=!inputs.private && cold::enabled();
        let blades=if cold && self.room>EXTRA_V {coat.and_then(|c|c.get()).map_or(0,|c|c.blades.len())} else {0};
        let extra=if blades<=coat::ROOM/5 && n+blades*5<=EXTRA_V {blades} else {0};
        let mut vertices=Vec::<[f32;16]>::with_capacity(if direct.is_some(){0}else{n+extra*5});
        let mut patches=Vec::<TintRun>::new();
        let mut indices=Vec::with_capacity(if direct.is_some(){0}else{mesh.faces.len()*3+extra*9});
        let mut hair=Vec::with_capacity(extra*3);
        let hide=(suit || figure) && crate::devtune::f32("cast_hair_rays",1.)<0.5;
        let (strand,mut strands)=(coat::Coats::hair(suit),Vec::new());
        // Keep joint-specific roles and liquid windows on their original paths.
        let joint_role=suit && a.costume_crc==0x60126b23;
        let batch=prepared.as_deref().filter(|_| wet.is_none() && !joint_role && cold);
        let mut arrival=batch.and_then(|base|arrive::Plan::new(a,chart,base,typed));
        let mut remaining=mesh.faces.as_slice();
        while let Some(&(material,face))=remaining.first() {
            let from=remaining;
            remaining=&remaining[1..];
            let key=material&rac_formats::mobies::KEY_MASK;
            if split.as_ref().is_some_and(|p|p.ordered(key)){continue;}
            let style=if suit || figure {
                if let Some(base)=&prepared {base.get(face[0] as usize).ok_or("face index")?[3] as u32}
                else {decode(*mesh.uvs.get(face[0] as usize).ok_or("face index")?,suit)?.0}
            }else if equipment {39}
            else if typed && a.tint.is_some() && face.iter().all(|&i|i as usize>=c.colour_start) {
                // Already restricted to fully opaque nonadditive draws.
                46
            }else{0};
            let strand_face=strand==Some(style);
            if strand_face {strands.push(indices.len() as u32/3);}
            if hide && style==16 {hair.push(indices.len() as u32/3);}
            let style=if picture.is_some() && style==46 {48}else{style};
            let style=paged::style(on_page,mesh,face,figure,style); // [P85 BODY-MAT]
            let style=wet.as_ref().filter(|w|w.takes(a,key,face)).map_or(style,|_|crate::viewer::studio::body_page::LIQUID);
            let role=if floe && style==0 {-126}
                else if fixture && style==0 {-7}
                else if joint_role &&
                face.iter().all(|&i|c.skin.get(i as usize).is_some_and(|v|v.joints[0]==8)) {-1}
                else if style==39 && a.id==0x748e_9515_bd46_5cb3 {-6}
                // Ordinary opaque cast textures are pigment. A green texel
                // does not imply a diode or a socket on the hero. Use the
                // existing painted finish, leaving authored tails separate.
                else if typed && style==0 && !suit && !figure && !a.additive && a.alpha==128 {-5}
                else {0};
            let gap=self.face_gap(a,key,&mut open,enabled,eligible,holes,inputs);
            // Rays see whole triangles: a card that is mostly holes would throw the shadow of a plate.
            let tri=direct.as_ref().map_or(indices.len() as u32/3,|p|p.first());
            if gap>0.5 && hair.last()!=Some(&tri) {hair.push(tri);}
            let signature=(material,style,role);
            let page=if let Some((_,page))=last.filter(|&(prior,_)|prior==signature){page}else{
                let page=if style==48 {picture.ok_or("picture missing")?.page}else{match self.source_pages.get(&material).filter(|_|original && key==material && gap==0.) {
                Some(index)=>*index,
                None=>{
                    let tex=a.textures.get(&key).ok_or("missing local texture")?;
                    if suit && !key.checked_sub(base).is_some_and(|k|k<64){return Err("costume page");}
                    // Link33 receives the raw, recipient-local relief map.
                    // It applies the finish and dye exactly once in actorCoat.
                    if cache && !inputs.local.contains(&key) {inputs.local.push(key);}
                    assign(self,key,tex,typed.then_some(style),role,gap>0.)?
                }
                }};
                if report && !logged.contains(&page){
                    logged.push(page);
                    eprintln!("winner subdraw: slot={} record={:x} class={:x} part={} mesh={:016x} key={key:08x} page={page} material={material:08x} style={style} joint_space=local actor={} equipment={equipment} bias={bias} joints={count}",a.slot,a.record,a.class_id,a.part,a.id,page>=self.first_page);
                }
                if !used.contains(&page) {used.push(page);}
                last=Some((signature,page));page
            };
            if let Some(p)=&mut direct {
                remaining=&from[p.assign(page,&mut hair,a,key,style,&mut wet)..];
                continue;
            }
            if let Some(base)=batch && style!=48 && style!=crate::viewer::studio::body_page::LIQUID {
                let n=cold::length(a,chart,base,typed,from,style);
                let first=indices.len() as u32/3;
                let more=first+1..first+n as u32;
                if strand_face {strands.extend(more.clone());}
                if hair.last()==Some(&first) {hair.extend(more);}
                if let Some(plan)=&mut arrival {
                    plan.emit(&from[..n],style,page,&mut ids,&mut indices,&mut patches)?;
                }else{
                    cold::emit(a,chart,base,typed,&from[..n],style,page,&mut ids,&mut vertices,&mut indices,&mut patches)?;
                }
                remaining=&from[n..];
                continue;
            }
            // Special styles retain their original ordered path. Flush
            // any prefix before switching to direct insertion.
            if let Some(plan)=arrival.take() {plan.finish(&mut vertices);}
            for ix in face {
                if let Some(v)=ids.get(ix,page){indices.push(v);continue;}
                let i=ix as usize;
                if i>=n {return Err("face index");}
                if vertices.len()>=EXTRA_V{return Err("vertex capacity");}
                // Only the isolated raw-wardrobe comparison can have Some(tint) with no tail.
                let tail=style!=48 && style!=crate::viewer::studio::body_page::LIQUID && typed && (i>=c.colour_start || (suit && a.tint.is_some()));
                let v=if let Some(base)=&prepared && style!=48 {
                    let mut v=base[i];
                    let tagged=crate::viewer::studio::body_page::tagged(style);
                    if (suit || figure) && v[3] as u32!=style && !tagged {return Err("mixed costume triangle");}
                    v[3]=page as f32;
                    if let Some(w)=wet.as_mut().filter(|_|style==crate::viewer::studio::body_page::LIQUID) {v[7]=w.corner(a,i,page,key);}
                    else if tail {v[7]=colour(a.tint);}
                    if tagged {v[9]*=2.;}
                    if !v[7].is_finite() {return Err("nonfinite vertex or UV");}
                    v
                }else{
                    pack::vertex(a,chart,picture,floe,&mut wet,tail,i,page,key,style)?
                };
                let id=vertices.len() as u32;
                if tail {
                    if let Some(run)=patches.last_mut().filter(|p|p.offset+p.len==id) {
                        run.len+=1;
                    }else{patches.push(TintRun{offset:id,len:1});}
                }
                ids.put(ix,page,id);indices.push(id);vertices.push(v);
            }
        }
        if let Some(p)=direct {(vertices,indices,patches)=p.finish();}
        if let Some(plan)=arrival {plan.finish(&mut vertices);}
        if apron {apron::fit(a,&mut vertices,&mut indices);}
        let worn=self.wear(coat,&strands,a.tint.is_some(),coat::Streams{direct:extra>0,vertices:&mut vertices,indices:&mut indices,hair:&mut hair,patches:&mut patches});
        if cache && cold {inputs.scratch=prepared.unwrap_or_default();}
        Ok(known::Bind{vertices,indices,patches,hair,used,worn,wet,split,asked})
    }
    fn fallback(&mut self,a:&Live<'_>,reason:&'static str){
        let fault=self.fault.take();
        if self.rejected.insert((a.slot,a.id,reason)){
            if crate::devtune::f32("winner_report",0.)>0.5 {
                eprintln!("cast detail: slot={} scale={} joints={} pose={} tail={:?} expected={:?} tint={}",
                    a.slot,a.scale,a.class.joints,a.pose.map_or(0,|p|p.len()),
                    super::admission::local_tail(a),picture_key(a.id),a.tint.is_some());
            }
            let next=self.pages.len() as u32+self.extra_descriptors;
            let (key,style,index,layer)=fault.unwrap_or((0,u32::MAX,next,self.next_layer()));
            eprintln!("winner fallback: slot={} record={:x} class={:x} part={} mesh={:016x} triangles={} key={key:08x} style={style} index={index} first_page={} pages={} extra={} slots={} pivot={} equipment_end={} layer={layer} first_layer={} images={} fx={} max_tex={} reason={reason}",
                a.slot,a.record,a.class_id,a.part,a.id,a.class.mesh.faces.len(),self.first_page,self.pages.len(),self.extra_descriptors,
                self.page_slots,u32::from(self.general),self.equipment_end,self.first_layer,self.layers.len(),self.fx.len(),self.max_tex);
        }
    }
    pub fn picture(&mut self,a:&Live<'_>,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,rows:&mut Vec<[f32;20]>,scroll:[f32;2]){
        if !self.general || a.alpha!=128 || a.additive || a.stretched || !scroll.iter().all(|x|x.is_finite()){return;}
        let Some(key)=picture_key(a.id) else{return;};
        if !self.slots.get(&a.slot).is_some_and(|s|s.mesh.as_ptr()==Arc::as_ptr(a.class) && s.signature==signature(a) && s.picture.is_some() && !veil::came(&s.pages,a)){
            let pic=Picture::check(a,key).or_else(|| {
                if crate::devtune::f32("s09_picture",0.)<=0.5 {return None;}
                let local=super::admission::local_tail(a)?;
                if local==key {return None;}
                Picture::check(a,local)
            });
            if backend::actor_requires_host_with_picture(a.id,pic.is_some()) || pic.is_none(){
                self.fallback(a,"incomplete picture");return;
            }
            if let Err(reason)=self.insert(a,r,q,rows,pic){self.fallback(a,reason);return;}
        }
        let Some(pic)=self.slots.get(&a.slot).and_then(|s|s.picture) else{return;};
        let (Some(&layer),Some(tint))=(self.layers.get(&pic.key),a.tint) else{return;};
        if backend::actor_requires_host_with_picture(a.id,true){return;}
        pic.update(q,r,layer,tint,scroll);
        if crate::devtune::f32("winner_report",0.)>0.5 {
            eprintln!("picture live: field={} id={:016x} page={} local={:08x} tint={tint:x} scroll={scroll:?}",crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed),a.id,pic.page,pic.key);
        }
        self.place(a,r,q,rows);
    }
    pub fn place(&mut self,a:&Live<'_>,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue,rows:&mut Vec<[f32;20]>){
        if a.stretched {self.fallback(a,"nonuniform CPU stretch");return;}
        self.look_again();
        if self.private.armed {self.ensure_rows(rows);}
        let furry=self.room>EXTRA_V && self.coat_ready(a);
        if !self.slots.get(&a.slot).is_some_and(|s|s.mesh.as_ptr()==Arc::as_ptr(a.class) && s.signature==signature(a) && s.furry==furry && !veil::came(&s.pages,a))
            && let Err(reason)=self.insert(a,r,q,rows,None){
            self.fallback(a,reason);
            return;
        }
        let Some(s)=self.slots.get_mut(&a.slot) else{return;};
        if !s.update_tint(a.tint,r,q){self.fallback(a,"missing tint stream");return;}
        let palette=&mut rows[s.first..s.first+s.len];
        if world_rows(a,palette){
            if a.costume_crc != 0 { crate::portrait::offer(a.slot,a.class.mesh.positions.len(),a.costume_crc,palette); }
            if let Some(w)=&s.liquid {w.turn(q,r,palette,self.layers.get(&w.data).copied());}
            if let Some(w)=&mut s.worn {w.trail(palette,s.fresh);}
            // Old motion at a recycled vertex belongs to another instance.
            if s.fresh { for row in palette {row[19]=-8192.;} s.fresh=false; }
            s.seen=self.shelf.round;
            self.live.push(a.slot);
            self.live_joints+=s.len;
            if let Some(n)=self.owed.remove(&a.slot) {self.owed_joints-=n;}
        }
        else{self.fallback(a,"invalid world pose");}
    }
    pub fn upload(&mut self,q:&wgpu::Queue,r:&mut backend::Renderer,scene:&Scene,uploads:&mut super::actors::Uploads) {
        if self.general {
            let [x,y,z]=self.pivot.unwrap_or([1.0e6;3]);
            let slot=self.first_page+self.page_slots-1;
            let used=self.first_page+self.pages.len() as u32+self.extra_descriptors;
            let mut n=self.boxes.len() as u32;
            if n>0 && used+n<=slot && (slot as u64+1)*32==r.pages.size(){
                uploads.times.write(q,&r.pages,u64::from(slot-n)*32,bytemuck::cast_slice(&self.boxes));
            }else{n=0;}
            if crate::devtune::f32("winner_report",0.)>0.5 && self.dirty {
                eprintln!("cast shadow bounds: {n} records for {:?}",self.pivot);
            }
            let p=[0f32,0.,3.,-8192.,x,y,z,n as f32];
            uploads.times.write(q,&r.pages,u64::from(slot)*32,bytemuck::cast_slice(&p));
        }
        let mut length=0;
        let mut end=self.base_v;
        let filter=uploads.times.span("cast_filter");
        let index_room=self.index_room;
        let (mut original,mut denied)=(0usize,0u64);
        self.live.retain(|slot|{
            let e=&self.slots[slot];
            if !scene.winner_slot(*slot){return false;}
            if let Some(part)=&e.split{
                let accept=part.matches(scene,*slot);
                let key=if accept{"resident"}else{"native"};
                if self.rejected.insert((*slot,e.signature.0,key)){
                    eprintln!("winner: mixed fixture slot={slot} opaque={key} indices={} ordered=host",e.indices.len());
                }
                if !accept{return false;}
            }
            if index_room>EXTRA_I {
                if e.indices.len()<=EXTRA_I-original { original+=e.indices.len(); }
                else { denied+=1; }
            }
            if e.indices.len()>index_room-length {
                if self.rejected.insert((*slot,e.signature.0,"index capacity")){eprintln!("winner fallback: slot={slot} index={length} requested={} limit={index_room} reason=index capacity",e.indices.len());}
                return false;
            }
            end=end.max(e.end);length+=e.indices.len();true
        });
        if index_room>EXTRA_I {self.index_counts.record(length,denied);}
        drop(filter);
        let sort=uploads.times.span("cast_sort");
        let fade_count=self.sort_fades(scene);
        length=self.live.iter().map(|s|self.slots[s].indices.len()).sum();
        drop(sort);
        if self.dirty || self.last!=self.live {
            if crate::devtune::f32("winner_report",0.)>0.5 {
                let live:usize=self.live.iter().map(|s|self.slots[s].bind.len()).sum();
                let used:usize=self.slots.values().map(|e|e.bind.len()).sum();
                eprintln!("cast pool: live={live} resident={used} dispatched={} slots={}",end-self.base_v,self.slots.len());
            }
            self.write_lists(q,r,uploads);
            self.last.clone_from(&self.live);
            self.dirty=false;
        }
        super::pages::early::forget();
        if super::super::tap28::field(){
            let mut first=self.base_i;
            eprintln!("tap prefix {} {} {} pages {} layer {}",self.base_v,self.base_i,self.base_j,self.first_page,self.first_layer);
            for slot in &self.live{
                let e=&self.slots[slot];
                eprintln!("tap slot {} {:016x} indices {} {} joint {} {} end {} tint {:?}",slot,e.signature.0,first,e.indices.len(),e.first,e.len,e.end,e.tint);
                first+=e.indices.len() as u32;
            }
            for (&(key,variant),page) in &self.pages {eprintln!("tap page {page} {key:08x} variant {variant} layer {:?}",self.layers.get(&key));}
        }
        if r.set_live_counts(end,self.base_i+length as u32){
            crate::portrait::retain(&self.live);
            self.covered.extend(self.live.iter().copied());
            self.commit_fades(r,fade_count);
            if r.solid_cast_enabled() {
                let closed=r.closed_cast_enabled();
                let mut start=self.base_i;
                let mut solid=0u32;
                let mut coat=0u32;
                for s in &self.live {
                    let e=&self.slots[s];
                    let n=e.indices.len() as u32;
                    let fur=e.furry || e.worn.is_some();
                    if (closed || !fur) && e.picture.is_none() && e.liquid.is_none()
                        && r.cast_no_holes(start,n,&e.used) {
                        solid+=n;
                        if fur {coat+=n;}
                    }
                    start+=n;
                }
                if closed && crate::devtune::f32("cast_closed",0.)>1.5 {
                    eprintln!("cast closed: indices={solid} live={length} coat={coat} fade={fade_count}");
                } else if crate::devtune::f32("cast_solid",0.)>1.5 {
                    eprintln!("cast solid: {solid} {length} {fade_count}");
                }
            }
        }
        else {crate::portrait::reset();r.set_live_counts(self.base_v,self.base_i);eprintln!("winner fallback: rejected live range {:?}",self.live);}
    }
    pub fn covered(&self,slot:usize)->bool{self.covered.contains(&slot)}
}

impl Crowd {
    pub fn blend(&mut self,a:&Live<'_>,r:&mut backend::Renderer,q:&crate::viewer::GatedQueue){
        if a.additive || crate::devtune::f32("winner_ordered",0.)<0.5 || a.alpha>=96 || a.costume_crc!=0{return;}
        let c=a.class;
        let mesh=&c.mesh;
        let n=mesh.positions.len();
        if n<3 || mesh.faces.len()>8192 || mesh.uvs.len()!=n || !mesh.colours.is_empty() ||
            !c.flat.is_empty() || !c.metal.is_empty() || (!c.skin.is_empty() && c.skin.len()!=n) {return;}
        if paged::has(mesh) {return;} // [P85 BODY-MAT]
        let Some(bias)=chart(&mesh.uvs) else{return;};
        let mut rows=vec![[0.;20];a.pose.map_or(1,|p|p.len())];
        if rows.is_empty() || !world_rows(a,&mut rows){return;}
        let mut world=Vec::with_capacity(n);
        for (i,&[x,y,z]) in mesh.positions.iter().enumerate(){
            let mut xyz=[0.;3];
            let mut total=0.;
            for k in 0..3 {
                let (j,w)=c.skin.get(i).map_or((0,if k==0{1.}else{0.}),|s|(s.joints[k] as usize,s.weights[k]));
                if w<=0.000001{continue;}
                let Some(m)=rows.get(j) else{return;};
                for u in 0..3{
                    let t=4*u;
                    xyz[u]+=w*(x*m[t]+y*m[t+1]+z*m[t+2]+m[t+3]);
                }
                total+=w;
            }
            if (total-1.).abs()>0.02 || !xyz.iter().all(|v|v.is_finite()){return;}
            world.push(xyz);
        }
        let mut stream=Vec::with_capacity(mesh.faces.len()*3);
        for &(material,face) in &mesh.faces {
            let key=material&rac_formats::mobies::KEY_MASK;
            let Some(t)=a.textures.get(&key) else{return;};
            if let Err(reason)=self.page(key,t,r,q){self.fallback(a,reason);return;}
            let Some(&layer)=self.layers.get(&key) else{return;};
            for k in face {
                let Some(&[x,y,z])=world.get(k as usize) else{return;};
                let [u,v]=mesh.uvs[k as usize];
                let u=u-bias;
                if u.abs()>45. || !u.is_finite() || !v.is_finite(){return;}
                stream.push([x,y,z,a.additive as u8 as f32,u,v,layer as f32,0.,1.,1.,1.,a.alpha as f32/128.]);
            }
        }
        if !stream.is_empty(){self.transparent.push((a.slot,a.additive,stream));}
    }
    pub fn effects(&mut self,scene:&Scene,out:&mut Vec<[f32;12]>){
        // An additive slot needs the final live depth, including water and actors.
        for (slot,add,verts) in &self.transparent {
            if *add || out.len()+verts.len()>196608 || !scene.winner_blend_slot(*slot,*add){continue;}
            out.extend_from_slice(verts);
            self.blended.insert(*slot);
        }
    }
    pub fn blended(&self,s:usize)->bool{self.blended.contains(&s)}
}

impl Crowd {
    pub(super) fn repaint_layers(&self,key:u32)->Option<(u32,Option<u32>)>{
        if self.private.armed {self.invalidate_image(key);}
        Some((*self.layers.get(&key)?,self.layers.get(&(key|paged::DATA)).copied()))
    }
    pub(super) fn companion_changed(&self){self.new_page.set(true);}
    pub fn refresh(&self,q:&crate::viewer::GatedQueue,r:&backend::Renderer,key:u32,t:&Texture) {
        if self.private.armed {self.invalidate_image(key);}
        if self.paged_refresh(q,r,key,t) {return;} // [P85 BODY-MAT]
        if let Some(&layer)=self.layers.get(&key) {
            let _span=crate::viewer::profile::span("page_refresh");
            if let Err(reason)=Self::upload_layer(q,r,layer,t){
                eprintln!("winner refresh: key={key:08x} layer={layer} images={} fx={} max_tex={} reason={reason}",self.layers.len(),self.fx.len(),self.max_tex);
            }
        }
    }
    pub fn texture(&mut self,q:&crate::viewer::GatedQueue,r:&backend::Renderer,key:usize,image:&Texture){
        if crate::devtune::f32("winner_ordered",0.)<0.5{return;}
        let offset=(self.layers.len()+self.fx.len()) as u32;
        let had=self.fx.get(&key).copied();
        let full=self.effects_full();
        let place=had.or_else(||{
            if full {return None;}
            if !self.private.armed {return self.take_layer();}
            let limit=self.guard_layers();
            let place=self.take_layer();
            self.max_tex=limit;
            
            place
        });
        let layer=place.unwrap_or(self.first_layer+self.max_tex);
        let result=if place.is_none() {Err("effect layer capacity")}
            else{Self::upload_layer(q,r,layer,image)};
        if result.is_err() && had.is_none() && place.is_some() {self.give_layer(layer);}
        match result {
            Ok(())=>{
                if self.fx.insert(key,layer).is_none() && self.report_pages {
                    eprintln!("winner effect: key={key:x} layer={layer} images={} fx={}",self.layers.len(),self.fx.len());
                }
            }
            Err(reason)=>if self.rejected.insert((usize::MAX,key as u64,reason)){
                eprintln!("winner effect fallback: key={key:x} index={offset} layer={layer} first_layer={} images={} fx={} max_tex={} reason={reason}",self.first_layer,self.layers.len(),self.fx.len(),self.max_tex);
            },
        }
    }
    pub fn fx_layer(&self,key:usize)->Option<u32>{self.fx.get(&key).copied()}
}

// Reject unrelated styles before allocating pages or building any indices.
// In particular, never strip a face, fur, chrome or cartridge tag by modulo.
fn chart(uv:&[[f32;2]])->Option<f32>{
    let bias=match uv.first()?[0] {
        x if x.abs()<=45.=>0.,
        x if (x-1024.).abs()<=45. && crate::devtune::f32("winner_equipment",0.)>0.5=>1024.,
        _=>return None,
    };
    uv.iter().all(|&[u,v]|(u-bias).abs()<=45. && v.is_finite()).then_some(bias)
}

fn signature(a:&Live<'_>)->Signature{
    (a.id,a.costume_crc,a.part,a.pose.map_or(1,|p|p.len()),a.pose.is_some(),a.tint.is_some())
}
fn decode(uv:[f32;2],suit:bool)->Result<(u32,f32),&'static str>{
    if suit {
        return backend::costume_uv(uv).map(|(s,uv)|(s,uv[0])).ok_or("costume UV");
    }
    let code=((uv[0]-1152.)/96.).round();
    let local=uv[0]-(1152.+96.*code);
    if !(0.0..=6.0).contains(&code) || !super::super::detail::figure_uv([local,uv[1]]){return Err("figure UV");}
    Ok((32+code as u32,local))
}
