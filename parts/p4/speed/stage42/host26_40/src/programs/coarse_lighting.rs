//! Experimental same-frame shadow sharing for the native compute passes.
//! All adaptations happen after the alternate emitter and depth recipes.
use super::geology::tuned;

const SHADE:&str="fn shade(id:vec3u,actors:bool,metalOn:bool){";
const PAGE:&str="let slot=g.w&4095u;";
const CONTACT:&str="fn grContact(px:vec2i,pos:vec3f,gn:vec3f,dst:f32)->f32{";
const CALL:&str="coarseBlocked(p,pos,n,w,seg.w,i)";
const CUTOFF:&str="if(max(incident.r,max(incident.g,incident.b))<.00012){continue;}";

pub(super) fn adapt(d:&wgpu::Device,text:&mut String) {
    let mode=tuned("coarse_lighting",0.);
    if !(mode>=0.5) || text.contains("fn e28row(")
        || ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().any(|k|std::env::var_os(k).is_some())
    { return; }
    let adapter=d.adapter_info();
    if !d.features().contains(wgpu::Features::SUBGROUP)
        || adapter.backend!=wgpu::Backend::Vulkan || adapter.subgroup_min_size!=32
        || adapter.subgroup_max_size!=32
    {
        eprintln!("coarse lighting: requires Vulkan with fixed 32-lane subgroups");
        return;
    }
    if text.matches(SHADE).count()!=1 || text.matches(PAGE).count()!=1 {
        eprintln!("coarse lighting: unexpected primary receiver");
        return;
    }
    let contact=text.matches(CONTACT).count()==1 && text.contains("grContact(p,pos,grPlane,grDist)");
    let flash=blocker(text);
    if !flash && !contact {
        eprintln!("coarse lighting: no matching shadow queries");
        return;
    }
    *text=text.replacen(SHADE,&format!("{SHADE}coarseStart();"),1)
        .replacen(PAGE,&format!("{PAGE}coarsePage=slot;"),1);
    text.push('\n');
    text.push_str(include_str!("coarse_lighting/receiver.wgsl"));
    if contact {
        *text=text.replacen(CONTACT,&CONTACT.replace("grContact","coarseProbe"),1);
        text.push_str(include_str!("coarse_lighting/contact.wgsl"));
    }
    if mode>=1.5 {
        // Keep even counts for the depth_contact paired-sample loop.
        if contact {
            *text=text.replacen("u32(select(budget(8.,4.,2.),budget(22.,12.,6.),feet))",
                "u32(select(budget(4.,4.,2.),budget(12.,10.,6.),feet))",1);
        }
        if flash {
            *text=text.replacen(CUTOFF,&CUTOFF.replace(".00012",".0015"),1);
        }
    }
    eprintln!("coarse lighting: mode={mode} contact={contact} flash={flash}");
}

fn blocker(text:&mut String)->bool {
    let Some(a)=text.find("fn flashes(") else {return false;};
    let Some(b)=text[a..].find("\n}").map(|len|a+len) else {return false;};
    let body=&text[a..b];
    if !body.contains("p:vec2i,z:f32,pos:vec3f,n:vec3f,") || !body.contains("cam.flash[i]")
        || !body.contains("if(sourceSpan.w>0.){") {return false;}
    // The optional paired burst path distinguishes an untraced segment
    // from a traced miss. Carry its three states intact between lanes.
    let (old,new,trace)=if body.matches("if(fxBlocked(pos,n,w,seg.w)){continue;}").count()==1 {
        ("fxBlocked(pos,n,w,seg.w)",format!("{CALL}==2u"),"select(1u,2u,fxBlocked(pos,n,w,width))")
    } else if body.matches("burstHit=burstTrace(pos,n,w,seg.w);").count()==1 {
        ("burstTrace(pos,n,w,seg.w)",CALL.to_owned(),"burstTrace(pos,n,w,width)")
    } else {return false;};
    let changed=body.replacen(old,&new,1);
    text.replace_range(a..b,&changed);
    text.push('\n');
    text.push_str(&include_str!("coarse_lighting/blocker.wgsl").replace("COARSE_TRACE",trace));
    true
}
