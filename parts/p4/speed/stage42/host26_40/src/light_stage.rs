//! Separate lamp tracing from the resolve without changing the preset.
//! Only inline lighting is eligible. A moving-light field or an existing
//! separate lighting job always takes priority.
use super::{Buffer, BufferUsages, Device, alloc, extent, full_light};

fn bytes()->u64 { u64::from(extent::w())*u64::from(extent::h())*32 }

pub(super) fn enabled(d:&Device,scene:Option<u8>)->bool {
    scene.is_some() && crate::programs::geology::tuned("light_stage",0.) > 0.5
        && !full_light::enabled(d,scene)
        && ["RAC_CAST_MAP","RAC_LIGHT_CACHE","RAC_LAMP_QUEUE","RAC_E28_TAP",
            "RAC_SPLIT_CONTACT","RAC_R10_LAMP_Z","RAC_VIS_GRID","RAC_WGSL_DIR"]
            .iter().all(|k|std::env::var_os(k).is_none())
        && d.limits().max_buffer_size>=bytes()
        && u64::from(d.limits().max_storage_buffer_binding_size)>=bytes()
        && d.limits().max_storage_buffers_per_shader_stage>=8
        && d.limits().max_bindings_per_bind_group>33
}

pub(super) fn create(d:&Device)->Buffer {
    let n=bytes();
    eprintln!("winner: separate native light and resolve {n} bytes");
    alloc(d,n,BufferUsages::STORAGE)
}

pub(super) fn adapt(text:&mut String) {
    full_light::native(text);
    // Keep the receiver tests in shade on both entries. The rig initializer
    // must run in every lane, including the padding beyond the last pixel.
    for (from,to) in [
        ("fn shade(id:vec3u,actors:bool,metalOn:bool){",
         "fn shade(id:vec3u,actors:bool,metalOn:bool){if(any(id.xy>=textureDimensions(gb))){return;}"),
        ("let address=id.x+id.y*2560u;","let address=id.x+id.y*textureDimensions(gb).x;"),
        ("grNear=fullLit.ink[address].w;","grNear=localPairs[address].ink.w;"),
    ] {
        assert_eq!(text.matches(from).count(),1,"local light source {from}");
        *text=text.replacen(from,to,1);
    }
    let entries=include_str!("../light_stage.wgsl");
    text.push('\n');
    if text.contains("fn l01_prepare(") {
        text.push_str(&entries.replace("writing=true;","l01_prepare(id);writing=true;"));
    } else { text.push_str(entries); }
}
