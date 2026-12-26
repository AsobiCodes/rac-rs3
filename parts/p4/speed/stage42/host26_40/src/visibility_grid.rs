//! Same-frame samples of the existing visibility functions. The grid pass
//! shades those pixels completely. All other pixels still run the original
//! material evaluation, static ray queries and per-pixel light selection.
use super::{Device,Buffer,BufferUsages,alloc};
pub(super) fn spacing(d:&Device)->Option<u32>{
    if ["RAC_CAST_MAP","RAC_LIGHT_CACHE","RAC_LAMP_QUEUE","RAC_E28_TAP","RAC_SPLIT_CONTACT","RAC_R10_LAMP_Z"]
        .iter().any(|key|std::env::var_os(key).is_some()){return None;}
    let n=match std::env::var("RAC_VIS_GRID").ok()?.as_str(){"2"=>2,"4"=>4,_=>return None};
    let size=bytes(n);
    let l=d.limits();
    (l.max_buffer_size>=size && u64::from(l.max_storage_buffer_binding_size)>=size &&
        l.max_storage_buffers_per_shader_stage>=8 && l.max_bindings_per_bind_group>33).then_some(n)
}

fn bytes(n:u32)->u64{u64::from(2560*1440/n/n)*112}
pub(super) fn create(d:&Device,n:u32)->Buffer{
    eprintln!("winner: same-frame visibility grid spacing {n}, {} bytes",bytes(n));
    alloc(d,bytes(n),BufferUsages::STORAGE)
}

pub(super) fn adapt(text:&mut String,n:u32) {
    for (from,to) in [
        ("fn shade(id:vec3u,actors:bool,metalOn:bool){",
         "fn shade(id:vec3u,actors:bool,metalOn:bool){if(!actors && vgBegin(id.xy)){return;}"),
        ("let contact=grLamp(pos+n*.008,wRay,b,seed);",
         "let contact=vgLamp(k,pos,n,wRay,b,seed);"),
        ("grContact(p,pos,grPlane,grDist)","vgNear(p,pos,grPlane,grDist)"),
    ]{
        assert_eq!(text.matches(from).count(),1,"visibility grid contract {from}");
        *text=text.replacen(from,to,1);
    }
    text.push_str(&format!("\nconst VG_STEP:u32={n}u;\n"));
    text.push_str(include_str!("../visibility_grid.wgsl"));
}
