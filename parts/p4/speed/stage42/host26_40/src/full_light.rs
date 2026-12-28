//! Separate incident-light dispatch. The default retains full-resolution
//! light and contact samples. The moving-field modes share only this frame.
use super::{Device,Buffer,BufferUsages,alloc,extent};
#[path="transmission.rs"]
mod transmission;
fn size()->u64 {
    match transmission::spacing() {
        Some(step)=>u64::from(extent::w().div_ceil(step))*u64::from(extent::h().div_ceil(step))*48,
        None=>2560*1440*28,
    }
}
#[path="soft_area.rs"]
mod soft_area;
pub(super) fn enabled(d:&Device,scene:Option<u8>)->bool{
    let requested=std::env::var("RAC_FULL_LIGHT").unwrap_or_default();
    let selected=requested=="1" || requested.strip_prefix("maps=").is_some_and(|ids|
        scene.is_some_and(|k|ids.split(',').any(|s|s.trim().parse::<u8>()==Ok(k))));
    selected &&
    ["RAC_CAST_MAP","RAC_LIGHT_CACHE","RAC_LAMP_QUEUE","RAC_E28_TAP","RAC_SPLIT_CONTACT",
     "RAC_R10_LAMP_Z","RAC_VIS_GRID"].iter().all(|key|std::env::var_os(key).is_none()) &&
    d.limits().max_buffer_size>=size() && u64::from(d.limits().max_storage_buffer_binding_size)>=size() &&
    d.limits().max_storage_buffers_per_shader_stage>=8 && d.limits().max_bindings_per_bind_group>33
}

pub(super) fn create(d:&Device)->Buffer{
    let bytes=size();
    if transmission::spacing().is_none(){eprintln!("winner: native per-pixel lighting dispatch {bytes} bytes");}
    else{eprintln!("winner: moving light buffer {bytes} bytes");}
    alloc(d,bytes,BufferUsages::STORAGE)
}

pub(super) fn adapt(text:&mut String) {
    if let Some(step)=transmission::spacing(){transmission::adapt(text,step);return;}
    native(text);
    text.push('\n');
    text.push_str(include_str!("../full_light.wgsl"));
    if std::env::var("RAC_LIGHT_FILTER").as_deref()==Ok("4"){soft_area::adapt(text);}
}

pub(super) fn native(text:&mut String) {
    for (from,to) in [
        ("let lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));",r#"let address=id.x+id.y*2560u;
 var lightfield:Incident;
 if(writing || actors){
  lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));
 }else{lightfield=readFull(address);}"#),
        ("grNear=mix(grContact(p,pos,grPlane,grDist),light.y,smoothstep(8.,14.,z));",r#"if(writing){
   grNear=mix(grContact(p,pos,grPlane,grDist),light.y,smoothstep(8.,14.,z));
  }else{grNear=fullLit.ink[address].w;}"#),
        ("let ao=grNear*terrainAO*mix(.55,1.,bounce.w);",r#"if(writing){saveFull(address,lightfield,grNear);return;}
 let ao=grNear*terrainAO*mix(.55,1.,bounce.w);"#),
    ]{
        assert_eq!(text.matches(from).count(),1,"full lighting contract {from}");
        *text=text.replacen(from,to,1);
    }
}
