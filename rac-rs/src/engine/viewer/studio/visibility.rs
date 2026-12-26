//! Lifetime is exactly one Trace. Replacing the level also drops all cached
//! visibility. A moving BLAS is never part of a persistent answer.
const SIZE:u64=2560*1440*2*48;
pub(super) fn on(d:&wgpu::Device)->bool {
    super::deferred::on(d) && super::receiver::on(d) && crate::devtune::f32("studio_visibility",0.)>0.5
        && d.limits().max_buffer_size>=SIZE && d.limits().max_storage_buffer_binding_size as u64>=SIZE
}
pub(super) fn layout()->wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry{binding:20,count:None,visibility:wgpu::ShaderStages::FRAGMENT,
        ty:wgpu::BindingType::Buffer{ty:wgpu::BufferBindingType::Storage{read_only:false},has_dynamic_offset:false,min_binding_size:None}}
}
pub(super) fn buffer(d:&wgpu::Device)->Option<wgpu::Buffer> {
    on(d).then(||d.create_buffer(&wgpu::BufferDescriptor{label:Some("immutable room visibility"),
        size:SIZE,usage:wgpu::BufferUsages::STORAGE,mapped_at_creation:false}))
}
pub(super) fn source(s:&mut String) {
    let Some(a)=s.find("fn st_shadow(") else{return};
    let Some(b)=s[a..].find("\n}") else{return};
    let mut body=s[a..a+b].to_owned();
    for (from,to) in [
        ("let lit=st_clear(p,ray,bias,3u);","sv_begin(p,ray,strip); let lit=sv_sample(p,ray,bias,0u);"),
        ("return lit;","return sv_end(lit);"),
        ("sum+=st_clear(p,ray+extent,bias,3u);","sum+=sv_sample(p,ray+extent,bias,j+1u);"),
        ("return sum/f32(total);","return sv_end(sum/f32(total));"),
    ] {
        if body.matches(from).count()!=1{return;}
        body=body.replace(from,to);
    }
    s.replace_range(a..a+b,&body);
    *s=s.replace("// DG_CACHE","sv_live=true;");
    s.push_str(include_str!("visibility.wgsl"));
    eprintln!("studio: immutable room visibility cache, 2 groups");
}
