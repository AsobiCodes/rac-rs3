//! Build only programs here. World geometry, animation, textures and bindings
//! stay with their normal scene loaders. Consult the same manifest as the draw.
use super::{backend, response35, selected};
use super::super::{profile, trace};
use crate::viewer::{registry, Gpu};
use backend::programs::{self, Room};
use std::path::Path;
use wgpu::Device;

pub(super) fn area(level:usize) -> bool { matches!(level,12|21) }

pub(super) fn active(d:&Device) -> bool {
    super::requested() && trace::enabled(d) && d.features().contains(backend::FEATURES)
        && d.limits().max_storage_buffers_per_shader_stage>=12
        && d.limits().max_uniform_buffer_binding_size>=43536
}

pub(in crate::viewer) fn families(d:&Device) -> Vec<usize> {
    if !active(d) || crate::devtune::f32("winner_family",1.)<=0.5 {return Vec::new();}
    let Some(profile)=profile() else {return Vec::new();};
    let mut families:Vec<_>=profile.presets.values().filter(|p|selected(p.level))
        .map(|p|p.family as usize).collect();
    families.sort_unstable();
    families.dedup();
    families
}

pub(super) fn common(d:&Device) {
    programs::install(programs::Factories {
        shader:registry::shader, compute:registry::compute, render:registry::render,
    });
    programs::liquid(crate::viewer::liquid::source());
    programs::common(d);
    if std::env::var("RAC_CAST_MAP").is_ok_and(|s|matches!(s.as_str(),"1"|"2")) {
        trace::shadow_map::boot(d);
    }
}

/// [P85 FIRST START] The scene lighting variants of every map as a file of our own in the look folder: `--prepare` can then begin before the light
/// data of the maps is there. A line: light_id scenery raster l01 world area (numbers, 0 / 1). `RAC_SHADER_ROOMS=1` prints these lines from the data.
fn listed(quality:u32) -> Option<Vec<Room>> {
    if std::env::var_os("RAC_SHADER_ROOMS").is_some() {return None;}
    let file=std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_DIR")?).join("shader_rooms.txt");
    let Ok(text)=std::fs::read_to_string(file) else {
        crate::refused::look("shader_rooms.txt","the scene lighting list comes from the maps that are already there");
        return None;
    };
    let mut rooms=read_rooms(&text);
    rooms.retain(|r|!r.scenery || quality>=2);
    (!rooms.is_empty()).then_some(rooms)
}

/// The same file's lines `optic FAMILY`: scene families with ordered glass. None = no file, ask the data.
pub(super) fn listed_optic() -> Option<Vec<usize>> {
    if std::env::var_os("RAC_SHADER_ROOMS").is_some() {return None;}
    let file=std::path::PathBuf::from(std::env::var_os("RAC_STUDIO_DIR")?).join("shader_rooms.txt");
    Some(std::fs::read_to_string(file).ok()?.lines().filter_map(|l|l.trim().strip_prefix("optic ")?.trim().parse().ok()).collect())
}

fn read_rooms(text:&str) -> Vec<Room> {
    text.lines().filter_map(|l| {
        let n:Vec<u8>=l.split_whitespace().map_while(|w|w.parse().ok()).collect();
        let [light_id,scenery,raster,l01,world,area]=n[..] else {return None};
        Some(Room{light_id,facade_only:false,scenery:scenery!=0,raster:raster!=0,l01:l01!=0,world:world!=0,area:area!=0,no_hall:false})
    }).collect()
}

// Read only the light header. A chunk or a station can override the default table.
fn lighting_prefix(path:&Path,fixed:bool,fold:bool) -> (bool,bool) {
    if !fixed && !fold {return (false,false);}
    let Ok(tag)=crate::slim::part(path,1038*16,16) else {return (false,false)};
    (fixed && tag==bytemuck::cast_slice::<f32,u8>(&[7.,234.,1.,88.]),
     fold && programs::hall::absent(&tag))
}

// The six-column first-start list can precede extraction. Keep its dynamic
// fallback unless a real room header proves otherwise. A map with mixed
// chunk headers needs both pipelines, even when it has just one list entry.
fn listed_halls(rooms:Vec<Room>, known:&std::collections::BTreeSet<Room>) -> Vec<Room> {
    let mut warm=Vec::with_capacity(rooms.len());
    for r in rooms {
        let mut folded=false;
        let mut dynamic=false;
        for variant in known.iter().filter(|v|v.light_id==r.light_id && v.l01==r.l01) {
            if variant.no_hall {folded=true;} else {dynamic=true;}
        }
        if !folded || dynamic {warm.push(r);}
        if folded {warm.push(Room{no_hall:true,..r});}
    }
    warm
}

