//! S01. One window device, one prewarmed set of resident wgpu objects.
//! The CPU factories are still free to allocate level-dependent textures and
//! buffers. Their module and pipeline requests should hit this store after boot.
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::*;

mod plan;
pub(super) use plan::finish;

static ON: OnceLock<bool> = OnceLock::new();
static LIVE: Mutex<Option<Arc<Registry>>> = Mutex::new(None);
static DIRTY: AtomicBool = AtomicBool::new(false);
pub(super) fn dirty() -> bool { DIRTY.load(Acquire) }
static SEALED_DEVICE: AtomicBool = AtomicBool::new(false);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

pub(super) fn sealed() -> bool { SEALED_DEVICE.load(Acquire) }
pub(super) fn tracing() -> bool {
    static TRACE: OnceLock<bool> = OnceLock::new();
    *TRACE.get_or_init(|| std::env::var("RAC_R8_TRACE").as_deref() == Ok("1"))
}

pub(super) fn inventory(sets: usize, scenes: usize) {
    TOTAL.store(plan::FIXED + sets + scenes, Release);
    crate::loadlog::say(|| format!("shader boot plan {sets} material sets + {scenes} scene variants + {} other groups", plan::FIXED));
}

static DONE: AtomicUsize = AtomicUsize::new(0);

pub fn enabled() -> bool {
    *ON.get_or_init(|| cfg!(windows) && std::env::var("RAC_SHADER_BOOT").map_or_else(
        |_| cfg!(feature="scene-winner") && std::env::var_os("RAC_P5_SCENES").is_some(),
        |value| value == "1",
    ))
}

/// Only a published, complete inventory can release a playable frame.
/// Device creation and an empty counter are both too early.
pub fn ready() -> bool {
    if !enabled() { return true; }
    let (done,total) = counts();
    // More than planned: the test server's second renderer builds sets of the background too (gpu/again.rs), its orders waited for ever.
    sealed() && total != 0 && done >= total
}

pub(super) fn counts() -> (usize, usize) {
    (DONE.load(Acquire), TOTAL.load(Acquire))
}

pub(super) fn step(name: &str) {
    if !enabled() {
        return;
    }
    if sealed() || UNCOUNTED.get() { return; } // [P85 FIRST START] a set of the background
    let n = DONE.fetch_add(1, AcqRel) + 1;
    let m = TOTAL.load(Acquire);
    crate::loadlog::say(|| if m == 0 {
        // Count only completed milestones. Name the next work explicitly
        // so a log that stops here identifies the pending group as well.
        let next = match name {
            "modules" => "HUD and sky",
            "HUD and sky" => "world",
            "world" => "shadows and post",
            _ => "material and scene inventory",
        };
        format!("shader setup {n} {name} complete, next {next}, GPU errors {}", super::gpu_errors::count())
    }
        else { format!("shader boot {n}/{m} {name}") });
}

type Groups = Vec<Option<BindGroupLayout>>;
type Key = (
    Option<PipelineLayout>,
    ShaderModule,
    Option<ShaderModule>,
    String,
);
struct Table<K, V, const SEALED: bool = true>(Mutex<HashMap<K, Arc<OnceLock<V>>>>);

