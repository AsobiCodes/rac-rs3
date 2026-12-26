//! Exact depth then early colour for the opaque props that still need the
//! original material shader. Both stages call the same assembled fragment
//! body. Only lighting after the last material discard is elided for depth.
use crate::viewer::{Draw,Scene,gpu::moby_fire::PropsMaker};
use wgpu::{Device,Face,RenderPass,RenderPipeline};

pub(in crate::viewer) fn enabled(d:&Device)->bool {
    crate::devtune::f32("studio_prop_front",0.)>0.5 &&
    crate::viewer::studio::subject_z(d) &&
    crate::gs_state::ztest()==wgpu::CompareFunction::LessEqual
}

pub(super) fn source(mut text:String)->String {
    let entry="@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {";
    let material="else{m=at_props(i,c,n,g,v,actor);}";
    assert_eq!(text.matches(entry).count(),1);
    assert_eq!(text.matches(material).count(),1);
    let at=text.find(material).unwrap()+material.len();
    text.insert_str(at,"\n    if(st_coverage_only){return vec3f(0.);}");
    let from=text.find(entry).unwrap()+entry.len();
    let body=text[from..].split_once("\n}").unwrap().0.to_owned();
    text.push_str("\nvar<private> st_coverage_only:bool=false;\n");
    text.push_str("fn st_opaque_body(i: VOut)->vec4f {");
    text.push_str(&body);
    text.push_str(r#"
}
@fragment fn fs_front_z(i: VOut) {
    st_coverage_only=true;
    _=st_opaque_body(i);
}
@fragment @early_depth_test(force)
fn fs_front_colour(i: VOut)->@location(0) vec4f {
    return st_opaque_body(i);
}
"#);
    text
}

/// [P85 FIRST START] The largest single pipelines of the props, each on its own thread while the start builds the world's (12 to 47 s each in a
/// first start, one after another before). The registry hands the finished ones to `Front::new` and `PropsGpu::new`; a warm start loses nothing.
pub(in crate::viewer) fn ahead(device:&Device,maker:&PropsMaker){
    if !crate::viewer::registry::enabled(){return;}
    let go=|name:&'static str,run:fn(&Device,&PropsMaker)|{
        let (d,m)=(device.clone(),maker.clone());
        let _=std::thread::Builder::new().name(name.into()).spawn(move||run(&d,&m));
    };
    if enabled(device){
        go("shader-front-z",|d,m|{for face in [None,Some(Face::Back),Some(Face::Front)]{m.make(d,"fs_front_z",None,true,crate::gs_state::ztest(),face);}});
        go("shader-front",|d,m|{for face in [None,Some(Face::Back),Some(Face::Front)]{m.make(d,"fs_front_colour",None,false,crate::gs_state::ztest(),face);}});
    }
    if crate::viewer::studio::subject_z(device){
        go("shader-subject-z",|d,m|{m.make(d,"fs_subject_z",Some(wgpu::BlendState::ALPHA_BLENDING),true,wgpu::CompareFunction::LessEqual,None);});
    }
    go("shader-add",|d,m|{crate::viewer::gpu::moby_add::pipelines(&|fs,blend,write,cmp,cull|m.make(d,fs,blend,write,cmp,cull));});
}

pub(in crate::viewer) struct Front {
    depth:[RenderPipeline;3],
    colour:[RenderPipeline;3],
}

impl Front {
    pub(in crate::viewer) fn new(device:&Device,maker:&PropsMaker)->Option<Self>{
        if !enabled(device){return None;}
        let make=|entry:&str,write|[None,Some(Face::Back),Some(Face::Front)].map(|face|
            maker.make(device,entry,None,write,crate::gs_state::ztest(),face));
        let depth=make("fs_front_z",true);
        let colour=make("fs_front_colour",false);
        eprintln!("studio: opaque prop visibility active");
        Some(Self{depth,colour})
    }
    pub(in crate::viewer) fn draw(&self,pass:&mut RenderPass<'_>,scene:&Scene,draws:&[Draw],inst:&dyn Fn(&Draw)->u32){
        for set in [&self.depth,&self.colour]{
            let mut mode=None;
            let mut texture=None;
            for d in draws{
                if mode!=Some(d.cull){
                    pass.set_pipeline(&set[d.cull as usize]);
                    mode=Some(d.cull);
                }
                if texture!=Some(d.texture){
                    pass.set_bind_group(1,&scene.bind_groups[d.texture],&[]);
                    texture=Some(d.texture);
                }
                let word=inst(d);
                pass.draw_indexed(d.start..d.start+d.count,0,word..word+1);
            }
        }
    }
}