pub(in crate::viewer) fn rooms(g:&Gpu) -> Vec<Room> {rooms_on(&g.device,g.p5_pipeline.is_some())}
/// `scenes`: the scene pipeline is made too.
pub(in crate::viewer) fn rooms_on(d:&Device,scenes:bool) -> Vec<Room> {
    let mut rooms=base_rooms(d,scenes);
    // Warm both because the six-column list can precede extraction.
    // The bound immutable attributes alone select a variant at draw time.
    if crate::devtune::f32("facade_only",0.)>0.5 {
        for i in 0..rooms.len() {
            let r=rooms[i];
            if r.scenery && !r.raster { rooms.push(Room{facade_only:true,..r}); }
        }
    }
    rooms
}
fn base_rooms(d:&Device,scenes:bool) -> Vec<Room> {
    if !active(d) || !scenes || std::env::var_os("RAC_E28_TAP").is_some() {
        return Vec::new();
    }
    let Some(profile)=profile() else { return Vec::new() };
    let fold=programs::hall::enabled();
    let named=listed(profile.quality);
    if named.is_some() && !fold {return named.unwrap_or_default();}
    let Some(dir)=std::env::var_os("RAC_STUDIO_WINNER_ROOT") else {return named.unwrap_or_default()};
    let dir=Path::new(&dir);
    let mut roots=vec![dir.to_owned()];
    if dir.ends_with("winner19") {
        if let Some(chunks)=dir.parent().and_then(|p|std::fs::read_dir(p.join("chunk19")).ok()) {
            roots.extend(chunks.flatten().filter(|x|x.file_name().to_string_lossy().parse::<usize>().is_ok())
                .map(|x|x.path()));
        }
    }
    let mut all=std::collections::BTreeSet::new();
    let raster=std::env::var("RAC_L03").as_deref()==Ok("2");
    let with_set=raster || std::env::var("RAC_L03").map_or(true,|x|x=="1");
    let fixed=std::env::var("RAC_L01").as_deref()==Ok("1");
    for p in profile.presets.values().filter(|p|selected(p.level)) {
        let Ok(light_id)=u8::try_from(p.level) else { continue };
        let mut flags=vec![lighting_prefix(&p.dir.join("lights.bin"),fixed,fold)];
        if fixed || fold {
            for root in &roots {
                if let Some(packet)=super::packet::folder(root,p.level) {
                    let path=packet.join("lights.bin");
                    if crate::slim::is_file(&path) {flags.push(lighting_prefix(&path,fixed,fold));}
                }
            }
        }
        for (l01,no_hall) in flags {
            let base=Room {light_id,facade_only:false,scenery:false,raster:false,l01,no_hall,
                world:response35::uses_world(p.level),area:area(p.level)};
            // A packet can be shared with a chunk lacking scene hits.
            all.insert(base);
            if with_set && profile.quality>=2 && p.family==1 {
                all.insert(Room{scenery:true,raster,..base});
            }
        }
    }
    if let Some(rooms)=named {return listed_halls(rooms,&all);}
    if std::env::var_os("RAC_SHADER_ROOMS").is_some() {
        for r in &all {
            let n=[r.light_id,r.scenery as u8,r.raster as u8,r.l01 as u8,r.world as u8,r.area as u8];
            eprintln!("shader room: {}",n.map(|v|v.to_string()).join(" "));
        }
    }
    all.into_iter().collect()
}

/// The same work as `common` and `warm` before their turn, on this thread and a few more: nothing is counted, `warm` finds everything there.
pub(in crate::viewer) fn ahead(d:&Device, rooms:&[Room]) {
    common(d);
    let next=std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let drain=|| while let Some(&room)=rooms.get(next.fetch_add(1,std::sync::atomic::Ordering::Relaxed)) {programs::room(d,room);};
        for i in 1..4.min(rooms.len()) {
            if std::thread::Builder::new().name(format!("shader-ahead-{i}")).spawn_scoped(scope,drain).is_err() {break;}
        }
        drain();
    });
}

pub(in crate::viewer) fn warm(d:&Device, rooms:&[Room]) {
    // [P85 FIRST START] Several maps at once: each is a few seconds of the driver's time in a first start.
    let next=std::sync::atomic::AtomicUsize::new(0);
    let threads=std::thread::available_parallelism().map_or(2,|n|n.get()/2).clamp(1,8).min(rooms.len().max(1));
    std::thread::scope(|scope| {
        let drain=|| while let Some(&room)=rooms.get(next.fetch_add(1,std::sync::atomic::Ordering::Relaxed)) {
            programs::room(d,room);
            registry::step("scene lighting");
        };
        for i in 1..threads {
            if std::thread::Builder::new().name(format!("shader-room-{i}")).spawn_scoped(scope,drain).is_err() {break;}
        }
        drain();
    });
}

/// The maps left for the time after the start. A map entered earlier builds its own while it loads.
pub(in crate::viewer) fn later(d:&Device, rooms:Vec<Room>) {
    for room in rooms {
        let device=d.clone();
        let mut key=format!("room/{}/{}",room.light_id,u8::from(room.scenery));
        if room.facade_only {key.push_str("/facade");}
        crate::viewer::metalpipe::boot::groups::add_later(d,key,move||{
            if crate::devtune::f32("room_wait",0.) > 0.5 {
                programs::room_when(&device,room,crate::viewer::build_gate::spare_room_time)
            } else {
                programs::room(&device,room);
                true
            }
        });
    }
}