impl<K, V, const SEALED: bool> Default for Table<K, V, SEALED> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<K: Eq + Hash, V: Clone, const SEALED: bool> Table<K, V, SEALED> {
    fn fetch(&self, reg: &Registry, key: K, name: &str, build: impl FnOnce() -> V) -> V {
        // Never hold the map across driver calls, other keys can compile concurrently.
        let cell = self.0.lock().unwrap().entry(key).or_default().clone();
        cell.get_or_init(|| {
            if SEALED && reg.closed.load(Acquire) {
                eprintln!("shader boot MISS after seal: {name}");
                // Preserve rendering if a variant escaped the startup inventory.
            }
            build()
        })
        .clone()
    }
    fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

struct Registry {
    device: Device,
    closed: AtomicBool,
    shaders: Table<String, ShaderModule>,
    groups: Table<Vec<BindGroupLayoutEntry>, BindGroupLayout, false>,
    layouts: Table<(Groups, u32), PipelineLayout, false>,
    render: Table<Key, RenderPipeline>,
    compute: Table<Key, ComputePipeline>,
    explicit: Mutex<HashMap<PipelineLayout, Groups>>,
    inputs: Mutex<HashMap<RenderPipeline, Groups>>,
}

pub(crate) fn begin(d: &Device) {
    if !enabled() {
        return;
    }
    DIRTY.store(false, Release);
    SEALED_DEVICE.store(false, Release);
    TOTAL.store(0, Release);
    DONE.store(0, Release);
    let mut now = LIVE.lock().unwrap();
    // The test server's second renderer on the same device (gpu/again.rs): everything built stays.
    if let Some(r) = now.as_ref().filter(|r| &r.device == d) {
        r.closed.store(false, Release);
        return;
    }
    *now = Some(Arc::new(Registry {
        device: d.clone(),
        closed: AtomicBool::new(false),
        shaders: Default::default(),
        groups: Default::default(),
        layouts: Default::default(),
        render: Default::default(),
        compute: Default::default(),
        explicit: Default::default(),
        inputs: Default::default(),
    }));
}

fn live(d: &Device) -> Option<Arc<Registry>> {
    if !enabled() {
        return None;
    }
    LIVE.lock()
        .unwrap()
        .as_ref()
        .filter(|r| &r.device == d)
        .cloned()
}

pub(crate) fn group(d: &Device, desc: &BindGroupLayoutDescriptor<'_>) -> BindGroupLayout {
    let Some(r) = live(d) else {
        return d.create_bind_group_layout(desc);
    };
    r.groups.fetch(
        &r,
        desc.entries.to_vec(),
        desc.label.unwrap_or("bind group layout"),
        || d.create_bind_group_layout(desc),
    )
}

pub(crate) fn layout(d: &Device, desc: &PipelineLayoutDescriptor<'_>) -> PipelineLayout {
    let Some(r) = live(d) else {
        return d.create_pipeline_layout(desc);
    };
    let groups: Groups = desc.bind_group_layouts.iter().map(|g| g.cloned()).collect();
    r.layouts.fetch(
        &r,
        (groups.clone(), desc.immediate_size),
        desc.label.unwrap_or("pipeline layout"),
        || {
            let v = d.create_pipeline_layout(desc);
            r.explicit.lock().unwrap().insert(v.clone(), groups);
            v
        },
    )
}

// A fresh backend handle returned by get_bind_group_layout isn't a stable key.
// For repeated explicit layouts use the exact BGL from the creating descriptor.
pub(crate) fn input(p: &RenderPipeline, i: u32) -> BindGroupLayout {
    if enabled() {
        if let Some(r) = LIVE.lock().unwrap().as_ref() {
            if let Some(Some(g)) = r
                .inputs
                .lock()
                .unwrap()
                .get(p)
                .and_then(|v| v.get(i as usize))
            {
                return g.clone();
            }
        }
    }
    p.get_bind_group_layout(i)
}

/// [b159 Q4-3] (the function of the R&C1 / R&C2 ray tracing tree) A module of the program: without naga's counter in every
/// loop and its ray query state tracking (the drivers cannot fold them away). Bounds checks stay. Only the modules with ray queries,
/// where it was measured there (1.5 ms a frame); every other module and the player's ReShade effects keep the counter: a driver may
/// turn a loop it cannot prove to end into anything. RAC_TUNE=shader_loop_guard=1: the guarded modules.
fn module(d: &Device, desc: ShaderModuleDescriptor<'_>) -> ShaderModule {
    // devtune::wgsl does not see generated scene programs. Dump their
    // complete, specialized text as compiled, once per registry miss.
    if let ShaderSource::Wgsl(src) = &desc.source {
        crate::devtune::dump("module", src);
    }
    let start = std::time::Instant::now();
    let m = module_inner(d, desc);
    WGSL_NS.fetch_add(start.elapsed().as_nanos() as usize, Relaxed);
    m
}

/// [P83] Reading and checking the WGSL texts, over all threads (nanoseconds).
static WGSL_NS: AtomicUsize = AtomicUsize::new(0);

/// [P83] Where the start's shader time went: one line at the seal. Thread seconds, so with 8 threads up to 8 a second.
fn split_line() {
    let s = |n: u64| n as f64 / 1e9;
    #[cfg(windows)]
    let (spirv, driver) = (s(wgpu::hal::vulkan::rac_split::SPIRV.load(Relaxed)), s(wgpu::hal::vulkan::rac_split::DRIVER.load(Relaxed)));
    #[cfg(not(windows))]
    let (spirv, driver) = (0., 0.);
    eprintln!("shader boot time: ours {:.1} s reading WGSL + {spirv:.1} s making SPIR-V, driver {driver:.1} s (sums over all threads), {:.1} s after the start", s(WGSL_NS.load(Relaxed) as u64), crate::loadlog::secs());
}

fn module_inner(d: &Device, desc: ShaderModuleDescriptor<'_>) -> ShaderModule {
    let own = desc.label != Some("reshade") && matches!(&desc.source, ShaderSource::Wgsl(s) if s.contains("rayQueryInitialize"));
    if !own || crate::devtune::f32("shader_loop_guard", 0.) > 0.5 {
        return d.create_shader_module(desc);
    }
    let checks = wgpu::ShaderRuntimeChecks { force_loop_bounding: false, ray_query_initialization_tracking: false, ..wgpu::ShaderRuntimeChecks::checked() };
    // SAFETY: the sources are the program's own; their loops have fixed bounds and every ray query is initialized before use.
    unsafe { d.create_shader_module_trusted(desc, checks) }
}

pub(crate) fn shader(d: &Device, mut desc: ShaderModuleDescriptor<'_>) -> ShaderModule {
    use crate::viewer::{few_rays, shader_room, studio::trace::no_rays};
    let amd = shader_room::amd(d);
    if amd && let ShaderSource::Wgsl(s) = &desc.source {
        let text = few_rays::text(s).into_owned();
        desc.source = ShaderSource::Wgsl(text.into());
    }
    if no_rays::off() && let ShaderSource::Wgsl(s) = &desc.source {
        // rt_off_shadow: 1 = shadows of the sun and the lamps stay, 0 = no ray at all
        let text = no_rays::without(s, crate::devtune::f32("rt_off_shadow", 1.) > 0.5).into_owned();
        desc.source = ShaderSource::Wgsl(text.into());
    }
    let large = matches!(&desc.source, ShaderSource::Wgsl(s) if amd && shader_room::large(d, s));
    let m = shared(d, desc);
    if large { shader_room::note(&m); }
    m
}

fn shared(d: &Device, desc: ShaderModuleDescriptor<'_>) -> ShaderModule {
    let Some(r) = live(d) else {
        let _factory = crate::viewer::framecsv::events::event("shader", desc.label.unwrap_or("unnamed"), 1);
        return module(d, desc); // [b159 Q4-3]
    };
    let ShaderSource::Wgsl(src) = &desc.source else {
        panic!("expected WGSL for {:?}", desc.label)
    };
    r.shaders.fetch(
        &r,
        src.to_string(),
        desc.label.unwrap_or("unnamed WGSL"),
        || {
            let _factory = crate::viewer::framecsv::events::event("shader", desc.label.unwrap_or("unnamed"), 1);
            module(d, desc) // [b159 Q4-3]
        },
    )
}

/// RAC_TUNE=one_shader=1 (off): one pipeline after another in the whole program, each named in the log as it begins and ends. AMD's Windows
/// driver takes gigabytes of main memory while the start's large pipelines are built beside each other (report DC-R3-AMD).
struct One(Option<std::sync::MutexGuard<'static, ()>>, String, std::time::Instant);
fn one_by_one(kind: &str, name: &str, entry: Option<&str>) -> Option<One> {
    if crate::devtune::f32("one_shader", 0.) < 0.5 { return None; }
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let what = format!("{kind} {name:?} {entry:?}");
    eprintln!("one shader: begin {what} at={:.2}", crate::loadlog::secs());
    Some(One(Some(g), what, std::time::Instant::now()))
}
impl Drop for One {
    fn drop(&mut self) {
        eprintln!("one shader: end {} ms={} at={:.2}", self.1, self.2.elapsed().as_millis(), crate::loadlog::secs());
        self.0.take();
    }
}

// Keep the actual layout and module handles. Only value fields enter the
// in-process state string. Keep render labels for the glass backend hook. Omit cache pointers.
fn creation<T>(kind: &str, name: &str, entry: Option<&str>, site: &std::panic::Location<'_>, make: impl FnOnce() -> T) -> T {
    halt();
    let _busy = Busy::new();
    MADE.set(MADE.get() + 1);
    let _factory = crate::viewer::framecsv::events::event(kind, name, 1);
    let late = sealed();
    if late { DIRTY.store(true, Release); }
    let _one = one_by_one(kind, name, entry);
    let start = std::time::Instant::now();
    let value = make();
    if start.elapsed().as_millis() > 300 { *BUILT.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now()); }
    if !late && !tracing() { return value; }
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let thread = std::thread::current();
    eprintln!("shader CREATE phase={} kind={kind} name={name:?} entry={entry:?} from={site} ms={ms:.3} thread={:?}/{:?} at={:.3}",
        if late { "after-seal" } else if enabled() { "boot" } else { "off" },
        thread.name(), thread.id(), crate::loadlog::secs());
    value
}

#[track_caller]
pub(crate) fn render(d: &Device, desc: &RenderPipelineDescriptor<'_>) -> RenderPipeline {
    let name = desc.label.or(desc.vertex.entry_point).unwrap_or("render");
    let entry = desc.fragment.as_ref().and_then(|f| f.entry_point);
    let site = std::panic::Location::caller();
    let Some(r) = live(d) else {
        return creation("render", name, entry, site, || d.create_render_pipeline(desc));
    };
    let v = &desc.vertex;
    let f = desc.fragment.as_ref();
    let state = format!(
        "{:?}",
        (
            desc.label,
            v.entry_point,
            &v.compilation_options,
            v.buffers,
            desc.primitive,
            &desc.depth_stencil,
            desc.multisample,
            desc.multiview_mask,
            f.map(|s| (s.entry_point, &s.compilation_options, s.targets))
        )
    );
    let key = (
        desc.layout.cloned(),
        v.module.clone(),
        f.map(|s| s.module.clone()),
        state,
    );
    r.render.fetch(
        &r,
        key,
        desc.label.or(v.entry_point).unwrap_or("render"),
        || {
            let cache = super::pipewarm::cache();
            let _room = super::shader_room::wait(f.map_or(&v.module, |s| &s.module));
            let p = creation("render", name, entry, site, || d.create_render_pipeline(&RenderPipelineDescriptor {
                cache: desc.cache.or_else(|| cache.as_ref().map(|c| &c.cache)),
                ..desc.clone()
            }));
            if let Some(groups) = desc
                .layout
                .and_then(|l| r.explicit.lock().unwrap().get(l).cloned())
            {
                r.inputs.lock().unwrap().insert(p.clone(), groups);
            }
            p
        },
    )
}

#[track_caller]
pub(crate) fn compute(d: &Device, desc: &ComputePipelineDescriptor<'_>) -> ComputePipeline {
    let name = desc.label.or(desc.entry_point).unwrap_or("compute");
    let site = std::panic::Location::caller();
    let Some(r) = live(d) else {
        return creation("compute", name, desc.entry_point, site, || d.create_compute_pipeline(desc));
    };
    let state = format!("{:?}", (desc.entry_point, &desc.compilation_options));
    let key = (desc.layout.cloned(), desc.module.clone(), None, state);
    r.compute.fetch(
        &r,
        key,
        desc.label.or(desc.entry_point).unwrap_or("compute"),
        || {
            let cache = super::pipewarm::cache();
            let _room = super::shader_room::wait(desc.module);
            creation("compute", name, desc.entry_point, site, || d.create_compute_pipeline(&ComputePipelineDescriptor {
                cache: desc.cache.or_else(|| cache.as_ref().map(|c| &c.cache)),
                ..desc.clone()
            }))
        },
    )
}

/// [P85 FIRST START] Sets and maps the start left for the background, still to be built.
pub fn later_left() -> usize { super::metalpipe::boot::groups::left() }

/// The program ends: no further job of the background is begun.
pub fn stop_later() { super::metalpipe::boot::groups::stop() }

/// Shader work under way: a driver call, or a job of the background with its cache file. The end of the program waits for it (closing.rs).
pub(super) struct Busy;
/// This thread's shaders are made ahead of the step that counts them (metalpipe/ahead.rs).
pub(super) fn uncounted() { UNCOUNTED.set(true); }
thread_local! { static UNCOUNTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Driver calls this thread has made so far.
pub(super) fn made() -> usize { MADE.get() }
thread_local! { static MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
static BUSY: AtomicUsize = AtomicUsize::new(0);
thread_local! { static MINE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
impl Busy {
    pub(super) fn new() -> Busy {
        MINE.set(MINE.get() + 1);
        BUSY.fetch_add(1, AcqRel);
        Busy
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        MINE.set(MINE.get() - 1);
        BUSY.fetch_sub(1, AcqRel);
    }
}
pub fn busy() -> bool { BUSY.load(Acquire) != 0 }

/// Before each driver call. The program ends: this thread begins no further shader, also not the next one of the set it is in. What it has
/// built is written, then it stands still until the process is gone. In play the render thread goes on: it is to come to its end by itself.
fn halt() {
    if !super::metalpipe::boot::groups::stopped() || !crate::closing::fast() || sealed() && std::thread::current().name() == Some("studio-render") { return; }
    super::pipewarm::save_mine();
    BUSY.fetch_sub(MINE.get(), AcqRel);
    loop { std::thread::park(); }
}

/// How long ago the driver last really worked on a shader (a stored one takes a few ms), None = not in this run.
pub fn built_ago() -> Option<std::time::Duration> { BUILT.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed()) }
static BUILT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Threads of that background work: 0 = beside a running game (`build_gate::beside_game`), more for `--prepare`.
pub static LATER_THREADS: AtomicUsize = AtomicUsize::new(0);

/// [P85 FIRST START] This thread gives way to the game (a background build). [P89] Idle priority: it only gets what nobody else wants
/// (a laptop with six cores lost a third of its speed to builders one step below normal).
pub(crate) fn below_normal() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> isize;
            fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        }
        // SAFETY: plain calls on this thread's own pseudo handle; -15 = THREAD_PRIORITY_IDLE.
        unsafe { SetThreadPriority(GetCurrentThread(), -15) };
    }
}

