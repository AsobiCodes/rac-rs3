//! Enumerate the sets reachable by material, mirror, pass_world and pass_tail.
//! Build on bounded, joined threads. No asynchronous queue survives sealing.
use super::{AUX_VIEW, Gpu, MATTE, Pipes};
#[path="groups.rs"]
pub(crate) mod groups;
#[path="ahead.rs"]
pub(in crate::viewer) mod ahead;
use groups::Job;
const SETS: [usize; 6] = [0, 1, 2, 3, 6, 7];

impl<T: Send + Sync + 'static> Pipes<T> {
    fn schedule(&self, jobs: &mut Vec<Job>, opaque: bool) {
        let mut sets = SETS.to_vec();
        if opaque && std::env::var_os("RAC_WGSL_DIR").is_none() {
            if std::env::var_os("RAC_METAL_WGSL").is_none()
                && !crate::devtune::turned_off("fullmirror")
            {
                sets.extend([1 | AUX_VIEW, 3 | AUX_VIEW, 7 | AUX_VIEW]);
            }
            if crate::viewer::metalfx::soft_metal() { sets.push(1 | MATTE); }
        }
        for index in sets {
            let p = Self { inner: self.inner.clone() };
            groups::queue(jobs, p.inner.name(), p.inner.tag, index, move || {
                p.get(index);
                crate::viewer::registry::step(p.inner.name());
            });
        }
    }

    fn families(&self, jobs: &mut Vec<Job>, opaque: bool, families: &[usize], rooms: &[usize]) {
        self.schedule(jobs, opaque);
        if !opaque {
            // The very same per-device VRS and immutable environment choice as glass::ranges.
            self.glass(crate::viewer::gpu::glass::height()).schedule(jobs, false);
        }
        // The post-volume winner pass only reads base set indices. Mirror
        // and matte select the unspecialized pipelines unless studio_family
        // was explicitly requested on the main opaque pass.
        for &family in families {
            let p = self.inner.families[family].get_or_init(|| self.variant((family + 1) << 5));
            p.schedule(jobs, opaque && crate::devtune::f32("studio_family",0.)>0.5);
            if !opaque {
                p.glass(crate::viewer::gpu::glass::height()).schedule(jobs, false);
            }
        }
        // Keep the wrappers too. Revisiting a room must not enqueue even
        // a cache lookup or a driver-cache checkpoint on the worker pool.
        if opaque {
            let mut map = std::collections::HashMap::new();
            for &code in rooms {
                let tag = (2 | ((code + 1) << 2)) << 5;
                let variant = self.variant(tag);
                variant.schedule(jobs, true);
                map.insert(code, variant);
            }
            let _ = self.inner.boot_rooms.set(map);
        }
    }
}

pub(in crate::viewer) fn identify(g: &Gpu) {
    macro_rules! names {
        ($obj:ident, $prefix:literal, $($field:ident),+) => {
            $(let _ = $obj.$field.inner.owner.set(concat!($prefix, ".", stringify!($field)));)+
        };
    }
    names!(g, "world", pipeline, pipeline_cull, moby_pipelines, moby_cull,
        shrub_pipelines, tfrag_pipeline, tfrag_pipeline_lt, tie_pipelines);
    let p = &g.props_gpu;
    names!(p, "props", pipeline, pipeline_cull, moby_pipelines, moby_cull);
    if let Some(b) = &g.bindless {
        names!(b, "bindless", pipeline, pipeline_cull, shrub_faded, tie);
    }
}

pub(in crate::viewer) fn run(g: &Gpu, src: &str, scenes:usize) {
    let mut jobs = Vec::new();
    let rooms =
        if g.p5_pipeline.is_some() && src.contains("override ST_FIXED_ROOM") && crate::devtune::f32("studio_room", 0.) > 0.5 {
            crate::viewer::studio::boot_rooms()
        } else {
            Vec::new()
        };
    let fixed = if g.p5_pipeline.is_none() || !src.contains("override ST_FIXED_FAMILY") {
        Vec::new()
    } else if crate::devtune::f32("studio_family",0.)>0.5 {
        vec![0,1,2]
    } else {
        #[cfg(feature="scene-winner")]
        let selected = crate::viewer::studio::winner::startup::families(&g.device);
        #[cfg(not(feature="scene-winner"))]
        let selected:Vec<usize> = Vec::new();
        selected
    };
    let p = &g.props_gpu;
    for (a, b, c, d) in [
        (
            &g.pipeline,
            &g.pipeline_cull,
            &g.moby_pipelines,
            &g.moby_cull,
        ),
        (
            &p.pipeline,
            &p.pipeline_cull,
            &p.moby_pipelines,
            &p.moby_cull,
        ),
    ] {
        a.families(&mut jobs, true, &fixed, &rooms);
        b.families(&mut jobs, true, &fixed, &rooms);
        c.families(&mut jobs, false, &fixed, &[]);
        d.families(&mut jobs, false, &fixed, &[]);
    }
    g.shrub_pipelines.schedule(&mut jobs, false);
    g.tfrag_pipeline.schedule(&mut jobs, false);
    g.tfrag_pipeline_lt.schedule(&mut jobs, false);
    g.tie_pipelines.schedule(&mut jobs, true);
    if let Some(b) = &g.bindless {
        b.tie.schedule(&mut jobs, true);
        b.pipeline.schedule(&mut jobs, true);
        b.pipeline_cull.schedule(&mut jobs, true);
        b.shrub_faded.schedule(&mut jobs, false);
    }
    groups::ARRAYS.store(g.bindless.is_some(),std::sync::atomic::Ordering::Relaxed);
    // [P85 FIRST START] What the later steps would build one after another (47, 24 and twice 5 s in a first start).
    let mut beside:Vec<Box<dyn FnOnce()+Send+'_>>=Vec::new();
    if let Some(w)=g.bindless.as_ref().and_then(|b|b.worldz.as_ref()) {
        beside.push(Box::new(move||w.boot()));
    }
    if src.contains("fn fs_moby_fire_a(") {
        let (d,m)=(g.device.clone(),p.maker.clone());
        beside.push(Box::new(move||{crate::viewer::gpu::moby_fire::pipelines(&|fs,blend,write,cmp,cull|m.make(&d,fs,blend,write,cmp,cull));}));
    }
    #[cfg(feature="scene-winner")]
    if src.contains("fn fs_optic_source(") && src.contains("fn fs_optic_b(") {
        let (d,pg)=(g.device.clone(),&g.props_gpu);
        beside.push(Box::new(move||crate::viewer::studio::winner::optic_ahead(&d,&pg.maker,&pg.moby_pipelines)));
    }
    groups::build(&g.device,jobs,scenes,beside);
}
