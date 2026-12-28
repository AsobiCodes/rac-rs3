//! Hidden comparison path. The file set is selected by the pack, with the
//! original level and room headers checked before allocating any GPU state.
use super::super::{Camera,passtime,projection};
use scene_winner as backend;
use std::path::Path;
use wgpu::{Device,Queue,TextureFormat,Features};
mod present;
pub(in crate::viewer) mod startup;
mod offshore;
mod bay;
mod seaworld;
mod lamps;
mod coverage;
mod world_pages;
mod response35;
mod recess;
mod visibility_log;
mod paths;
mod actors;
pub(super) mod primary;
mod admission;
mod report;
mod policy;
mod handed; // [P88 HELMET]
mod optic;
mod crowd;
pub(crate) mod pages;
mod packet;
mod cut;
mod gone;
mod sunk;
mod own; mod disc_pages;
mod page_pics; mod bare_page; mod twins; mod page_pack; mod page_relief; mod page_seams; mod surfaces; mod flat; mod petals; mod skins; mod skin_scan; pub mod shape_scan; mod hole_fill; mod tint;
mod source_ids;
#[path="geology.rs"]
mod geology;
mod finish;
mod leaf_edges;
mod plate_cut;
mod response;
mod ordered;
pub(super) fn requested()->bool{mode()!=0}
use present::Present;

fn mode()->u32 {
    let v=crate::devtune::f32("studio_winner",0.) as u32;
    if matches!(v,1|3) || v==2 && std::env::var("RAC_TEST_WINDOW").is_ok_and(|v|v=="hidden"){v}else{0}
}
pub(super) enum Scenery { Query(Option<primary::Regions>), Raster(backend::SceneryMesh) }
pub(super) fn scenery(d:&Device,art:Option<&super::Preset>,lights:&[u8],xyz:&[u8],hits:&[u8])
    ->Option<Scenery> {
    let p=art?;
    if !requested() || p.family!=1 || !selected(p.level) || super::profile()?.quality<2 {return None;}
    let marker=lights.len().checked_sub(32)?+8;
    if lights.get(marker..marker+4)?!=82473f32.to_le_bytes(){return None;}
    match std::env::var("RAC_L03").as_deref(){
        Ok("1") | Err(_) if hits.chunks_exact(16).any(|a|a[13]&8!=0)=>Some(Scenery::Query(primary::Regions::read(xyz,hits))),
        Ok("2")=>backend::SceneryMesh::from_room(d,xyz,hits).map(Scenery::Raster),
        _=>None,
    }
}
pub(in crate::viewer) fn selected(level:usize)->bool{
    let Some(list)=std::env::var_os("RAC_STUDIO_WINNER_MAPS") else {
        return std::env::var("RAC_TEST_WINDOW").is_ok_and(|v|v=="hidden");
    };
    list.to_string_lossy().split(',').any(|s|s.trim().parse::<usize>()==Ok(level))
}
pub(super) fn request(a:&wgpu::Adapter,d:&mut wgpu::DeviceDescriptor<'_>){
    let limits=a.limits();
    if mode()==0 || !a.features().contains(backend::FEATURES) || limits.max_storage_buffers_per_shader_stage<12 || limits.max_uniform_buffer_binding_size<43536{return;}
    if std::env::var_os("RAC_GPU_PASSES").is_some(){
        d.required_features|=a.features() & (Features::TIMESTAMP_QUERY|Features::TIMESTAMP_QUERY_INSIDE_ENCODERS|Features::TIMESTAMP_QUERY_INSIDE_PASSES);
    }
    d.required_features|=Features::MULTI_DRAW_INDIRECT_COUNT|Features::INDIRECT_FIRST_INSTANCE;
    let r=&mut d.required_limits;
    r.max_storage_buffers_per_shader_stage=r.max_storage_buffers_per_shader_stage.max(12);
    r.max_texture_array_layers=limits.max_texture_array_layers;
    r.max_uniform_buffer_binding_size=r.max_uniform_buffer_binding_size.max(43536);
    r.max_storage_textures_per_shader_stage=limits.max_storage_textures_per_shader_stage;
    r.max_sampled_textures_per_shader_stage=limits.max_sampled_textures_per_shader_stage;
}
pub(in crate::viewer) struct Stage {
    pub(in crate::viewer) shadow_map:Option<super::trace::shadow_map::ShadowMap>,
    map_id:usize, pub(in crate::viewer) chunk:usize, pub(in crate::viewer) shown:u32, renderer:backend::Renderer, present:Option<Present>, active:bool, actors:Option<actors::Cast>,
    primary_frame:Option<(primary::Regions,bool)>,
    shadows:Option<bool>,
    pub(in crate::viewer) coverage:crate::viewer::gpu::coverage::Packet,
    recess:recess::Recess,
    offshore:Option<offshore::Surface>,
    native_quads:bool,
    response:response::Response,
    film:bool, // a film of the game runs: `distant_veil`
    ordered:ordered::Stream,
    bay:Option<bay::Bay>,sea:Option<seaworld::SeaWorld>,
    pub(in crate::viewer) optics:Option<optic::Cache>, pub(in crate::viewer) visor:super::visor::Pane,
    strips:lamps::Strips,
    area_strips:bool,
    direct_strips:bool,
    lamp_rows:Vec<backend::DynamicLight>,
    lamp_log:Option<usize>,
}
fn load(asset:&Path,room:&Path,name:&str,limit:u64)->Option<Vec<u8>> {
    let path=place(asset,room,name);
    load_sum(&path,limit).map(|v|v.0)
}
fn load_sum(path:&Path,limit:u64)->Option<(Vec<u8>,u32)> {
    let size=crate::slim::size(path).ok()?;
    if size==0 || size>limit{return None;}
    let (v,sum)=crate::slim::read_sum(path).ok()?;
    (v.len() as u64==size).then_some((v,sum))
}
fn place(asset:&Path,room:&Path,name:&str)->std::path::PathBuf {
    if matches!(name,"room.rt"|"lights.bin"|"irradiance.bin"|"surfaces.bin"){
        room.join(name)
    }else{asset.join(format!("{name}.bin"))}
}
// The packet tree of one terrain chunk of a level. An alternate terrain manifest is a complete, independently checked packet.
// The primary manifest need not be chunk zero (e.g. map 04 at the ship).
fn chunk_root(root:std::path::PathBuf,level:usize,terrain:usize)->std::path::PathBuf{
    if root.ends_with("winner19") && let Some(up)=root.parent() {
        let alt=up.join("chunk19").join(terrain.to_string());
        if alt.join(format!("{level:02}/packet.tsv")).is_file() {return alt;}
    }
    root
}
// [b159 ST3-1] What makes a packet, without its chunk number (line 2): every other manifest line (with the checksums) and the names and
// sizes of its files. None: this tree has no such folder for that chunk.
fn stamp(root:&Path,level:usize,terrain:usize)->Option<(String,Vec<(std::ffi::OsString,u64)>)>{
    let dir=packet::folder(&chunk_root(root.to_path_buf(),level,terrain),level)?;
    let list=packet::text(&dir.join("packet.tsv"),64<<10)?;
    let mut lines=list.lines();
    let head=lines.next()?;
    if lines.next()?.parse::<usize>().ok()?!=terrain {return None;}
    let body=std::iter::once(head).chain(lines).collect::<Vec<_>>().join("\n");
    let mut files=Vec::new();
    for e in std::fs::read_dir(&dir).ok()? {
        let e=e.ok()?;
        if e.file_name()=="packet.tsv" {continue;}
        let p=crate::slim::plain(e.path());
        // Both forms of a file, for a moment while it is packed, are one file.
        if p!=e.path() && p.is_file() {continue;}
        files.push((p.file_name()?.to_owned(),if e.file_type().ok()?.is_dir(){0}else{crate::slim::size(&p).ok()?}));
    }
    files.sort();
    Some((body,files))
}
fn same_packet(root:&Path,level:usize,a:usize,b:usize)->bool{
    stamp(root,level,a).is_some_and(|s|stamp(root,level,b)==Some(s))
}
#[cfg(test)]
#[test]
fn only_the_chunk_number_may_differ(){
    let top=std::env::temp_dir().join(format!("rac_st3_1_{}",std::process::id()));
    let root=top.join("winner19");
    let put=|dir:&Path,chunk:&str,crc:&str|{
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("packet.tsv"),format!("WINNER19\t9\n{chunk}\ncounts\t{crc}\n")).unwrap();
        std::fs::write(dir.join("counts.bin"),[0u8;32]).unwrap();
    };
    put(&root.join("09"),"2","ac4b0acc");
    put(&top.join("chunk19/0/09"),"0","ac4b0acc");
    put(&top.join("chunk19/1/09"),"1","00000000");
    assert!(same_packet(&root,9,2,0) && same_packet(&root,9,0,2));
    assert!(!same_packet(&root,9,2,1),"other contents");
    assert!(!same_packet(&root,9,2,3),"no packet for that chunk");
    std::fs::write(top.join("chunk19/0/09/counts.bin"),[0u8;16]).unwrap();
    assert!(!same_packet(&root,9,2,0),"other file sizes");
    let _=std::fs::remove_dir_all(&top);
}
/// [P88 LOADING] The packet of a map read and checked on a thread of its own while the loader still builds the scene: about 6 s of Florana's 17
/// stood after one another. Taken by `Stage::new` when level, terrain and the check number of the ray geometry are the same, else read as before.
struct Ahead {level:usize,terrain:usize,turn:u64,job:std::thread::JoinHandle<Option<Loaded>>}
type Loaded=(usize,backend::SceneInputs,Option<actors::Cast>,u32);
static AHEAD:std::sync::Mutex<Option<Ahead>>=std::sync::Mutex::new(None);

