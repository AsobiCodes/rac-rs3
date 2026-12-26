//! One-time accounting of the final packet after static supplements and
//! live reservations. Excludes render targets, the OS, padding and host art.
use super::backend::Data;
pub(super) fn packet(level:usize,g:&Data){
    let bytes=|s:&str|g.get(s).map_or(0,|v|v.len());
    let scene=bytes("bank0")+bytes("bank1")+bytes("bank2");
    let cast=bytes("skin_bank0")+bytes("skin_bank1")+bytes("skin_bank2");
    let mask=bytes("mask");
    eprintln!("winner texture bytes: level={level} scenery={scene} actors={cast} masks={mask} total={}",scene+cast+mask);
    if let (Some(skin),Some(count))=(g.get("skin"),g.get("skin_count")){
        let n=bytemuck::cast_slice::<u8,u32>(count)[0] as usize;
        let mut pages=std::collections::BTreeMap::new();
        for v in bytemuck::cast_slice::<u8,f32>(skin).chunks_exact(16).take(n){
            if v[10]+v[11]+v[12]<=0. {continue;}
            let key=(v[3] as usize,v[13] as u32);
            *pages.entry(key).or_insert(0usize)+=1;
        }
        let flags=&bytemuck::cast_slice::<u8,u32>(&g["style"])[48..];
        for ((page,joint),vertices) in pages{
            let flag=flags.get(page).copied().unwrap_or_default();
            eprintln!("winner rig page: page={page} joint={joint} flags={flag} vertices={vertices}");
        }
    }
}
pub(super) fn gain(level:usize)->[f32;3]{
    let Some(dir)=std::env::var_os("RAC_STUDIO_RESPONSE") else{return [1.;3]};
    let path=std::path::Path::new(&dir).join(format!("{level:02}.actors"));
    let Ok(s)=std::fs::read_to_string(path) else{return [1.;3]};
    let Ok(values)=s.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>,_>>() else{return [1.;3]};
    if values.len()==3 && values.iter().all(|v|v.is_finite() && (0.5..=2.).contains(v)){
        eprintln!("winner actor gain {values:?}");
        [values[0],values[1],values[2]]
    }else{[1.;3]}
}
