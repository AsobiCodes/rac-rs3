//! The game installs device-aware shader factories. Standalone tools still
//! use their own device directly. Only the engine owns GPU objects and caches.
use super::*;
use std::sync::OnceLock;
#[path="geology.rs"]
pub(crate) mod geology;
#[path="glass_body.rs"]
mod glass_body;
#[path="ray_gate.rs"]
mod ray_gate;
#[path="lamp_span.rs"]
mod lamp_span;
#[path="flash_span.rs"]
mod flash_span;
#[path="post_gate.rs"]
mod post_gate;
#[path="live_skin.rs"]
mod live_skin;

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

mod visibility_scan;
mod lighting_bins;
mod coarse_lighting;
mod attribution;
mod empty_form;
mod skin_high;
mod visible_light;
mod accept;
mod point_bins;
mod lamp_mask;
mod parallax;
mod reflection_wave;
mod shade_key;
mod primary_cone;
mod resolve_work;
pub(crate) mod linear;
mod flash_work;
mod depth_contact;
pub mod hall;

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
    pub no_hall:bool,
    pub split_contact:bool,
    pub scenery_level:Option<u8>,
    /// Proven for the actual primary hit attribute buffer, never inferred from level ID.
    pub facade_only:bool,
    pub raster:bool,
    pub light_id:Option<u8>,
}