/// The scenery of a map as the renderer gets it, without a window (`--solid-scan`).
pub fn bodies(d:&Device,level:usize,terrain:usize,ways:&crate::solid::plan::Ways)->Option<crate::solid::Soup> {
    let p=super::profile()?.presets.get(&level)?;
    let (_,mut input,_,_)=input(d,p,None,terrain,None)?;
    // As in the game: its line in the log says how many bodies of the map have parts that lie on or stand out of another part.
    crate::viewer::gpu::coverage::order_layers(&mut input.geometry,&input.room);
    let mut c=crate::viewer::gpu::coverage::Packet::new(&input.geometry);
    if !c.valid {return None;}
    c.round_bodies(&mut input.geometry);
    crate::viewer::own_shape::whose::note(&input.geometry);
    Some(c.bodies(&input.geometry,ways))
}

/// Where the plants of a map stand over its ground (`--plant-scan`).
pub(in crate::viewer) fn feet(d:&Device,level:usize,terrain:usize)->Option<Vec<crate::viewer::gpu::coverage::Foot>> {
    let p=super::profile()?.presets.get(&level)?;
    let (_,input,_,_)=input(d,p,None,terrain,None)?;
    let c=crate::viewer::gpu::coverage::Packet::new(&input.geometry);
    if !c.valid {return None;}
    let began=std::time::Instant::now();
    let feet=c.feet(&input.geometry);
    eprintln!("plant scan: map {level}.{terrain}: {} plants, {:.0} ms",feet.len(),began.elapsed().as_secs_f32()*1e3);
    Some(feet)
}

/// How sharp the pictures lie on the bodies of a map (`--skin-scan`).
pub fn sharpness(d:&Device,level:usize,terrain:usize)->Option<Vec<String>> {
    let (_,input,_,_)=input(d,super::profile()?.presets.get(&level)?,None,terrain,None)?;
    Some(skin_scan::scan(&input.geometry))
}

/// How much the coarser forms are off where they come (`--form-scan`): the same steps as `Stage::attempt` up to them.
pub fn forms(d:&Device,level:usize,terrain:usize)->Option<Vec<String>> {
    let (_,mut input,_,_)=input(d,super::profile()?.presets.get(&level)?,None,terrain,None)?;
    let mut c=crate::viewer::gpu::coverage::Packet::new(&input.geometry);
    crate::viewer::gpu::coverage::order_layers(&mut input.geometry,&input.room);
    c.round_bodies(&mut input.geometry);
    if !c.valid {return None;}
    c.set_down(&mut input.geometry);
    let before=c.form_scan_before(&input.geometry)?;
    c.prepare_detail(&mut input.geometry);
    c.form_scan(&input.geometry,level,&before)
}

/// How far our bodies leave the disc's shapes (`--shape-scan`).
pub fn shapes(d:&Device,level:usize,terrain:usize,disc:&(dyn Fn(usize)->Option<shape_scan::Piece>+Sync),floor:&[[[f32;3];3]])->Option<Vec<String>> {
    let (_,input,_,_)=input(d,super::profile()?.presets.get(&level)?,None,terrain,None)?;
    Some(shape_scan::scan(&input.geometry,disc,floor))
}

/// Smooth plates of ours over the disc's drawing, and what of the disc is not drawn (`--plain-scan`).
pub fn plain(d:&Device,level:usize,terrain:usize,disc:&(dyn Fn(usize)->Option<shape_scan::Piece>+Sync),count:usize,pictures:&std::collections::HashMap<u32,rac_formats::level::Texture>,floor:&[[[f32;3];3]])->Option<Vec<String>> {
    shape_scan::limit::watch();
    let (_,input,_,_)=input(d,super::profile()?.presets.get(&level)?,None,terrain,None)?;
    Some(shape_scan::plain::scan(input.geometry,disc,count,pictures,floor))
}

/// Ready-made pictures for every map under a folder (`--page-packs`).
pub fn page_packs(root:&Path,out:Option<&Path>)->u8 {page_pack::make::all(root,out)}

