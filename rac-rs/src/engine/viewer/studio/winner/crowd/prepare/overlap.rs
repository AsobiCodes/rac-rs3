//! Prepare geometry while the owner gathers textures. Only owned, immutable
//! classes cross the worker boundary. No page, instance, queue or GPU handles
//! enter the job. At insertion the owner consumes a finished plan or packs
//! normally, without joining, polling or locking the worker.
use super::{Chart, Live, Plan, Run, TintRun, Vertex, Window};
use super::super::{MobyClass, colour, known, picture_key};
use crate::viewer::{bgpool, gpu::{pixels, plan64::Images}, liquid, profile};
use std::sync::{Arc, OnceLock, Weak};

const LIMIT: usize = 3;
const MAX_BYTES: usize = 12 << 20;
type Name = (u32, u64);
type ResultCell = Arc<OnceLock<Option<Ready>>>;

#[derive(Default)]
pub(in crate::viewer::studio::winner::crowd) struct Queue(Vec<Request>);

struct Request {
    epoch: pixels::Epoch,
    class: Weak<MobyClass>,
    name: Name,
    age: u8,
    result: ResultCell,
}

struct Ready {
    chart: Chart,
    required: usize,
    plan: Plan,
}

impl super::super::super::Stage {
    pub(in crate::viewer) fn offer_cast_geometry(&mut self, unit: u32, id: u64,
        class: &Arc<MobyClass>) -> bool {
        let Some(c) = self.actors.as_mut().and_then(|a| a.crowd.as_mut()) else { return false };
        if !c.general || c.overlap.0.len() >= LIMIT || bgpool::local_frame_threads() < 3
            || rayon::current_thread_index().is_none() || cfg!(panic = "abort") || crate::serve::on()
            || crate::devtune::f32("cast_overlap", 0.) <= 0.5
            || crate::devtune::f32("cast_fast", 0.) <= 0.5
            || crate::devtune::f32("cast_prime", 0.) <= 0.5
            || crate::devtune::f32("cast_layout", 0.) > 0.5
            || picture_key(id).is_some() || liquid::worn(unit, id)
        { return false; }
        let m = &class.mesh;
        let n = m.positions.len();
        if !(16384..=98304).contains(&n) || !(8192..=98304).contains(&m.faces.len())
            || n > 3 * m.faces.len() || m.normals.len() != n || m.uvs.len() != n
            || !m.colours.is_empty() || !class.flat.is_empty()
            || (!class.skin.is_empty() && class.skin.len() != n)
            || m.name == "rigid/glacier" || m.name.starts_with("costume/")
        { return false; }
        let name = (unit, id);
        let epoch = pixels::epoch();
        if c.overlap.0.iter().any(|r| r.matches(epoch, name, class)) { return false; }

        let _span = profile::span("cast_offer");
        profile::span_add("cast_offer_v", n as f32 * 1e-3);
        let result = ResultCell::default();
        let owner = Arc::downgrade(class);
        c.overlap.0.push(Request {
            name, epoch, age: 0, class: owner.clone(), result: result.clone(),
        });
        // The local render pool registers its caller with use_current_thread.
        // Free Rayon jobs submitted here go to that same registry.
        rayon::spawn_fifo(move || {
            let ready = pixels::attempt(|| {
                let class = owner.upgrade()?;
                if pixels::epoch() != epoch { return None; }
                Ready::pack(&class, name)
            }).flatten();
            let _ = result.set(ready);
        });
        true
    }
}

impl Request {
    fn matches(&self, epoch: pixels::Epoch, name: Name, class: &Arc<MobyClass>) -> bool {
        self.epoch == epoch && self.name == name && self.class.as_ptr() == Arc::as_ptr(class)
    }
}

impl Queue {
    pub(in crate::viewer::studio::winner::crowd) fn age(&mut self) {
        self.0.retain_mut(|r| {
            r.age = r.age.saturating_add(1);
            // Never replace a running job with another one beyond the cap.
            r.result.get().is_none() || (r.age <= 3 && r.class.strong_count() != 0)
        });
    }

