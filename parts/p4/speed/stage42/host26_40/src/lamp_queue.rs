//! Same-frame soft shadows. Each deferred receiver owns its query records
//! until its colour is written. Queue overflow falls through to inline tracing.
use super::*;
#[path="light_cache.rs"]
mod light_cache;
#[path="visibility_grid.rs"]
mod visibility_grid;
#[path="full_light.rs"]
mod full_light;
#[path="light_stage.rs"]
mod light_stage;
pub(super) fn specialize(device:&Device,text:&mut String,scene:Option<u8>) {
    super::world::slat_shader(text);
    super::world::fixture_shader(text);
    if super::shadow_map::enabled(device) {super::shadow_map::adapt(text);}
    if full_light::enabled(device,scene){full_light::adapt(text);}
    else if light_stage::enabled(device,scene){light_stage::adapt(text);}
    if let Some(n)=visibility_grid::spacing(device){visibility_grid::adapt(text,n);}
    if enabled() {adapt(text);}
    else if light_cache::enabled(device) {light_cache::adapt(text);}
}

pub(super) fn gather(d:&Device,scene:Option<u8>)->bool {
    full_light::enabled(d,scene) || light_stage::enabled(d,scene) || visibility_grid::spacing(d).is_some()
}

pub(super) fn enabled()->bool {
    std::env::var("RAC_LAMP_QUEUE").as_deref()==Ok("1")
        && ["RAC_E28_TAP","RAC_L01","RAC_WGSL_DIR"].iter().all(|k|std::env::var_os(k).is_none())
}

