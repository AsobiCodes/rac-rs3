//! [PC] The large shaders of a first start from its first second on (no retail counterpart). Before, they waited for each other: the scene's
//! own one (27 s) held up everything after it, then the small ones of shadows and post came one by one, and only after 55 s did the material
//! sets, the world's depth pass, the glass and the scene lighting begin
//! Here they are made with objects of their own: the registry (viewer/registry.rs) knows a pipeline by what it
//! is made of and gives the finished one, or the one under way, to the steps that ask for it later. Nothing is counted, no picture changes.
//! With an empty folder this is a gain; with a full one every shader is a matter of milliseconds, as before.
use super::{Pipes, groups};
use crate::viewer::{bindless::Bindless, gpu::moby_fire::PropsMaker, metalpipe::{self, LevelMaker, set}, worldz};

pub(in crate::viewer) fn start(lm:LevelMaker, src:&str, props:&PropsMaker, bindless:Option<&Bindless>) {
    if !crate::viewer::registry::enabled() || crate::devtune::f32("shader_ahead",1.)<0.5 {return;}
    let (d,z)=(lm.device.clone(),crate::gs_state::ztest());
    let mut jobs=Vec::new();
    macro_rules! names {
        ($obj:ident, $prefix:literal, $($field:ident),+) => {
            $(let _ = $obj.$field.inner.owner.set(concat!($prefix, ".", stringify!($field)));)+
        };
    }
    let w=metalpipe::level_sets(&lm,z);
    names!(w,"world",pipeline,pipeline_cull,moby_pipelines,moby_cull);
    struct Props {
        pipeline:Pipes<wgpu::RenderPipeline>, pipeline_cull:Pipes<[wgpu::RenderPipeline;2]>,
        moby_pipelines:Pipes<[wgpu::RenderPipeline;2]>, moby_cull:Pipes<[wgpu::RenderPipeline;4]>,
    }
    let p=Props {
        pipeline:props.pipes(&d,metalpipe::opaque,z), pipeline_cull:props.pipes(&d,metalpipe::opaque_cull,z),
        moby_pipelines:props.pipes(&d,metalpipe::moby,z), moby_cull:props.pipes(&d,metalpipe::moby_cull,z),
    };
    names!(p,"props",pipeline,pipeline_cull,moby_pipelines,moby_cull);
    #[cfg(feature="scene-winner")]
    let fixed=if std::env::var_os("RAC_P5_SCENES").is_some() && src.contains("override ST_FIXED_FAMILY") {
        crate::viewer::studio::winner::startup::families(&d)
    } else {Vec::new()};
    #[cfg(not(feature="scene-winner"))]
    let fixed:Vec<usize>=Vec::new();
    if let Some(b)=bindless {
        names!(b,"bindless",pipeline,pipeline_cull,shrub_faded,tie);
        b.pipeline.schedule(&mut jobs,true);
        b.pipeline_cull.schedule(&mut jobs,true);
        b.tie.schedule(&mut jobs,true);
        b.shrub_faded.schedule(&mut jobs,false);
    }
    w.pipeline.families(&mut jobs,true,&fixed,&[]);
    w.pipeline_cull.families(&mut jobs,true,&fixed,&[]);
    p.pipeline.families(&mut jobs,true,&fixed,&[]);
    p.pipeline_cull.families(&mut jobs,true,&fixed,&[]);
    w.moby_pipelines.families(&mut jobs,false,&fixed,&[]);
    w.moby_cull.families(&mut jobs,false,&fixed,&[]);
    p.moby_pipelines.families(&mut jobs,false,&fixed,&[]);
    p.moby_cull.families(&mut jobs,false,&fixed,&[]);

    let mut single:Vec<(&'static str,Box<dyn FnOnce()+Send>)>=Vec::new();
    if std::env::var_os("RAC_P5_SCENES").is_some() {
        let m=lm.clone(); // the same as `p5_pipeline` of gpu/setup/factories.rs
        single.push(("shader-ahead-scene",Box::new(move||{m.prim(set(true,true),"vs_p5","fs",None,true,crate::gs_state::ztest(),Default::default());})));
    }
    if bindless.is_some_and(|b|b.worldz.is_some()) {
        let m=worldz::Maker {device:d.clone(),layout:lm.layout.clone(),src:src.into(),format:lm.format,depth_format:lm.depth_format};
        single.push(("shader-ahead-z",Box::new(move||worldz::WorldZ::new(m).boot())));
    }
    if src.contains("fn fs_moby_fire_a(") {
        let (d,m)=(d.clone(),props.clone());
        single.push(("shader-ahead-fire",Box::new(move||{crate::viewer::gpu::moby_fire::pipelines(&|fs,blend,write,cmp,cull|m.make(&d,fs,blend,write,cmp,cull));})));
    }
    #[cfg(feature="scene-winner")]
    {
        use crate::viewer::studio::winner;
        if src.contains("fn fs_optic_source(") && src.contains("fn fs_optic_b(") {
            let (d,m,base)=(d.clone(),props.clone(),Pipes {inner:p.moby_pipelines.inner.clone()});
            single.push(("shader-ahead-glass",Box::new(move||winner::optic_ahead(&d,&m,&base))));
        }
        let rooms:Vec<_>=winner::startup::rooms_on(&d,std::env::var_os("RAC_P5_SCENES").is_some()).into_iter().filter(|r|groups::room_now(r.light_id)).collect();
        if !rooms.is_empty() {
            let d=d.clone();
            single.push(("shader-ahead-rooms",Box::new(move||winner::startup::ahead(&d,&rooms))));
        }
    }
    groups::ahead(&d,jobs,single);
}