    pub(in crate::viewer::studio::winner::crowd) fn take(&mut self, a: &Live<'_>,
        chart: Chart, typed: bool, wet: Option<&Window>) -> Option<Plan> {
        if self.0.is_empty() || !typed || wet.is_some() || a.costume_crc != 0 { return None; }
        let epoch = pixels::epoch();
        let at = self.0.iter().position(|r| r.age <= 3 && r.matches(epoch, (a.class_id, a.id), a.class))?;
        let _lookup = profile::span("cast_lookup");
        let n = a.class.mesh.positions.len() as f32 * 1e-3;
        if self.0[at].result.get().is_none() {
            profile::span_add("cast_pending_v", n);
            return None;
        }
        let req = self.0.swap_remove(at);
        let ready = Arc::try_unwrap(req.result).ok()?.into_inner()??;
        let plan = ready.finish(a, chart)?;
        profile::span_add("cast_overlap_v", n);
        Some(plan)
    }
}

impl Ready {
    fn pack(class: &Arc<MobyClass>, (class_id, id): Name) -> Option<Self> {
        // Only palette presence and a valid range affect Crowd::weights.
        // No palette contents enter this plan. A live palette must cover
        // every positively weighted joint before the plan may be consumed.
        let palette = [[0.; 12]; 256];
        let textures = Images::default();
        let tint = (class.colour_start < class.mesh.positions.len()).then_some(0);
        let a = Live {
            class_id, id, class, textures: &textures, alpha: 128, additive: false,
            detailed: false, raw_tint: None, slot: 0, record: 0, part: 0, costume_crc: 0,
            stretched: false, warp: None, tint, axes: [[0.; 3]; 3], origin: [0.; 3], scale: 1.,
            pose: (!class.skin.is_empty()).then_some(&palette[..]),
        };
        let chart = known::Cache::default().chart(&a, true, true).ok()?;
        if !chart.figure && !chart.equipment && !chart.on_page && class.skin.is_empty()
            && class.metal.is_empty() && tint.is_none() { return None; }
        let plan = Plan::prime(&a, chart, None)?;
        let bytes = plan.vertices.capacity() * size_of::<Vertex>() + plan.indices.capacity() * 4
            + plan.runs.capacity() * size_of::<Run>() + plan.patches.capacity() * size_of::<TintRun>();
        if bytes > MAX_BYTES { return None; }
        let mut required = 0;
        if !class.skin.is_empty() {
            for v in &plan.vertices {
                for j in 0..3 {
                    if v[10 + j] > 0.000001 { required = required.max(v[13 + j] as usize + 1); }
                }
            }
        }
        Some(Self { chart, required, plan })
    }

    fn finish(mut self, a: &Live<'_>, chart: Chart) -> Option<Plan> {
        let old = self.chart;
        if old.bias.to_bits() != chart.bias.to_bits() || old.base != chart.base
            || old.figure != chart.figure || old.on_page != chart.on_page || old.equipment != chart.equipment
            || (!a.class.skin.is_empty() && !a.pose.is_some_and(|p| p.len() >= self.required))
        { return None; }
        // On plain tinted tails, tint presence selects style 46. Other
        // charts override that style, but still need the exact tint word.
        if a.class.colour_start < a.class.mesh.positions.len() && a.tint.is_none()
            && !chart.figure && !chart.on_page && !chart.equipment
            && a.class.mesh.faces.iter().any(|(_, face)| {
                face.iter().all(|&i| i as usize >= a.class.colour_start)
            })
        { return None; }
        let _span = profile::span("cast_overlap");
        let value = colour(a.tint);
        for run in &self.plan.patches {
            for v in &mut self.plan.vertices[run.offset as usize..(run.offset + run.len) as usize] {
                v[7] = value;
            }
        }
        Some(self.plan)
    }
}
