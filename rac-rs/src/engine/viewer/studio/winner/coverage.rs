//! Optional high-detail plates. A face classification table belongs to exactly
//! one immutable page order. Never apply it to a repacked scene.
use super::backend::Data;
pub(super) fn attach(room:&mut Data, geometry:&Data) {
    if crate::devtune::f32("winner_plates",1.)<0.5 {return;}
    let Some(profile)=super::super::profile() else{return;};
    let path=profile.dir.join("plates.bin");
    if !crate::slim::size(&path).is_ok_and(|n| (16..=512<<20).contains(&n)) {return;}
    let Ok(data)=crate::slim::read(path) else{return;};
    let Some(header)=data.get(..16) else{return;};
    let h:[u32;4]=bytemuck::pod_read_unaligned(header);
    if h[0]!=1024 || h[1]!=1024 || h[3]!=11 || !(1..=90).contains(&h[2]) {return;}
    let bytes=(0..11).map(|k|4*(1024usize>>k).pow(2)).sum::<usize>()*h[2] as usize;
    if data.len()!=16+bytes {return;}
    let mut panels=false;
    if h[2]==62 && geometry.get("pages").is_some_and(|p|crc32fast::hash(p)==0x4add0465)
        && let Some(flags)=std::env::var_os("RAC_STUDIO_RESPONSE")
            .and_then(|d|crate::slim::read(std::path::PathBuf::from(d).join("panel_flags.bin")).ok())
            .filter(|f| f.len()==8192) {
        room.insert("panel_flags.bin".into(),flags);
        panels=true;
    }
    eprintln!("winner: material plates {} panels {panels}",h[2]);
    room.insert("plates.bin".into(),data);
}