/// The loader begins with this map (its thread).
pub fn ahead(d:&Device,level:usize,terrain:usize) {
    if mode()==0 || crate::devtune::f32("winner_ahead",1.)<0.5 || !startup::active(d) || !selected(level) {return;}
    let Some(p)=super::profile().and_then(|p|p.presets.get(&level)).filter(|p|p.whole()) else {super::early::end();return;};
    let mut slot=AHEAD.lock().unwrap_or_else(|e|e.into_inner());
    if slot.as_ref().is_some_and(|a|a.level==level && a.terrain==terrain) {return;}
    let d=d.clone();
    let turn=super::early::turn(level);
    // A job for a map that was left again ends by itself; its result is dropped.
    *slot=std::thread::Builder::new().name("winner-ahead".into()).spawn(move||{
        let t=std::time::Instant::now();
        // The files the loader needs right after this packet, once its large ones are in.
        let r=crate::texpack::guard::guarded_text(BAD_DATA,||input(&d,p,None,terrain,Some(&||super::early::start(&d,p,turn))))
            .map_err(|why|bad_data(level,terrain,&why)).ok().flatten();
        eprintln!("winner: map {level} terrain {terrain} read ahead in {:.1} s: {}",t.elapsed().as_secs_f32(),r.is_some());
        r
    }).ok().map(|job|Ahead{level,terrain,turn,job});
}
/// This map was left before its scene was made: what was read ahead for it goes.
pub fn left(level:usize) {
    let mut slot=AHEAD.lock().unwrap_or_else(|e|e.into_inner());
    if let Some(a)=slot.take_if(|a|a.level==level) {super::early::left(a.turn);}
}

/// The log line of a fault in a map's data that the code did not see coming.
const BAD_DATA:&str="winner: the scenery data of the map has a fault, the other renderer draws it";
fn bad_data(level:usize,terrain:usize,why:&str) {
    eprintln!("winner: map {level} terrain {terrain}: stopped at {}: {why}",crate::refused::last());
    crate::refused::note(Path::new("the level's packet"),&format!("map {level}, terrain {terrain}: {why}"));
}

/// Why the last map had no renderer: 0 = an error, 1 = memory, 2 = its files.
static WHY:std::sync::atomic::AtomicU8=std::sync::atomic::AtomicU8::new(0);
#[derive(PartialEq,Clone,Copy,Debug)]
pub(in crate::viewer) enum Missing {No,Again,Over(u8)}
/// Every picture of a map in play, in an installed game (`gpu_lost::new_look_only`): no other renderer steps in for a map that has this one. It is
/// loaded once more after 2 s; when it is still not there after 2 more, the game says why and ends.
static SINCE:std::sync::Mutex<Option<(usize,std::time::Instant,bool)>>=std::sync::Mutex::new(None);
/// A scene goes in or a map is left: the count begins anew.
pub(in crate::viewer) fn scene_in() { *SINCE.lock().unwrap_or_else(|e|e.into_inner())=None; }
pub(in crate::viewer) fn missing(level:usize,there:bool)->Missing {
    let mut s=SINCE.lock().unwrap_or_else(|e|e.into_inner());
    if there || !selected(level) {*s=None; return Missing::No;}
    let now=std::time::Instant::now();
    let (since,again)=match *s {Some((l,t,a)) if l==level=>(t,a), _=>{*s=Some((level,now,false)); return Missing::No;}};
    if now.duration_since(since)<std::time::Duration::from_secs(2) {return Missing::No;}
    if again {return Missing::Over(WHY.load(std::sync::atomic::Ordering::Relaxed));}
    *s=Some((level,now,true));
    WHY.store(0,std::sync::atomic::Ordering::Relaxed);
    eprintln!("winner: map {level} has no renderer, loaded once more");
    Missing::Again
}

fn take_ahead(level:usize,terrain:usize,crc:u32)->Option<Loaded> {
    let a=AHEAD.lock().unwrap_or_else(|e|e.into_inner()).take()?;
    if a.level!=level || a.terrain!=terrain {return None;}
    let t=std::time::Instant::now();
    let r=a.job.join().ok().flatten().filter(|r|crc!=0 && r.3==crc);
    eprintln!("winner: map {level} waited {:.1} s for what was read ahead, taken: {}",t.elapsed().as_secs_f32(),r.is_some());
    r
}