/// The whole program gives way to everything else on the PC (a tool run).
pub(crate) fn program_below_normal() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn SetPriorityClass(process: isize, class: u32) -> i32;
        }
        // SAFETY: plain calls on this process's own pseudo handle; 0x4000 = BELOW_NORMAL_PRIORITY_CLASS.
        unsafe { SetPriorityClass(GetCurrentProcess(), 0x4000) };
    }
}

fn seal(d: &Device) {
    let r = live(d).expect("shader boot device");
    r.closed.store(true, Release);
    SEALED_DEVICE.store(true, Release);
    if let Some(cache) = super::pipewarm::cache() {
        cache.save();
    }
    split_line();
    eprintln!(
        "shader boot sealed: {} modules, {} render, {} compute",
        r.shaders.len(),
        r.render.len(),
        r.compute.len()
    );
}

// The GS capture can have its own Vulkan device. Its existing pool owns
// the 13 kernels and its own disk cache. Serialize admission, including
// the prestart worker which can arrive before the window device exists.
static CAPTURE: Mutex<bool> = Mutex::new(false);
pub(crate) fn capture<T>(open: impl FnOnce() -> Option<T>) -> Option<T> {
    if !enabled() {
        return open();
    }
    let mut attempted = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if *attempted {
        eprintln!("shader boot MISS: gs capture / 13 kernels; opening through the normal path");
    }
    *attempted = true;
    open()
}
pub(crate) fn close_capture<T>(open: impl FnOnce() -> Option<T>) -> Option<T> {
    let mut attempted = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if *attempted {
        return None;
    }
    *attempted = true;
    open()
}