pub(super) fn adapt(text:&mut String) {
    // All four High variants use the same material contract. Delay a
    // receiver only after it has passed all of the original eligibility tests.
    let after=|s:&mut String,needle:&str,code:&str|{
        assert_eq!(s.matches(needle).count(),1,"lamp queue contract {needle}");
        s.insert_str(s.find(needle).unwrap()+needle.len(),code);
    };
    after(text,"fn shade(id:vec3u,actors:bool,metalOn:bool){","queuedPixel=id.xy;");
    after(text,"let cover=grMayHit(p,ray,strip);if(cover.valid==0u){return 1.;}",r#"
 if(replaying){
  let cached=priorShadow(p,ray,strip,seed);
  if(cached>=0.){return cached;}
 }else if(deferShadow(p,ray,strip,seed,cover)){return 1.;}
"#);
    after(text,"let lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));",
        "if(!replaying && queuedCount>0u){return;}");
    text.push('\n');
    text.push_str(include_str!("../lamp_queue.wgsl"));
}

#[derive(Clone)]
struct Jobs {
    list:Buffer, args:Buffer, size:ComputeJob, trace:ComputeJob,
}
pub(super) struct Dispatch {
    grid:Option<(u32,ComputeJob)>,
    main:ComputeJob, follow:Option<(Jobs,ComputeJob)>,
}

impl Jobs {
    fn new(d:&Device,m:&ShaderModule,tlas:&Tlas)->Self{
        let limit=(d.limits().max_storage_buffer_binding_size as u64).min(d.limits().max_buffer_size);
        let capacity=((limit-16)/416).min(196608);
        let list=alloc(d,16+416*capacity,BufferUsages::STORAGE|BufferUsages::COPY_DST);
        let args=alloc(d,24,BufferUsages::STORAGE|BufferUsages::INDIRECT);
        let size=cp(d,m,"sizeLamps",vec![(27,list.as_entire_binding()),(28,args.as_entire_binding())]);
        let trace=cp(d,m,"traceLamps",vec![(4,tlas.as_binding()),(27,list.as_entire_binding())]);
        eprintln!("winner: same-view lamp queue for {capacity} receivers");
        Self{list,args,size,trace}
    }
}

pub(super) fn create(d:&Device,light:&ShaderModule,empty:&Option<ShaderModule>,tlas:&Tlas,
    bindings:Vec<(u32,Res<'_>)>,scene:Option<u8>,fade_spec:Option<&TextureView>)->(actor_pass::Light,actor_pass::Light,Option<[Dispatch;2]>,Dispatch,Dispatch){
    let jobs=enabled().then(||Jobs::new(d,light,tlas));
    let grid=if full_light::enabled(d,scene){Some((2,full_light::create(d)))}
        else if light_stage::enabled(d,scene){Some((1,light_stage::create(d)))}
        else {visibility_grid::spacing(d).map(|step|(step,visibility_grid::create(d,step)))};
    let mut b=bindings;
    if let Some((_,buffer))=&grid {b.push((33,buffer.as_entire_binding()));}
    if let Some(q)=&jobs {b.push((27,q.list.as_entire_binding()));}
    let values=light_cache::create(d);
    if let Some(data)=&values {
        for (i,page) in data.iter().enumerate(){b.push((29+i as u32,page.as_entire_binding()));}
    }
    let make=|m:&ShaderModule,metal:bool|{
        let name=if metal {"lightingMetal"}else{"lighting"};
        let late=if metal {"finishLightingMetal"}else{"finishLighting"};
        let gather=if metal {"vgCollectMetal"}else{"vgCollect"};
        let grid=grid.as_ref().map(|(n,_)|(*n,cp(d,m,gather,b.clone())));
        Dispatch{grid,main:cp(d,m,name,b.clone()),
            follow:jobs.as_ref().map(|q|(q.clone(),cp(d,m,late,b.clone())))}
    };
    let previous=repeat_light::Prior::new(d,&b);
    // Both metal choices must agree with the single fade blend pipeline.
    // Only admit ordinary complete actor lighting, never sparse relighting
    // or a recipe with a deferred/cache-dependent receiver.
    let target=fade_spec.filter(|spec| previous.is_none() && grid.is_none()
        && jobs.is_none() && values.is_none() && fade::can_redirect(spec,&b));
    let mut hero=actor_pass::Light::new(d,light,false,b.clone(),previous.as_ref(),target);
    let mut metal=actor_pass::Light::new(d,light,true,b.clone(),previous.as_ref(),target);
    // Share the world's emitter-free program. Its frame prefix, lamp
    // policy and receiver slots are identical for this exact frame.
    if actor_pass::empty_enabled() && previous.is_none() && grid.is_none()
        && jobs.is_none() && values.is_none() && let Some(m)=empty {
        hero.with_empty(actor_pass::Light::new(d,m,false,b.clone(),None,target));
        metal.with_empty(actor_pass::Light::new(d,m,true,b.clone(),None,target));
    }
    if let Some(spec)=target && super::delta::selected(false,false)
        && let Some([plain,reflect])=super::delta::pair(d,light,&b,spec) {
        hero.delta=Some(plain);
        metal.delta=Some(reflect);
    }
    let spare=empty.as_ref().map(|m|[make(m,false),make(m,true)]);
    (hero,metal,spare,make(light,true),make(light,false))
}

fn indirect(e:&mut CommandEncoder,job:&ComputeJob,args:&Buffer,offset:u64) {
    let mut pass=e.begin_compute_pass(&ComputePassDescriptor::default());
    pass.set_pipeline(&job.0);
    pass.set_bind_group(0,&job.1,&[]);
    pass.dispatch_workgroups_indirect(args,offset);
}
impl Dispatch {
    pub(super) fn draw(&self,e:&mut CommandEncoder) {
        if let Some((q,_))=&self.follow {e.clear_buffer(&q.list,0,Some(16));}
        if let Some((n,job))=&self.grid {let (x,y)=extent::groups(8 * *n);compute(e,job,x,y);}
        let (x,y)=extent::groups(8);
        shade_wave::dispatch(e,&self.main,x,y);
        if let Some((q,late))=&self.follow {
            compute(e,&q.size,1,1);
            indirect(e,&q.trace,&q.args,0);
            indirect(e,late,&q.args,12);
        }
    }
}
