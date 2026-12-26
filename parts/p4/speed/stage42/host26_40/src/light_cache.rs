//! Optional reuse of invariant local illumination. The room buffer, its
//! subcell index and the static mask are immutable for this Renderer. Keep
//! emitted lights, sunlight and local AO on the live path every frame.
use super::{Device,Buffer,BufferUsages,alloc};
const BYTES:u64=2560*1440*32;

pub(super) fn enabled(device:&Device)->bool {
    std::env::var("RAC_LIGHT_CACHE").as_deref()==Ok("1") &&
    std::env::var_os("RAC_E28_TAP").is_none() &&
    std::env::var_os("RAC_R10_LAMP_Z").is_none() &&
    !super::enabled() && device.limits().max_buffer_size>=BYTES &&
    u64::from(device.limits().max_storage_buffer_binding_size)>=BYTES &&
    device.limits().max_storage_buffers_per_shader_stage>=8 &&
    device.limits().max_bindings_per_bind_group>=32
}

pub(super) fn create(device:&Device)->Option<[Buffer;3]> {
    enabled(device).then(||{
        eprintln!("winner: local light cache active, {} bytes",BYTES*3);
        std::array::from_fn(|_|alloc(device,BYTES,BufferUsages::STORAGE))
    })
}

pub(super) fn adapt(text:&mut String) {
    let source=include_str!("../light_cache.wgsl");
    let patches=[
        ("let lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));",
         "let lightfield=lcLights(p,pos,n,v,base,m.x,m.z,m.y,actors);"),
        (" if(p.z>=anchor.z+.69){return 1.;}",
         " if(p.z>=anchor.z+.69){lcSafe=lcSafe && p.z>=anchor.z+.82;return 1.;}"),
        (" if(distance(p+span*ray,anchor)>=1.38+span*strip.w){return 1.;}",r#"
 let separation=distance(p+span*ray,anchor);
 if(separation>=1.38+span*strip.w){
    let shift=.26+.13*abs(strip.w)/max(length(ray),.01);
    lcSafe=lcSafe && separation>1.38+span*strip.w+shift;
    return 1.;
 }
 lcSafe=false;"#),
    ];
    for (from,to) in patches {
        assert_eq!(text.matches(from).count(),1,"local lighting cache contract {from}");
        *text=text.replacen(from,to,1);
    }
    text.push('\n');
    text.push_str(source);
}