// The linked renderer consumes these files directly, before any bind checks.
// `crc`: the check number of the ray geometry in use, None = not known yet, the caller compares the one that comes back.
fn input(d:&Device,p:&super::Preset,crc:Option<u32>,terrain:usize,early:Option<&dyn Fn()>)->Option<Loaded>{
    crate::refused::at("");
    let r=input_inner(d,p,crc,terrain,early);
    // A packet that is there and was not taken always says why, once per map and terrain.
    if r.is_none() && let Some(root)=std::env::var_os("RAC_STUDIO_WINNER_ROOT") {
        let root=chunk_root(root.into(),p.level,terrain);
        if let Some(f)=packet::folder(&root,p.level) {
            crate::refused::note(&f.join("packet.tsv"),&format!("terrain {terrain}: stopped at {}",crate::refused::last()));
        }
    }
    r
}
fn input_inner(d:&Device,p:&super::Preset,crc:Option<u32>,terrain:usize,early:Option<&dyn Fn()>)->Option<Loaded>{
    use crate::refused::at;
    at("its first lines");
    // One manifest per prepared map. Refuse a stale bank or mismatched
    // lighting pack instead of suppressing the corresponding live draws.
    let root=std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_WINNER_ROOT")?);
    let root=chunk_root(root,p.level,terrain);
    let folder=packet::folder(&root,p.level);
    let manifest=folder.as_ref().map_or_else(
        ||root.join(format!("{:02}.tsv",p.level)),|f|f.join("packet.tsv"));
    let list=packet::text(&manifest,64<<10)?;
    let mut lines=list.lines();
    let header=lines.next()?;
    let dir=if let Some(f)=&folder{
        if header!=format!("WINNER19\t{}",p.level){return None;}
        f.as_path()
    }else{
        // Earlier offline manifests give an absolute path under the supplied
        // packet tree. Never interpret a line as an executable or script.
        let path=Path::new(header);
        if !path.is_absolute() || !path.canonicalize().ok()?.starts_with(root.parent()?.canonicalize().ok()?){return None;}
        path
    };
    let chunk=lines.next()?.parse::<usize>().ok()?;
    at(format!("the terrain number (the packet is for {chunk})"));
    if terrain!=chunk {eprintln!("winner: no matching packet for level {}, terrain {terrain}, found {chunk}",p.level);return None;}
    let mut geometry=backend::Data::new();
    let mut room=backend::Data::new();
    let mut bytes=0u64;
    let mut geometry_crc=0u32;
    let mut files=read_all(dir,&p.dir);
    if let Some(early)=early {early();}
    for name in ["counts","style","vertices","indices","instances","batches","clusters",
        "pages","classes","mask","bank0","bank1","bank2","film","room.rt","lights.bin","irradiance.bin","surfaces.bin"]{
        if name=="film" && folder.is_none(){
            if crate::slim::is_file(dir.join("film.bin")){
                let film=load(dir,dir,name,48)?;
                geometry.insert(name.into(),film);
            }else{
                let neutral=[1f32,1.,1.,1.,1.,1.,1.,1.,1.,0.,0.,0.];
                geometry.insert(name.into(),bytemuck::cast_slice(&neutral).to_vec());
            }
            continue;
        }
        at(format!("the line for {name}"));
        let (key,stamp)=lines.next()?.split_once('\t')?;
        if key!=name{return None;}
        at(format!("{name}: check number"));
        if name=="room.rt" {
            geometry_crc=u32::from_str_radix(stamp,16).ok()?;
            if crc.is_some_and(|c|c==0 || c!=geometry_crc) {return None;}
            continue;
        }
        let source=if name.contains('.') && crate::slim::is_file(dir.join(name)){dir}else{&p.dir};
        at(format!("{name}: missing, empty, over 1 GB, or the packet is over 2 GB"));
        let remaining=(2u64<<30).checked_sub(bytes)?;
        let (v,sum)=match files.remove(name) {
            Some((v,sum)) if v.len() as u64<=remaining.min(1024<<20) => (v,sum),
            _ => {load_sum(&place(dir,source,name),remaining.min(1024<<20))?}
        };
        bytes+=v.len() as u64;
        at(format!("{name}: check number (another file than the packet was made with)"));
        if bytes>2<<30 || sum!=u32::from_str_radix(stamp,16).ok()? {return None;}
        if name.contains('.') {room.insert(name.into(),v);} else {geometry.insert(name.into(),v);}
    }
    at("counts, or more than this graphics card allows");
    let h:&[u32]=bytemuck::try_cast_slice(&geometry["counts"]).ok()?;
    if h.len()!=8 || h[..8].contains(&0) || geometry["style"].len()!=8384 || geometry["film"].len()!=48 ||
        h[0] as usize*96!=geometry["instances"].len() || h[1] as usize*16!=geometry["batches"].len()
        || h[3..7].iter().any(|&n|n>d.limits().max_texture_array_layers)
        {return None;}
    let max=d.limits().max_buffer_size;
    let storage=d.limits().max_storage_buffer_binding_size as usize;
    if geometry["pages"].len()!=h[7] as usize*32 || geometry["mask"].len()!=h[6] as usize*65536 ||
        geometry["indices"].len()%4!=0 || geometry["vertices"].len()%32!=0 ||
        h[0].div_ceil(64)>d.limits().max_compute_workgroups_per_dimension ||
        h[1].div_ceil(64)>d.limits().max_compute_workgroups_per_dimension ||
        u64::from(h[2])*4>max.min(storage as u64) || room["lights.bin"].len()>storage ||
        geometry["clusters"].len()>storage || geometry["instances"].len()>storage {return None;}
    if !packet::fits(d,h[1].into(),h[2].into()) || geometry["classes"].len()>storage ||
        geometry["vertices"].len() as u64>max || geometry["indices"].len() as u64>max {return None;}
    packet::spans(&geometry)?;
    packet::check_static(p.level,&geometry,h)?;
    for (i,w) in [128usize,512,1280].into_iter().enumerate(){
        let layer=(0..8).map(|k|(w>>k).pow(2)*4).sum::<usize>();
        at(format!("bank{i}: length"));
        if geometry.get(&format!("bank{i}"))?.len()!=layer*h[i+3] as usize{return None;}
    }
    at("lights.bin, irradiance.bin or surfaces.bin: form or size");
    packet::check_room(d,&room)?;
    at("pages, extra material pages, or the memory limit of the map");
    packet::check_pages(&geometry["pages"],&[0;6],h)?;
    // Source style may extend beyond the original material table. Static
    // kit pages must not inherit bit 7 from a displaced live actor layer.
    let pages=h[7] as usize;
    if pages>2048 {return None;}
    for word in geometry.get_mut("style")?[192..192+4*pages].chunks_exact_mut(4){if word[0]&128!=0 {word.fill(0);}}
    coverage::attach(&mut room,&geometry);
    let source=source_ids::prepare(p.level,dir,&mut geometry);
    let source_pages=packet::family(&root)
        .and_then(|dir|world_pages::read(p.level,&geometry,Some(dir)))
        .or_else(||world_pages::read(p.level,&geometry,None)).unwrap_or_default();
    // Bind only after the original page-order lookup. Keep other materials,
    // layer indices, cast slots and per-room texture budgets unchanged.
    geology::install(dir,room.get_mut("surfaces.bin")?,
        geometry.get_mut("pages")?,d.limits().max_texture_array_layers as usize)?;
    finish::apply(dir,room.get_mut("surfaces.bin")?,&mut geometry,
        d.limits().max_texture_array_layers as usize)?;
    twins::level(&mut geometry);
    let rig=if folder.is_some(){dir.join("costume.rig")}else{root.join(format!("{:02}.rig",p.level))};
    let mut cast=actors::Cast::load(d,dir,&rig,&mut geometry,lines.clone());
    let base=packet::payload(&geometry,&room);
    let limit=packet::budget(&root,p.level)?;
    if let Some(cap)=limit.filter(|&cap|base>cap) {
        eprintln!("winner: map {} packet {base} exceeds {cap} bytes, using host",p.level);
        return None;
    }
    if cast.is_none() && lines.next().is_none(){
        cast=actors::Cast::supplement(d,p.level,&mut geometry);
    }
    if let Some(overlay)=crate::texpack::mods::studio_overlay(){
        let folder=overlay.join("maps").join(format!("{:02}",p.level));
        if let Ok(stamp)=std::fs::read_to_string(folder.join("base.crc")){
            if u32::from_str_radix(stamp.trim(),16).ok()==Some(crc32fast::hash(&geometry["instances"])){
                if packet::pieces(d,&folder,&mut geometry).is_none(){
                    eprintln!("winner: skipped invalid optional overlay in {}",folder.display());
                }
            }else{
                eprintln!("winner: scenery overrides skipped, base instance order changed");
            }
        }
    }
    packet::pieces(d,dir,&mut geometry)?;
    let mut cliffs=Vec::new();
    if let Some(path)=std::env::var_os("RAC_STUDIO_RESPONSE"){
        let supplement=Path::new(&path).join(format!("{:02}",p.level));
        if let Some(extra)=packet::pieces(d,&supplement,&mut geometry){
            if supplement.join("cliff.flag").is_file(){cliffs=extra;}
        } else {
            eprintln!("winner: skipped invalid optional supplement in {}",supplement.display());
        }
    }
    if let Some(source)=source {source.extend(d,&mut geometry)?;}
    at("the disc's own shape (own.rs)");
    own::apply(d,dir,p.level,terrain,early.is_some(),&mut geometry)?;
    sunk::cut(&mut geometry,&cliffs);
    plate_cut::apply(p.level,&mut geometry);
    let static_end=geometry["pages"].len()/32;
    if static_end>2048 || static_end<pages{return None;}
    geometry.get_mut("style")?[192+4*pages..192+4*static_end].fill(0);
    tint::style(&mut geometry);
    for span in cliffs {
        // Only the surveyed cliff extension, never room, city or skin slots.
        for word in geometry.get_mut("style")?[192+4*span.start..192+4*span.end].chunks_exact_mut(4){
            word.copy_from_slice(&0x80000000u32.to_le_bytes());
        }
    }
    geology::receivers(&mut geometry)?;
    leaf_edges::classify(&mut geometry,room.get("lights.bin")?,pages);
    hole_fill::lay(&mut geometry);
    if let Some(extra)=crowd::Crowd::reserve(d,&mut geometry,source_pages){
        cast.get_or_insert_with(actors::Cast::empty).crowd=Some(extra);
    } else {eprintln!("winner fallback: live cast disabled or device page/storage limit");}
    if let Some(cap)=limit {
        let all=packet::payload(&geometry,&room)+room.get("plates.bin").map_or(0,|p|p.len()-16);
        eprintln!("winner textures: map {} base={base} cap={cap} extras={} total={all}",p.level,all-base);
    }
    eprintln!("winner: loaded {}",dir.display());
    if crate::devtune::f32("winner_report",0.)>0.5{
        report::packet(p.level,&geometry);
    }
    crate::texcensus::packet(p.level,terrain,&geometry);
    // Independent child spans use the live child matrices. The linked
    // renderer must not also synthesize a second cover on the parent rig.
    room.insert("host_children".into(),vec![1]);
    Some((chunk,backend::SceneInputs{room,geometry,actors:cast.is_some()},cast,geometry_crc))
}

