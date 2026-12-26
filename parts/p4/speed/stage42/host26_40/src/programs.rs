//! The game installs device-aware shader factories. Standalone tools still
//! use their own device directly. Only the engine owns GPU objects and caches.
use super::*;
use std::sync::OnceLock;
#[path="geology.rs"]
pub(crate) mod geology;
#[path="glass_body.rs"]
mod glass_body;

pub struct Factories {
    pub shader: fn(&Device, ShaderModuleDescriptor<'_>) -> ShaderModule,
    pub render: fn(&Device, &RenderPipelineDescriptor<'_>) -> RenderPipeline,
    pub compute: fn(&Device, &ComputePipelineDescriptor<'_>) -> ComputePipeline,
}
static ROUTE: OnceLock<Factories> = OnceLock::new();

pub fn install(route: Factories) { let _ = ROUTE.set(route); }

static LIQUID: OnceLock<String> = OnceLock::new();
/// The engine's liquid material (table of looks and functions `lq_`), before the first lighting program. Never called = no style 52.
pub fn liquid(source: String) { let _ = LIQUID.set(source); }
pub(super) fn liquid_source() -> &'static str { LIQUID.get().map_or("", |s| s.as_str()) }

pub(super) fn shader(d: &Device, desc: ShaderModuleDescriptor<'_>) -> ShaderModule {
    // [P85 SIZE] One program for every picture size.
    let ShaderModuleDescriptor { label, source } = desc;
    let source = match source {
        ShaderSource::Wgsl(text) => ShaderSource::Wgsl(match extent::shader(&text) { Some(s) => s.into(), None => text }),
        other => other,
    };
    let source = preview::named(label, source);
    let desc = ShaderModuleDescriptor { label, source };
    if let Some(api) = ROUTE.get() { (api.shader)(d, desc) } else { d.create_shader_module(desc) }
}
pub(super) fn render(d: &Device, desc: &RenderPipelineDescriptor<'_>) -> RenderPipeline {
    if let Some(api) = ROUTE.get() { (api.render)(d, desc) } else { d.create_render_pipeline(desc) }
}
pub(super) fn compute(d: &Device, desc: &ComputePipelineDescriptor<'_>) -> ComputePipeline {
    if let Some(api) = ROUTE.get() { (api.compute)(d, desc) } else { d.create_compute_pipeline(desc) }
}

pub(super) const VIS: &str = concat!(include_str!("../visibility.wgsl"),"\n",include_str!("../distant.wgsl"));
pub(super) const EARLY: &str = concat!(include_str!("../visibility.wgsl"),
                "\n@fragment fn opaque_static(v:Out)->Winner{return encode(v);}");
pub(super) const SPLIT: &str = concat!(include_str!("../visibility.wgsl"), include_str!("../raster.wgsl"));

pub(super) fn lighting(diagnostic:bool, world:bool, area_lighting:bool) -> &'static str {
        if diagnostic && !world && !area_lighting {
            concat!(include_str!("../tap.wgsl"),include_str!("../metal.wgsl"))
        } else if world && area_lighting {
            concat!(include_str!("../world_area.wgsl"),include_str!("../metal.wgsl"))
        } else if world {
            concat!(include_str!("../world_light.wgsl"),include_str!("../metal.wgsl"))
        } else if area_lighting {
            concat!(include_str!("../area.wgsl"),include_str!("../metal.wgsl"))
        } else {
            concat!(include_str!("../light.wgsl"),include_str!("../metal.wgsl"))
        }
}

#[derive(Clone,Copy,Default)]
pub(super) struct Recipe {
    pub grouped:bool,
    pub physical_shapes:bool,
    pub l01:bool,
    pub split_contact:bool,
    pub scenery_level:Option<u8>,
    pub raster:bool,
    pub light_id:Option<u8>,
}

impl Recipe {
    pub(super) fn module(self, d:&Device, text:&'static str, shapes:bool) -> ShaderModule {
        let Self{grouped,physical_shapes,l01,split_contact,scenery_level,raster,light_id}=self;
            let mut code = std::borrow::Cow::Borrowed(text);
            if text.contains("fn gloss(") {
                if !text.starts_with(include_str!("../tap.wgsl")) { code = std::borrow::Cow::Owned(radiometry::adapt(&code)); }
                if grouped { code = std::borrow::Cow::Owned(relief::shader(&code)); }
                if shapes { code = std::borrow::Cow::Owned(emitter::shader(&code)); }
                if l01 && !text.starts_with(include_str!("../tap.wgsl")) {
                    code = std::borrow::Cow::Owned(radiometry::l01(&code,physical_shapes && !shapes));
                }
                if split_contact {near_shadow::shader(code.to_mut());}
                code=relief::review_source(code);
                lamp_queue::specialize(d,code.to_mut(),light_id);
                tier::specialize(code.to_mut());
                fx_visibility::surface(code.to_mut());fill_bound::surface(code.to_mut());
            } else if text.contains("fn cull(") && text.contains("let pastRange=") {code=coverage::visibility(code);}
            level_shade::surface(code.to_mut());
            if let Some(level) = scenery_level {
                code = scenery::apply(code, level, raster);
            }
            if text.contains("fn gloss(") {geology::surface(code.to_mut());page_relief::surface(code.to_mut());seams::surface(code.to_mut());covering::surface(code.to_mut());own_colour::surface(code.to_mut());green_paint::surface(code.to_mut());near_green::surface(code.to_mut());plain_finish::surface(code.to_mut());glass_body::surface(code.to_mut());film_light::surface(code.to_mut());sun_edge::surface(code.to_mut());lava_page::surface(code.to_mut(),light_id);lamp_budget::surface(code.to_mut());}
            if text.contains("fn gloss(") && let Some(m)=preview::load(d,&code) {return m;}
            shader(d, ShaderModuleDescriptor {
                label: None,
                source: ShaderSource::Wgsl(code),
            })
    }
}

fn passes(d:&Device, m:&ShaderModule, names:&[&str]) {
    for name in names { cp_pipeline(d,m,name); }
}

/// Pure pipeline creation. All resources attached to a room are still
/// uploaded at entry and bound against the exact cached pipeline.
pub fn common(d:&Device) {
    let source=|text|Recipe::default().module(d,text,false);
    let vis=source(VIS);
    passes(d,&vis,&["cull","compact","tiles","coarse"]);
    for (vs,fs) in [
        ("vertex","solid"), ("vertex","moving_solid"), ("vertex","cutout"),
        ("moving","moving_solid"), ("moving","moving_cut"), ("distant","distant_surface"),
    ] { rp_pipeline(d,&vis,vs,fs,false); }
    passes(d,&source(SPLIT),&["split_opaque","trim_opaque"]);
    rp_pipeline(d,&source(EARLY),"vertex","opaque_static",false);
    inside::boot(d);
    passes(d,&source(include_str!("../skin.wgsl")),&["skin"]);
    ordered::Composite::boot(d);
    fade::Layer::pipeline(d);
    lush::Lush::programs(d);
    portal::boot(d);ocean::boot(d);
    for draw in [false,true] { set::Batch::pipeline(d,draw); }
}

/// Choices derived from a room's lighting metadata, with no scene buffers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Room {
    pub light_id:u8,
    pub scenery:bool,
    pub raster:bool,
    pub l01:bool,
    pub world:bool,
    pub area:bool,
}

pub fn room(d:&Device, room:Room) {
    let hidden=std::env::var_os("RAC_TEST_WINDOW").is_some();
    let shapes=!hidden || std::env::var("RAC_E33_SHAPES").as_deref()!=Ok("0");
    let recipe=Recipe {
        grouped:!hidden || std::env::var("RAC_E34_RELIEF").as_deref()!=Ok("0"),
        physical_shapes:shapes, l01:room.l01, split_contact:near_shadow::enabled(),
        scenery_level:room.scenery.then_some(room.light_id),raster:room.raster,
        light_id:Some(room.light_id),
    };
    let code=lighting(false,room.world,room.area);
    let post=recipe.module(d,include_str!("../post.wgsl"),shapes);
    passes(d,&post,&["bright","resolve","taa","linearAA"]);
    let light=recipe.module(d,code,shapes);
    passes(d,&light,&["sunlight","actorLight","actorLightMetal","gloss","aerial"]);
    let grid=lamp_queue::gather(d,recipe.light_id);
    let queued=lamp_queue::enabled();
    if queued { passes(d,&light,&["sizeLamps","traceLamps"]); }
    let warm=|m:&ShaderModule| {
        passes(d,m,&["lighting","lightingMetal"]);
        if grid { passes(d,m,&["vgCollect","vgCollectMetal"]); }
        if queued { passes(d,m,&["finishLighting","finishLightingMetal"]); }
    };
    warm(&light);
    if shapes { warm(&recipe.module(d,code,false)); }
}
