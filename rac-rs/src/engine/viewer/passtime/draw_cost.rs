//! Diagnostic-only timestamp pairs in the existing query set. Leave the lap
//! cursor alone so the outer role and ordered totals retain their meaning.
use super::{Ordering, PAIRS, intern, timer};
use crate::viewer::{Draw, Scene};
use wgpu::{QuerySet, RenderPass};
type Mark = Option<(&'static QuerySet, u32)>;

pub(in crate::viewer) fn enabled() -> bool {
    static FIELD: crate::serve::PerOrder<(u64,u64)> = crate::serve::PerOrder::new();
    let (target,span) = *FIELD.get_or_init(|| {
        let first = crate::devtune::f32("s09_draw_field", 0.) as u64;
        let n = crate::devtune::f32("s09_draw_span", 1.).clamp(1.,48.) as u64;
        (first, n)
    });
    target != 0 && crate::viewer::framecsv::FIELD.load(Ordering::Relaxed).wrapping_sub(target) < span
}

pub(in crate::viewer) fn begin(
    pass: &mut RenderPass<'_>,
    scene: Option<&Scene>,
    kind: &str,
    round: usize,
    d: &Draw,
) -> Mark {
    if !enabled() {
        return None;
    }
    let t = timer().filter(|t| t.inside)?;
    let mut labels = t.labels.lock().ok()?;
    // Keep at least half the ring for later top-level passes. No recycled IDs.
    if t.next.load(Ordering::Relaxed) >= PAIRS / 2 {
        static WARN: std::sync::Once = std::sync::Once::new();
        WARN.call_once(|| eprintln!("s09 draw budget reached; partial list"));
        return None;
    }
    let i = t.next.fetch_add(1, Ordering::Relaxed);
    let key = scene.and_then(|s| {
        s.tex_slots
            .iter()
            .find(|(_, v)| **v == d.texture)
            .map(|(k, _)| *k)
    });
    let mut slots = Vec::new();
    if matches!(kind, "prop" | "opaque") {
        if let Some(s) = scene {
            for (slot, runs) in s.slot_runs.iter().enumerate() {
                if runs
                    .iter()
                    .any(|&(_, a, n)| n > 0 && a < d.start + d.count && d.start < a + n)
                {
                    if let Some(i)=s.props_inst.get(slot) {
                        let alpha=s.tie_alpha.bound(d.texture);
                        let extra=s.tie_alpha.ordered(d.texture,&s.bind_groups);
                        let field=crate::viewer::framecsv::FIELD.load(Ordering::Relaxed);
                        eprintln!("#s09item f={field} slot={slot} id={:x?} key={key:x?} alpha={alpha:?} extra={extra:?} k={:?} a={:?} tint={:?} light={:?} cull={} inst={} word={:x?}",
                            s.props_class.get(slot),i.k,i.a,i.tint,i.light,d.cull,d.inst,s.slot_words.get(d.texture));
                    }
                    slots.push(slot);
                }
            }
        }
    }
    let field = crate::viewer::framecsv::FIELD.load(Ordering::Relaxed);
    labels.push(intern(&format!("#s09 f={field} q={i} kind={kind} round={round} tex={} key={key:x?} start={} tri={} slots={slots:?}",d.texture,d.start,d.count/3)));
    drop(labels);
    pass.write_timestamp(&t.qs, 2 * i);
    Some((&t.qs, 2 * i + 1))
}

pub(in crate::viewer) fn end(pass: &mut RenderPass<'_>, mark: Mark) {
    if let Some((q, i)) = mark {
        pass.write_timestamp(q, i);
    }
}

pub(super) const EXTRA: [&str; 12] = [
    "winner private AS",
    "winner cull",
    "winner compact",
    "winner fine depth",
    "winner coarse depth",
    "winner effects",
    "winner bright",
    "lap volume and marker",
    "lap pre-blend remainder",
    "lap late and additive",
    "lap fur shells",
    "lap quads",
];