/// The packet's large files with their check numbers, four at a time. What is missing or too large is left to the loop that knows the rules.
fn read_all(dir:&Path,room:&Path)->std::collections::HashMap<&'static str,(Vec<u8>,u32)> {
    const NAMES:[&str;10]=["bank2","bank1","surfaces.bin","bank0","vertices","indices","instances","clusters","mask","irradiance.bin"];
    let next=std::sync::atomic::AtomicUsize::new(0);
    let done=std::sync::Mutex::new(std::collections::HashMap::new());
    std::thread::scope(|scope|{
        let work=||while let Some(&name)=NAMES.get(next.fetch_add(1,std::sync::atomic::Ordering::Relaxed)) {
            let source=if name.contains('.') && crate::slim::is_file(dir.join(name)){dir}else{room};
            if let Some((v,sum))=load_sum(&place(dir,source,name),1024<<20) {
                done.lock().unwrap_or_else(|e|e.into_inner()).insert(name,(v,sum));
            }
        };
        for _ in 0..3 {let _=std::thread::Builder::new().name("winner-read".into()).spawn_scoped(scope,work);}
        work();
    });
    done.into_inner().unwrap_or_else(|e|e.into_inner())
}
/// [P88 MEMORY] A picture in mip order to the card in pieces (upload.rs of the renderer).
pub(super) fn in_pieces(d:&Device,q:&Queue,desc:&wgpu::TextureDescriptor,data:&[u8])->wgpu::Texture {
    backend::upload::texture(d,q,desc,wgpu::util::TextureDataOrder::MipMajor,data,0)
}

/// The largest step of the page banks.
pub(in crate::viewer) const STEPS:u32=backend::upload::STEPS;

/// What the level's packet puts on the card at a step of the page banks, and the smallest step from `least` on that fits (vram.rs).
fn choose(d:&Device,level:usize,input:&backend::SceneInputs,sea:usize,shared:[bool;2],least:u32)->u32 {
    use backend::upload::{left,STEPS};
    let g=|k:&str|input.geometry.get(k).map_or(0,Vec::len);
    let r=|k:&str|input.room.get(k).map_or(0,Vec::len);
    let banks=|s:u32|(0..3).map(|i|left(s,i,g(&format!("bank{i}"))+g(&format!("skin_bank{i}")))).sum::<usize>()
        +backend::page_relief::left(s,g("relief"),g("paint"));
    let rest=["vertices","indices","instances","clusters","mask","skin","skin_indices"].iter().map(|k|g(k)).sum::<usize>()
        +sea+r("surfaces.bin")+if shared[0] {0} else {r("irradiance.bin")}+if shared[1] {0} else {r("plates.bin")};
    let _=crate::viewer::gpu_lost::poll(&d, wgpu::PollType::wait_indefinitely());
    let wanted=crate::vram::wanted();
    let reserve=crate::vram::reserve(d);
    let Some(mut m)=crate::vram::now() else {return least.max(wanted.unwrap_or(0));};
    // [062 TRAVEL] Made before the scene is on the card (studio_ahead.rs): a scene takes about 0.6 GB.
    let room=banks(least)+rest+reserve+(1<<30)<=m.budget.saturating_sub(m.used) as usize;
    if crate::viewer::gpu::studio_ahead::wait_for_scene(room) && let Some(again)=crate::vram::now() {m=again;}
    // Nothing on top of the reserve for a budget that moves: the net in play (vram.rs `watch`) covers that.
    let free=m.budget.saturating_sub(m.used) as usize;
    let step=(least..STEPS).find(|&s|banks(s)+rest+reserve<=free).unwrap_or(STEPS);
    // The player's size never goes past what fits.
    let step=wanted.map_or(step,|w|w.max(step));
    let mb=|n:usize|n/1_000_000;
    eprintln!("memory: map {level}: card {} of {} MB used, packet {} MB pages + {} MB other, reserve {} MB: page step {step} of {STEPS}{}",
        mb(m.used as usize),mb(m.budget as usize),mb(banks(0)),mb(rest),mb(reserve),
        if wanted.is_some() {format!(" (chosen by the player), pages {} MB",mb(banks(step)))} else {format!(", pages {} MB",mb(banks(step)))});
    step
}

impl Stage {
    /// [P88 MEMORY] The other passes of the level read the same material library.
    pub(super) fn library(&self)->wgpu::TextureView {self.renderer.library.clone()}

    /// What lies in front at each pixel of the new scenery, and from which page on it is a moving body (lamp_shine.rs).
    pub(in crate::viewer) fn lamp_front(&self)->crate::viewer::retail_glow::Front {
        let moving=self.actors.as_ref().and_then(|a|a.crowd.as_ref()).map_or(4096,|c|c.first_page);
        crate::viewer::retail_glow::Front {depth:self.renderer.depth.clone(),words:self.renderer.attributes.clone(),moving}
    }