impl Recipe {
    pub(super) fn module(self, d:&Device, text:&'static str, shapes:bool) -> ShaderModule {
        let Self{grouped,physical_shapes,l01,no_hall,split_contact,scenery_level,facade_only,raster,light_id}=self;
            let mut code = std::borrow::Cow::Borrowed(text);
            if text.contains("fn gloss(") {
                if !text.starts_with(include_str!("../tap.wgsl")) {
                    code = std::borrow::Cow::Owned(radiometry::adapt(&code));
                    if no_hall && !l01 { hall::adapt(code.to_mut()); }
                }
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
            if text == include_str!("../skin.wgsl") && geology::tuned("live_skin",0.) > 0.5 {
                live_skin::adapt(code.to_mut());
                super::skin_tiles::shader(code.to_mut());
                skin_high::adapt(d,code.to_mut());
            }
            if (text == VIS || text == SPLIT) && geology::tuned("visibility_scan",0.) > 0.5
                && std::env::var_os("RAC_E28_TAP").is_none() && std::env::var_os("RAC_WGSL_DIR").is_none() {
                visibility_scan::adapt(d, code.to_mut());
            }
            if text == VIS && cast_solid::closed::enabled() {
                code.to_mut().push_str(cast_solid::closed::SHADER);
            }
            if text == VIS && delta::requested() { delta::marker(code.to_mut()); }
            if text == SPLIT { crate::raster::paired::adapt(code.to_mut(), light_id); }
            if (text == VIS || text == SPLIT) && geology::tuned("empty_form",0.)>0.5 {
                empty_form::adapt(code.to_mut());
            }
            level_shade::surface(code.to_mut());
            if text == include_str!("../post.wgsl") && geology::tuned("post_gate",0.) > 0.5 {
                post_gate::adapt(code.to_mut());
            }
            if let Some(level) = scenery_level {
                code = scenery::apply(code, level, raster);
            }
            if text == include_str!("../post.wgsl") {
                accept::adapt(d,code.to_mut());
                resolve_work::adapt(code.to_mut());
                linear::adapt(code.to_mut(),raster);
            }
            if text.contains("fn gloss(") {geology::surface(code.to_mut());page_relief::surface(code.to_mut());seams::surface(code.to_mut());covering::surface(code.to_mut());own_colour::surface(code.to_mut());green_paint::surface(code.to_mut());near_green::surface(code.to_mut());plain_finish::surface(code.to_mut());glass_body::surface(code.to_mut());film_light::surface(code.to_mut());sun_edge::surface(code.to_mut());lava_page::surface(code.to_mut(),light_id);lamp_budget::surface(code.to_mut());scenery::primary(code.to_mut());ray_gate::surface(code.to_mut());lamp_span::adapt(code.to_mut());flash_span::adapt(code.to_mut());lighting_bins::adapt(d,code.to_mut());visible_light::adapt(d,code.to_mut());}
            if text.contains("fn gloss(") && fade_sun::enabled(raster,split_contact) {
                fade_sun::shader(code.to_mut());
            }
            if text.contains("fn gloss(") {super::sun_samples::adapt(code.to_mut());shade_wave::adapt(code.to_mut());actor_pass::adapt(code.to_mut());repeat_light::adapt(code.to_mut());point_bins::adapt(d,code.to_mut());
                flash_work::adapt(d,code.to_mut());
                depth_contact::adapt(d,code.to_mut());
                lamp_mask::adapt(d,code.to_mut());
                reflection_wave::adapt(d,code.to_mut());
                parallax::adapt(d,code.to_mut());
                shade_key::adapt(d,code.to_mut());
                primary_cone::adapt(d,code.to_mut());
                if facade_only && !raster && scenery_level.is_some() {
                    scenery::facade_only(code.to_mut());
                }
                if physical_shapes { emitter::burst_shader(code.to_mut(),shapes); }
                if delta::selected(raster,split_contact) { delta::lighting(code.to_mut()); }
                coarse_lighting::adapt(d,code.to_mut());
                attribution::adapt(code.to_mut());
            }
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
    if delta::requested() { rp_pipeline(d,&vis,"moving","moving_late",false); }
    if cast_solid::closed::enabled() {
        rp_pipeline(d,&vis,"moving",cast_solid::closed::ENTRY,false);
    } else if crate::cast_solid::enabled() { rp_pipeline(d,&vis,"moving","moving_solid",false); }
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
    pub facade_only:bool,
    pub raster:bool,
    pub l01:bool,
    pub world:bool,
    pub area:bool,
    pub no_hall:bool,
}

pub fn room(d:&Device, room:Room) {
    room_when(d,room,||true);
}

/// Returning false leaves a partial warmup. The registry owns all successes,
/// and supplies them on the next attempt or if the actual room needs them.
pub fn room_when(d:&Device, room:Room, can_start:impl Fn()->bool) -> bool {
    if !can_start() {return false;}
    let hidden=std::env::var_os("RAC_TEST_WINDOW").is_some();
    let shapes=!hidden || std::env::var("RAC_E33_SHAPES").as_deref()!=Ok("0");
    let recipe=Recipe {
        grouped:!hidden || std::env::var("RAC_E34_RELIEF").as_deref()!=Ok("0"),
        physical_shapes:shapes, l01:room.l01, split_contact:near_shadow::enabled(),
        scenery_level:room.scenery.then_some(room.light_id),raster:room.raster,
        facade_only:room.facade_only,
        light_id:Some(room.light_id),no_hall:room.no_hall && hall::enabled(),
    };
    let task=|m:&ShaderModule, names:&[&str]| {
        for name in names {
            if !can_start(){return false;}
            cp_pipeline(d,m,name);
        }
        true
    };
    let code=lighting(false,room.world,room.area);
    let post=recipe.module(d,include_str!("../post.wgsl"),shapes);
    if !task(&post,&["bright","resolve","taa","linearAA"]) || !can_start(){return false;}
    if linear::enabled(recipe.raster) && !task(&post,&["resolveLinear"]){return false;}
    let light=recipe.module(d,code,shapes);
    if !task(&light,&["sunlight","actorLight","actorLightMetal","gloss","aerial"]){return false;}
    if actor_pass::enabled() && !task(&light,&["castStyled","castStyledMetal"]){return false;}
    if repeat_light::enabled() && !task(&light,&["fadeRelight","fadeRelightMetal"]){return false;}
    if fade_sun::enabled(recipe.raster,recipe.split_contact) && !task(&light,&["fadeSun"]){return false;}
    if delta::selected(recipe.raster,recipe.split_contact)
        && !task(&light,&["lateSun","lateActorLight","lateActorMetal"]){return false;}
    let grid=lamp_queue::gather(d,recipe.light_id);
    let queued=lamp_queue::enabled();
    if queued && !task(&light,&["sizeLamps","traceLamps"]){return false;}
    let warm=|m:&ShaderModule| {
        task(m,&["lighting","lightingMetal"]) &&
        (!grid || task(m,&["vgCollect","vgCollectMetal"])) &&
        (!queued || task(m,&["finishLighting","finishLightingMetal"]))
    };
    if !warm(&light) {return false;}
    if !shapes {return true;}
    if !can_start() {return false;}
    let empty=recipe.module(d,code,false);
    if actor_pass::empty_enabled() && !grid && !queued {
        if !task(&empty,&["actorLight","actorLightMetal"]) {return false;}
        if actor_pass::enabled() && !task(&empty,&["castStyled","castStyledMetal"]) {return false;}
    }
    warm(&empty)
}
