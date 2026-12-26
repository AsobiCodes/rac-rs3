//! Shared conservative shadow map. Each column has 32 depth layers.
//! Entries 1..4 cover power-of-two squares starting at every possible cell.
use super::{Device,Buffer,BufferUsages,alloc};
pub(super) fn enabled(d:&Device)->bool {
    std::env::var("RAC_CAST_MAP").is_ok_and(|x|matches!(x.as_str(),"1"|"2")) &&
    ["RAC_E28_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"].iter().all(|s|std::env::var_os(s).is_none()) &&
    d.limits().max_bindings_per_bind_group>32 && d.limits().max_storage_buffers_per_shader_stage>=8
}
pub(super) fn create(d:&Device)->Option<Buffer>{
    enabled(d).then(||alloc(d,(8+5*1024)*4,BufferUsages::STORAGE|BufferUsages::COPY_DST))
}
pub(super) fn adapt(text:&mut String){
    let sample=std::env::var("RAC_CAST_MAP").as_deref()==Ok("2");
    let at="    out.lo=min(out.lo,lo);";
    assert_eq!(text.matches(at).count(),1);
    *text=text.replacen(at,r#"    let ta=max(0.,max(start.x,max(start.y,start.z))-.0005);
    let tb=min(1.,min(stop.x,min(stop.y,stop.z))+.0005);
    if(ta<=tb && smEmpty(max(lo,min(ta*a,tb*a)),min(hi,max(ta*b,tb*b)),p)){continue;}
    out.lo=min(out.lo,lo);"#,1);
    if sample{
        let at=" return max(max(a.x,a.y),a.z)<=min(min(z.x,z.y),z.z)+.0001;";
        assert_eq!(text.matches(at).count(),1);
        *text=text.replace("fn grOne(box:GrBox,ray:vec3f)","fn grOne(box:GrBox,ray:vec3f,p:vec3f)")
            .replace("grOne(cover,delta)","grOne(cover,delta,p)")
            .replacen(at,r#" let near=max(max(a.x,a.y),a.z);
 let far=min(min(z.x,z.y),z.z);
 if(near>far+.0001){return false;}
 let u=ray*max(0.,near-.0005);let v=ray*min(1.,far+.0005);
 return !smEmpty(min(u,v),max(u,v),p);"#,1);
    }
    text.push('\n');
    text.push_str(include_str!("../shadow_map.wgsl"));
}