    /// The renderer of a level. When the card runs out all the same, everything of the try is dropped and the next smaller step is taken: the
    /// slow road for a whole level only after the last one, and never without a word (`vram::slow`).
    pub(super) fn new(d:&Device,q:&Queue,p:Option<&super::Preset>,trace:Option<&super::trace::Trace>,terrain:usize,views:[(&wgpu::TextureView,Option<u32>);2],charts:Option<(&wgpu::TextureView,&wgpu::Sampler)>)->Option<Self> {
        let mut short=false;
        let r=Self::sized(d,q,p,trace,terrain,views,charts,&mut short);
        // This may be a load on speculation or one that is not wanted any more: only `missing` decides, for the map in play.
        if r.is_none() && short {WHY.store(1,std::sync::atomic::Ordering::Relaxed);}
        r
    }
    #[allow(clippy::too_many_arguments)]
    fn sized(d:&Device,q:&Queue,p:Option<&super::Preset>,trace:Option<&super::trace::Trace>,terrain:usize,views:[(&wgpu::TextureView,Option<u32>);2],charts:Option<(&wgpu::TextureView,&wgpu::Sampler)>,short:&mut bool)->Option<Self> {
        let mut least=crate::vram::least();
        loop {
            let mut tried=None;
            // A file with a wrong number in it must not end the game, also not in a reload in play: this map goes to the other renderer.
            let mut all=||Self::attempt(d,q,p,trace,terrain,views,charts,least,&mut tried);
            let r=if crate::viewer::gpu_errors::strict() && !crate::vram::pretended() {all()} else {
                crate::texpack::guard::guarded_text(BAD_DATA,all).map_err(|why|bad_data(p.map_or(0,|p|p.level),terrain,&why)).ok().flatten()
            };
            let Some(step)=tried.filter(|_|r.is_none()) else {
                crate::vram::chosen(tried.unwrap_or(0));
                if let (Some(_),Some(p))=(&r,p) {crate::vram::report(d,p.level);}
                return r;
            };
            let _=crate::viewer::gpu_lost::poll(&d, wgpu::PollType::wait_indefinitely());
            let level=p.map_or(0,|p|p.level);
            if step>=backend::upload::STEPS {
                *short=true;
                if !crate::viewer::gpu_lost::new_look_only() {crate::vram::slow(level);}
                return None;
            }
            eprintln!("memory: map {level}: trying page step {}",step+1);
            least=step+1;
        }
    }
    /// [b159 ST3-1] The game streamed another terrain chunk of the same level in: when its packet is this one, the renderer stays and
    /// only takes the chunk's number (prepare.rs compares it before the fast path may draw). False: it has to be built.
    pub(super) fn retarget(&mut self,chunk:usize)->bool{
        let same=std::env::var_os("RAC_STUDIO_WINNER_ROOT").is_some_and(|root|same_packet(Path::new(&root),self.map_id,self.chunk,chunk));
        if same {
            eprintln!("winner: level {} chunk {} -> {chunk}: the same packet, kept",self.map_id,self.chunk);
            self.chunk=chunk;
        }
        same
    }
    #[allow(clippy::too_many_arguments)]
    fn attempt(d:&Device,q:&Queue,p:Option<&super::Preset>,trace:Option<&super::trace::Trace>,terrain:usize,views:[(&wgpu::TextureView,Option<u32>);2],charts:Option<(&wgpu::TextureView,&wgpu::Sampler)>,least:u32,tried:&mut Option<u32>)->Option<Self>{
        if mode()==0 || !d.features().contains(backend::FEATURES) || d.limits().max_storage_buffers_per_shader_stage<12 || d.limits().max_uniform_buffer_binding_size<43536{return None;}
        let p=p?;
        if !selected(p.level){eprintln!("winner: map {} uses original passes by policy",p.level);return None;}
        let (top,hits,crc)=trace?.shared();
        let Some((chunk,mut input,actors,_))=take_ahead(p.level,terrain,crc).or_else(||input(d,p,Some(crc),terrain,None)) else {
            static WARN:std::sync::Once=std::sync::Once::new();
            WARN.call_once(||eprintln!("winner: missing or invalid packet for level {}, retaining resident draws",p.level));
            WHY.store(2,std::sync::atomic::Ordering::Relaxed);
            return None;
        };
        // Applied only after the unchanged selection and packet checks.
        let role=response35::configure(p.level,&mut input);
        let mut coverage=crate::viewer::gpu::coverage::Packet::new(&input.geometry);
        crate::viewer::gpu::coverage::order_layers(&mut input.geometry,&input.room);
        coverage.round_bodies(&mut input.geometry);
        // Never issue a full legacy scene over a packet with unknown ownership.
        if crate::viewer::gpu::coverage::enabled() && !coverage.valid {
            eprintln!("winner: no matching placement table, retaining source renderer");
            return None;
        }
        if coverage.valid {
            let root=std::env::var_os("RAC_STUDIO_WINNER_ROOT");
            if crate::solid::live::on() {crate::viewer::gpu::studio_ahead::wait_for_file(p.level);}
            crate::solid::live::scenery(p.level,|k|k==terrain || root.as_ref().is_some_and(|r|same_packet(Path::new(r),p.level,terrain,k)),coverage.sum(&input.geometry),|w|coverage.bodies(&input.geometry,w));
        }
        coverage.set_down(&mut input.geometry);
        page_seams::build(&mut input.geometry);
        page_relief::smooth(&mut input.geometry);
        surfaces::log(p.level,&input.room,&input.geometry);
        // Not wanted any more: not another 1 to 2 s of work.
        if crate::viewer::gpu::studio_ahead::gone() {return None;}
        if crate::viewer::gpu::coverage::enabled(){coverage.prepare_detail(&mut input.geometry);}
        let sea=seaworld::SeaWorld::read(p.level,&coverage);
        if let Some(s)=&sea {s.strip(&coverage,&mut input.geometry);}
        // This selection is independent of the optional scenery overlay.
        input.geometry.insert("lighting_scene".into(),vec![p.level as u8]);
        if (crate::looks::get().open_swell)(p.level)>0. {
            input.room.insert("open_sea".into(),Vec::new());
        }
        let mut mesh=None;
        if let Some(set)=&trace?.scenery {
            input.geometry.insert("studio_scenery".into(),vec![p.level as u8]);
            if let Scenery::Raster(batch)=set {mesh=Some(batch.clone());}
            if mesh.is_none() && trace?.facade_only {
                input.geometry.insert("facade_only".into(),Vec::new());
                eprintln!("winner: all marked primary hits use facade material");
            }
            eprintln!("winner: shared Studio scenery on level {} ({})",p.level,
                if mesh.is_some() {"raster"} else {"query"});
        }
        // The shared renderer can change look at runtime. prepare gates the one
        // merged upload on Enhanced and particles. Keep the legacy probe separate.
        if std::env::var_os("RAC_E28_TAP").is_none() {
            let hidden = std::env::var_os("RAC_TEST_WINDOW").is_some();
            if !hidden || std::env::var("RAC_E34_RELIEF").as_deref() != Ok("0") {
                input.enable_grouped_relief();
            }
            if !hidden || std::env::var("RAC_E33_SHAPES").as_deref() != Ok("0") {
                input.enable_emissive_shapes();
            }
            // The producer and consumer share the current view's depth.
            // There is no history-based culling, even while the camera turns.
            if crate::viewer::gpu::coverage::enabled() || matches!(p.level, 8 | 10) {
                let enabled = |name| !hidden || crate::devtune::f32(name, 1.) > 0.5;
                if enabled("winner_raster_cull") {
                    input.enable_raster_culling();
                    eprintln!("winner: raster culling on map {}", p.level);
                }
                if enabled("winner_opaque_depth") {
                    input.enable_opaque_depth();
                    eprintln!("winner: opaque depth on map {}", p.level);
                }
            }
        }
        let area_strips=startup::area(p.level);
        if area_strips {
            input.enable_area_lighting();
            eprintln!("winner: area lighting enabled for map {}",p.level);
        }
        if crate::viewer::lamp_truth::on() {
            crate::viewer::gpu::studio_ahead::wait_for_file(p.level);
            if let Some(b)=input.room.get_mut("lights.bin") {lamps::known(p.level,b);}
            crate::viewer::lamp_reach::measure(p.level,&input.geometry);
        }
        if let Some(b)=input.room.get_mut("lights.bin") {lamps::hue(p.level,b);}
        let recess=recess::Recess::new(&input,role);
        let strips=lamps::Strips::read(&input.room["lights.bin"]);
        // Match the exact packet version before borrowing either immutable GPU image.
        let shared=std::array::from_fn(|i| {
            let (view,crc)=views[i];
            let bytes=input.room.get(["irradiance.bin","plates.bin"][i])?;
            let expected=crc?;
            (crc32fast::hash(bytes)==expected).then_some(view)
        });
        // Set only for the build: a packet refused before it is not a question of memory.
        let step=choose(d,p.level,&input,sea.as_ref().map_or(0,seaworld::SeaWorld::size),shared.map(|v|v.is_some()),least);
        if crate::viewer::gpu::studio_ahead::gone() {return None;}
        backend::upload::set_step(step);backend::scenery::set_taxis(crate::devtune::f32("sky_taxis",0.)>0.5);backend::scenery::set_rocks(crate::devtune::f32("rocks_indoors",0.)>0.5);
        *tried=Some(step);
        // The sea round the level is a part of the try: no room for it = the next smaller step, not an error in every picture.
        let build=|| {
            let renderer=wgpu::hal::vulkan::rac_pools::named("packet", ||
                backend::Renderer::with_currents(d,q,input,top,hits,shared,mesh,charts));
            let sea=sea.map(|s|s.build(d,q));
            let bay=if sea.is_some() {None}else{bay::Bay::load(d,q,p.level)};
            (renderer,sea,bay)
        };
        let (mut renderer,sea,bay)=if crate::viewer::gpu_errors::strict() && !crate::vram::pretended() {build()} else {
            crate::texpack::guard::guarded_text("winner: renderer setup failed, retaining resident draws",build)
                .map_err(|why|eprintln!("memory: map {} did not fit at page step {step}: {why}",p.level)).ok()?
        };
        renderer.set_idle_motion(false);
        // The unified actor response already includes room fill.
        renderer.set_actor_light(report::gain(p.level));
        let native_quads=std::env::var_os("RAC_STUDIO_RESPONSE")
            .is_some_and(|root|Path::new(&root).join(format!("{:02}.native_quads",p.level)).is_file());
        renderer.set_taa(mode()==2);
        renderer.set_linear_aa(mode()==3);
        eprintln!("winner: resident shared packet for level {}, chunk {chunk}, live rig {}, display AA {}",p.level,actors.is_some(),mode()==2);
        let shadow_map=renderer.shadow_map.as_ref().and_then(|b|trace.map(|t|
            super::trace::shadow_map::ShadowMap::new(d,b,t)));
        Some(Self {primary_frame:None,shadow_map,map_id:p.level,chunk,shown:0,renderer,coverage,recess,bay,sea,offshore:offshore::Surface::load(p.level),native_quads,optics:optic::Cache::load(p.level),visor:Default::default(),
            strips,area_strips,lamp_rows:Vec::new(),lamp_log:None,
            direct_strips:area_strips && backend::tier::current()==backend::tier::Tier::Low,
            response:response::Response::read(p.level),present:None,film:false,active:false,actors,shadows:None,ordered:Default::default()})
    }
    // Only the static ownership table is ready at handover. Moved ties still follow the frame.
    pub(in crate::viewer) fn warm_layers(&mut self, scene: &crate::viewer::Scene, q: &Queue) {
        let Some(layers) = scene.p5.as_ref().filter(|l| l.chunk == self.chunk && l.deferred()) else { return };
        self.recess.sync(scene, &self.renderer, q);
        layers.route_static(scene, &mut self.coverage, &self.renderer, q, &self.recess.draws);
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::viewer) fn record(&mut self,d:&Device,q:&Queue,enc:&mut wgpu::CommandEncoder,
        cam:&Camera,seconds:f32,far:f32,format:TextureFormat,depth:&wgpu::TextureView,allow:bool,jitter:[f32;2],scene:&crate::viewer::Scene,volumes:bool,pg:&crate::viewer::gpuskin::PropsGpu,projection_matrix:[[f32;4];4]) {
        let previous=self.active;
        if let Some(b)=&self.renderer.coverage {enc.clear_buffer(b,0,None);}
        self.active=false;
        let tex=depth.texture();
        if !allow || !far.is_finite() || far<=projection::RETAIL_NEAR || !cam.tan_half.is_finite() || cam.tan_half<=0. {
            self.renderer.reset_history();
            return;
        }
        let forward=projection::forward(cam);
        let cross=|a:[f32;3],b:[f32;3]|[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
        let right=cross(forward,cam.up);
        let length=right.iter().map(|x|x*x).sum::<f32>().sqrt();
        if crate::devtune::f32("r10_camera",0.)>0.5 &&
            (!length.is_finite() || length<1e-6 || !cam.pos.iter().chain(&jitter).all(|x|x.is_finite()) || !seconds.is_finite()) {
            self.renderer.reset_history();
            return;
        }
        if length<1e-6{return;}
        // [P85 SIZE] Calculated at the size the game draws its scene at, any shape. Over the limit: smaller, the merge enlarges it.
        let size=backend::extent::fit(tex.width(),tex.height(),f64::from(crate::devtune::f32("winner_max_pixels",3840.*2160.)));
        if wgpu::hal::vulkan::rac_pools::named("packet frame", || self.renderer.resize(d,q,size)) {
            eprintln!("winner: pictures {} x {} for a scene of {} x {}",size.0,size.1,tex.width(),tex.height());
            self.present=None;
            if self.bay.is_some() {self.bay=bay::Bay::load(d,q,self.map_id);}
            if let Some(s)=&mut self.sea {s.resized();}
        }
        let upscaled=crate::viewer::upscale::slot::active().is_some();
        self.renderer.detail=if upscaled {(self.shown as f32/size.0 as f32).clamp(1.,3.)}else{1.};
        self.renderer.set_linear_aa(mode()==3 && (!upscaled || crate::devtune::f32("winner_aa_upscaled",1.)>0.5));
        self.renderer.moved_history=crate::devtune::f32("aa_moved",0.)>0.5;
        self.renderer.distant.clear();
        let wide=if self.shown>0 {self.shown} else {size.0} as f32;
        self.recess.sync(scene,&self.renderer,q);
        if (crate::viewer::gpu::coverage::enabled() || crate::viewer::gpu::coverage::logging())
            && let Some(layers)=&scene.p5 {
            {let _s=crate::viewer::profile::span("w_route"); layers.route(scene,&mut self.coverage,&self.renderer,q,&self.recess.draws);}
            let _s=crate::viewer::profile::span("w_steps");
            if let Some(s)=&self.sea {s.clear(&mut self.coverage,layers,&self.renderer,q);}
            self.coverage.select_alternates(cam.pos,&self.renderer,q);
            self.coverage.near(layers,scene,cam.pos);
            let zoom=2.*crate::viewer::fardraw::FOCAL*cam.tan_half*tex.width() as f32/tex.height() as f32/wide;
            self.coverage.pace(crate::viewer::fardraw::on(crate::gfx::graphics().draw_q(),true),zoom,&self.renderer,q);
            layers.steps(&self.coverage,cam.pos,forward);
            crate::viewer::gpu::p5::share(&self.coverage,cam.pos,forward);
            layers.distant(&self.coverage,&mut self.renderer.distant,projection_matrix,cam.pos);
        }
        let right=right.map(|x|x/length);
        let up=cross(right,forward);
        let camera=backend::Camera{eye:cam.pos,right,up,forward,tan_half:[cam.tan_half*tex.width() as f32/tex.height() as f32,cam.tan_half],
            jitter:[jitter[0]*size.0 as f32/tex.width() as f32,jitter[1]*size.1 as f32/tex.height() as f32],seconds,occlusion:crate::devtune::f32("winner_hiz",0.)>0.5};
        if let Some((regions,first))=self.primary_frame.take() {
            self.renderer.set_primary_near(regions.project(camera,size,first));
        }
        self.coverage.pick(cam.pos,[right,up,forward],camera.tan_half);self.coverage.look_through(scene,cam.pos,[right,up,forward],camera.tan_half,&mut self.renderer,q);
        self.coverage.lod_check(cam.pos,[right,up,forward],camera.tan_half,wide,scene);
        // The game replays stencil shadows only in rooms without sun cascades.
        // Leave water with the host until the packet owns the live pool boundary.
        if self.shadows!=Some(!volumes) {
            self.renderer.set_receiver_policy(!volumes,false);
            self.shadows=Some(!volumes);
        }
        self.renderer.set_clip_planes(Some((projection::RETAIL_NEAR,far)));
        self.renderer.set_face_normals(crate::devtune::f32("winner_face_normals",1.)>0.5);self.renderer.set_sun_edge(crate::devtune::f32("sun_edge",1.)>0.5);self.renderer.set_lamp_order(crate::devtune::f32("lamp_order",1.)>0.5,crate::devtune::f32("lamp_back",0.));
        if let Some(cast)=&mut self.actors {let _s=crate::viewer::profile::span("w_cast"); cast.upload(q,&mut self.renderer,scene);}
        let stamp=passtime::open(enc,if self.actors.is_some(){"winner incl skins"}else{"static winner"});
        let sample=if crate::devtune::f32("light_sweep",0.)>=0.5
            && std::env::var("RAC_TEST_WINDOW").as_deref()==Ok("hidden")
            && std::env::var("RAC_GPU_PASSES").as_deref()==Ok("1")
            && crate::devtune::f32("lamp_order",1.)>0.5 && super::super::framecsv::on() {
            let f=super::super::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed);
            let mode=if f&1==0 {0} else {1+(((f>>1)+(f>>4)*3)&7) as u8};
            Some((f,mode))
        }else{None};
        let marks=passtime::winner_marks(d,sample);
        if marks.is_some() && let Some((_,step))=sample {self.renderer.light_sample(step);}
        self.renderer.extended_timing=marks.is_some();
        let tap=super::tap28::field();
        if tap && let Some(b)=&self.renderer.diag {q.write_buffer(b,0,bytemuck::cast_slice(&[0u32,400]));}
        if super::tap28::replay() {
            super::tap28::record32(d,q,enc,&mut self.renderer,camera,marks);
        } else { let _s=crate::viewer::profile::span("w_record"); self.renderer.record(q,enc,camera,marks); }
        if tap || super::tap28::replay() {
            let frame=self.renderer.recorded_frame_bytes().to_vec();
            super::tap28::renderer(d,enc,&self.renderer,&frame,&self.response.0);
        }
        if let Some((set,start))=marks {enc.write_timestamp(set,start+19);}
        passtime::close(enc,stamp);
        visibility_log::capture(self.map_id,d,enc,&self.renderer);
        paths::capture(d,enc,&self.renderer,&self.coverage);
        if let Some(b)=&mut self.bay { b.draw(d,q,enc,&self.renderer,&camera,far,scene); }
        if let Some(s)=&mut self.sea { s.draw(d,q,enc,&self.renderer,&camera,far,&self.response.0,scene); }
        if !previous {eprintln!("winner: replacing opaque room, ties and layers, eye {:?}, far {far}, jitter {jitter:?}",cam.pos);}
        let key=(format,tex.format(),tex.sample_count(),tex.width(),tex.height());
        if self.present.as_ref().is_none_or(|p|p.key!=key) {
            self.present=Some(Present::new(d,&self.renderer,key,mode()==2,&self.response));
        }
        if let Some(p)=&self.present {p.planes(q,&projection_matrix,projection::RETAIL_NEAR,far);p.air(q,&self.response,if self.film {0.}else{1.});}
        if !self.ordered.offshore && !self.ordered.no_sea && let Some(surface)=&mut self.offshore {
            surface.update(d,q,pg,&self.renderer.depth,key,&camera,far);
        }
        self.active=true;
    }
    pub(in crate::viewer) fn active(&self)->bool {self.active}
    pub(in crate::viewer) fn plant_depth(&self)->Option<(&wgpu::TextureView,&wgpu::Buffer,[u32;2])> {
        if !self.active || self.bay.is_some() || self.sea.is_some() {return None;}
        let p=self.present.as_ref()?;
        if self.renderer.size()!=(p.key.3,p.key.4) {return None;}
        Some((&self.renderer.depth,&p.plane,[p.key.3,p.key.4]))
    }
    pub(in crate::viewer) fn covered(&self,slot:usize)->bool{
        self.active && self.actors.as_ref().is_some_and(|c|c.covered(slot))
    }
    pub(in crate::viewer) fn prime_sky(&self,pass:&mut wgpu::RenderPass<'_>,joined:bool)->bool {
        if !self.active || crate::devtune::f32("winner_sky",1.)<0.5{return false;}
        if let Some(p)=&self.present {
            if joined {p.draw(pass);} else {p.prime(pass);}
            return true;
        }
        false
    }
    pub(in crate::viewer) fn merge(&self,pass:&mut wgpu::RenderPass<'_>,world:&wgpu::BindGroup,joined:bool)->bool{
        if !self.active{return false;}
        let Some(p)=&self.present else{return false};
        if crate::devtune::f32("winner_report",0.)>=2. {
            eprintln!("winner merge: field {} chunk {}",crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed),self.chunk);
        }
        // The separate sea composites over both sky and land in either mode.
        if !joined {p.draw(pass);}
        if !self.ordered.offshore && !self.ordered.no_sea && let Some(surface)=&self.offshore {surface.draw(pass,world);}
        true
    }
}

