//! Screen-space receiver pass. Only the opted-in studio path adds this binding.
//! No old depth or history, no approximation. An unmatched sample traces normally.
use wgpu::{BufferUsages as Use, ShaderStages as Stage};
pub(in crate::viewer) fn fades()->bool {
    cfg!(feature="scene-winner") && crate::devtune::f32("studio_fade_contact",0.)>0.5
        && crate::devtune::f32("studio_deferred",0.)<=0.5
}
fn size()->u64 {if fades(){16+2560*1440*32}else{2560*1440*48}}

pub(in crate::viewer) fn on(device: &wgpu::Device) -> bool {
	super::trace::enabled(device) && device.limits().max_storage_buffer_binding_size as u64 >= size()
        && device.limits().max_buffer_size >= size() && (fades() || super::deferred::on(device) || crate::devtune::f32("studio_screen", 0.) > 0.5)
		&& !super::trace::meter::on()
}
pub(super) fn buffer(device: &wgpu::Device) -> Option<wgpu::Buffer> {
	on(device).then(|| device.create_buffer(&wgpu::BufferDescriptor {
		label: Some("receiver results"), size: size(), usage: Use::STORAGE | Use::COPY_DST, mapped_at_creation: false,
	}))
}
pub(super) fn layout() -> wgpu::BindGroupLayoutEntry {
	wgpu::BindGroupLayoutEntry {
		binding: 19, count: None, visibility: Stage::FRAGMENT,
		ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false },
			has_dynamic_offset: false, min_binding_size: None },
	}
}
pub(super) fn source(s: &mut String) {
	if fades() {
        let marker="near=st_close(i.w+g*select(.008,.003,m.actor>.0),g,m.actor);";
        let result="return vec4<f32>(moby_rgb(i, c), ra);";
        if s.matches(marker).count()==1 && s.contains("fn fs_moby_a(") && s.contains(result) {
            let at=s.find("fn fs_moby_a(").unwrap();
            let pos=at+s[at..].find(result).unwrap();
            s.insert_str(pos,"rx_ordered=true; ");
            *s=s.replacen(marker,&marker.replace("st_close(","rx_contact("),1);
            let source=include_str!("fade_contact.wgsl");
            if super::trace::meter::fallback() {
                s.push_str("\n@group(0) @binding(18) var<storage,read_write> rx_meter:array<atomic<u32>>;\n");
                let extra=source.replace("let xy=vec2u(st_pixel);",r#"let xy=vec2u(st_pixel);
    let at=((xy.x&63u)+64u*(xy.y&63u))*8u;
    if(rx_ordered){atomicAdd(&rx_meter[at],1u);}
    if(rx_ordered && actor>.05){atomicAdd(&rx_meter[at+1u],1u);}"#)
                    .replace("let hit=rx.data[rx_index(xy)];",r#"let hit=rx.data[rx_index(xy)];
        atomicAdd(&rx_meter[at+2u],1u);
        if(hit.origin.w==1.){atomicAdd(&rx_meter[at+3u],1u);}
        if(all(bitcast<vec4u>(hit.origin)==bitcast<vec4u>(vec4f(point,1.)))){atomicAdd(&rx_meter[at+4u],1u);}
        if(all(bitcast<vec3u>(hit.norm.xyz)==bitcast<vec3u>(g))){atomicAdd(&rx_meter[at+5u],1u);}
        if(hit.origin.w==1. && distance(hit.origin.xyz,point)<.00025){atomicAdd(&rx_meter[at+7u],1u);}"#)
                    .replace("return hit.norm.w;","atomicAdd(&rx_meter[at+6u],1u); return hit.norm.w;");
                s.push_str(&extra);
            } else { s.push_str(source); }
            return;
        }
        panic!("studio_fade_contact requires the matching High shader source");
    }
    // rx_saved is private to the fragment and initialized before at_shade.
	*s = s.replace("let near=st_close(i.w+g*select(.008,.003,m.actor>.0),g,m.actor);",
		"var near=rx_saved.x; if(near<0.){near=st_close(i.w+g*select(.008,.003,m.actor>.0),g,m.actor);}")
		.replace("var contact=1.;", "rx_saved=rx_read(i.w,g,m.actor,at_row(i),aux); var contact=1.;")
		.replace("vis=at_sun(i.w,l,select(g,-g,ng<.0),m.actor,at_row(i));",
			"vis=rx_saved.y; if(vis<0.){vis=at_sun(i.w,l,select(g,-g,ng<.0),m.actor,at_row(i));}");
	s.push_str(include_str!("receiver.wgsl"));
}
