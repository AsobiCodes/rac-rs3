//! Four setup milestones, the exact number of material sets, the remaining
//! factory groups and the final cache checkpoint. Count completed work only.
use crate::viewer::{
    self as v, Gpu,
    pipe_guard::{Effect::*, guard},
};
type Batch = (&'static str, fn(&mut Gpu, &str));
pub(super) const FIXED: usize = 4 + BATCHES.len() + 1;

pub(in crate::viewer) fn finish(g: &mut Gpu, src: &str) {
    v::metalpipe::boot::identify(g);
    if !super::enabled() {
        return;
    }
    #[cfg(feature="scene-winner")]
    let (rooms, rooms_later): (Vec<_>, Vec<_>) =
        v::studio::winner::startup::rooms(g).into_iter().partition(|r| v::metalpipe::boot::groups::room_now(r.light_id));
    #[cfg(feature="scene-winner")]
    let scenes = rooms.len();
    #[cfg(not(feature="scene-winner"))]
    let scenes = 0;
    // [P85 FIRST START] The scene lighting of the first maps next to the material sets.
    #[cfg(feature="scene-winner")]
    std::thread::scope(|scope| {
        if !rooms.is_empty() {
            let (d, rooms) = (g.device.clone(), &rooms);
            let _ = std::thread::Builder::new().name("shader-rooms".into()).spawn_scoped(scope, move || {
                v::studio::winner::startup::ahead(&d, rooms);
            });
        }
        v::metalpipe::boot::run(g, src, scenes);
    });
    #[cfg(not(feature="scene-winner"))]
    v::metalpipe::boot::run(g, src, scenes);
    for &(name, run) in BATCHES {
        run(g, src);
        super::step(name);
    }
    #[cfg(feature="scene-winner")]
    v::studio::winner::startup::warm(&g.device,&rooms);
    #[cfg(feature="scene-winner")]
    v::studio::winner::startup::later(&g.device,rooms_later);
    super::step("cache"); // before the seal: after it only the background's sets call `step`, and they do not count
    super::seal(&g.device);
    let (n, m) = super::counts();
    // The test server's second renderer: sets of the first one still being made in the background count too.
    if !v::gpu::again::under_way() { assert_eq!(n, m); }
    v::metalpipe::boot::groups::start_later(match super::LATER_THREADS.load(std::sync::atomic::Ordering::Relaxed) { 0 => v::build_gate::beside_game(), n => n });
}

const BATCHES: &[Batch] = &[
    ("depth prepasses", |g, _| {
        if let Some(b) = &g.bindless {
            if let Some(t) = &b.tiez {
                t.boot();
            }
            if let Some(w) = &b.worldz {
                w.boot();
            }
        }
    }),
    ("actors", |g, src| {
        if src.contains("fn fs_actor_depth(") {
            g.boot_actor_depth();
        }
        if src.contains("fn fs_moby_fire_a(") {
            g.props_gpu.fire_ready(&g.device);
        }
        v::gpuhero::boot(&g.device);
        guard(&g.device, TieGpu, || v::tiegpu::boot(&g.device));
        v::gpu::p5::boot(&g.device);
    }),
    ("winner", |_g, _src| {
        #[cfg(feature = "scene-winner")]
        v::studio::winner::boot(_g, _src);
    }),
    ("capture", |g, _| v::studio::tap28::boot(&g.device)),
    ("metal reflections", |g, _| g.metalenv.boot()),
    ("foliage", |g, _| {
        for fire in [false, true] {
            g.veg.fls_op(v::metalpipe::Op::Warm, fire);
        }
    }),
    ("fur", |g, _| v::furfx::boot(g)),
    ("sky", |g, _| {
        v::star::boot(g);
        v::starfield::boot(g);
        v::volclouds::skymodel::boot(g);
    }),
    ("volumes", |g, _| {
        v::volclouds::boot(g);
        v::volfog::boot(g);
        g.volsmoke.boot(&g.device, &g.queue);
        g.firefx.haze.boot(&g.device, g.config.format);
    }),
    ("weapons", |g, _| {
        let env = fire_env(g);
        g.wfx.boot(&env);
    }),
    ("fire", |g, _| {
        let env = fire_env(g);
        v::firefx::boot(&g.firefx, &env);
        v::firebook::boot(&g.firefx.book, &env);
        v::firefx_blast_gpu::boot(&g.firefx.blast, &env);
    }),
    ("fire simulation", |g, _| {
        let env = fire_env(g);
        guard(&g.device, Fire, || v::firesim::boot(&env));
        guard(&g.device, Wfx, || v::shieldfx::boot(&env));
        v::energyfield::boot(&env);
    }),
    ("terrain", |g, _| {
        guard(&g.device, Snow, || v::groundfx::boot(g));
        guard(&g.device, LavaFx, || v::lavafx::boot(g));
    }),
    ("glow", |g, _| v::retail_glow::boot(g)),
    ("water spray", |g, _| g.waterspray.boot(&g.device, g.config.format)),
    ("rain", |g, _| g.rainfx.boot(&g.device, g.config.format)),
    ("movie and post grade", |g, _| {
        let _ = g.post.comp_grade(&g.device, g.config.format);
        g.movie.boot_grade(&g.device);
    }),
    ("HUD and overlay", |g, _| {
        let _ = v::hudsharp::pipelines(
            &g.device,
            &g.pipeline,
            &g.tex_layout,
            g.config.format,
            g.depth_format,
        );
        v::gpu::ov_depth::boot(g);
    }),
    ("output", |g, _| v::gpu::boot_output(g)),
    ("upscale", |g, _| v::upscale::boot(g)),
    ("Orbit", |g, _| {
        guard(&g.device, Ui, || {
            crate::ui::stage3::boot(&g.device, &g.queue, g.config.format);
            crate::ui::orbit::galaxy::boot(&g.device, g.config.format);
        });
    }),
];

fn fire_env(g: &Gpu) -> v::firefx::FireEnv<'_> {
    v::firefx::FireEnv {
        device: &g.device,
        queue: &g.queue,
        pipeline: &g.pipeline,
        partfx: &g.partfx,
        format: g.config.format,
        depth_format: g.depth_format,
        view_proj: [[0.; 4]; 4],
    }
}