/// [P85 FIRST START] The ordered glass of `boot`, next to the material sets.
pub(in crate::viewer) fn optic_ahead(d:&Device,maker:&crate::viewer::gpu::moby_fire::PropsMaker,base:&crate::viewer::metalpipe::Pipes<[wgpu::RenderPipeline;2]>) {
    if startup::active(d) {optic::boot(d,maker,base);}
}

pub(in crate::viewer) fn boot(g:&crate::viewer::Gpu,src:&str) {
    if !startup::active(&g.device) { return; }
    if g.p5_pipeline.is_some() {
        let key=(g.config.format,g.depth_format,crate::viewer::targets::msaa(),1,1);
        let _=present::programs(&g.device,key);
        if src.contains("fn vs_offshore(") && src.contains("fn fs_offshore(") {
            let _=offshore::programs(&g.device,&g.props_gpu,key);
        }
        bay::boot(&g.device);
        startup::common(&g.device);
    }
    if src.contains("fn fs_visor(") {let _=super::visor::programs(&g.device,&g.props_gpu.maker);}
    // prepare_native_level can warm a loaded glass cache even without a P5 batch.
    if src.contains("fn fs_optic_source(") && src.contains("fn fs_optic_b(") {
        optic::boot(&g.device,&g.props_gpu.maker,&g.props_gpu.moby_pipelines);
    }
}
