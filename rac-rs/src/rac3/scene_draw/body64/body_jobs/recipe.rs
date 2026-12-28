//! Exact keys in record order, then renderer changes in destination order.
use super::super::super::{MobyRec, Props, class_tint};
use super::super::{Instance, Offer, Picture};
use super::pack::{self, Binding, Draft, Patch};
use crate::studio::{self, NOBODY, alias};
use rac_engine::viewer::gpu::plan64::{HOST, Key, Layout, Slot, Source};
use rac_engine::viewer::{Gpu, studio::visor};
use rac_formats::mobies::{KEY_MASK, MobyClass};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Draw {
    record: u32,
    key: Key,
    slot: usize,
}

fn dressed(binding: Binding, unit: u32, palette: Option<usize>, skin: bool) -> (u32, Option<usize>) {
    if let Some((id, _, crc, joints, extra)) = binding
        && id == unit
    {
        let n = palette.map(|n| if skin && n == joints { n + extra } else { n });
        (crc, n)
    } else {
        (0, palette)
    }
}

fn key(o: &Offer, i: Instance, class_id: u32, c: &MobyClass, id: u64, binding: Binding, materials: u64) -> Key {
    let (costume_crc, palette) = dressed(binding, class_id, i.palette, !c.skin.is_empty());
    let tint = if crate::visor::is(class_id) {
        None
    } else {
        class_tint(i.tint, c).and(i.tint).map(|w| w & 0xffffff)
    };
    Key {
        unit: o.class.hdr,
        model: o.class.model,
        rev: o.class.rev,
        class_id,
        id,
        costume_crc,
        part: crate::moby_parts::split(class_id).1.map_or(0, |part| part + 1),
        palette,
        tint,
        detailed: alias(class_id) == class_id,
        alpha: i.alpha,
        additive: i.additive,
        stretched: c.joints == 0 && i.palette.is_none() && i.stretched,
        materials,
    }
}

fn instance(m: &MobyRec, c: &MobyClass) -> Instance {
    Instance {
        record: m.addr,
        palette: m.pose.as_ref().map(|p| p.len()),
        tint: m.tint,
        alpha: m.alpha,
        additive: m.additive,
        stretched: c.joints == 0
            && m.pose.is_none()
            && !crate::prop_stretch::live()
            && crate::prop_stretch::factors(m.rows).is_some(),
    }
}

fn classes(unit: u32, detail: bool, i: Instance, binding: Binding, glass: bool) -> impl Iterator<Item = u32> {
    let selected = if detail && !i.additive && i.alpha >= 64 {
        alias(unit)
    } else {
        unit
    };
    let pane =
        crate::visor::key(selected).filter(|_| glass && !i.additive && !binding.is_some_and(|b| b.1 == 4));
    [Some(selected), pane].into_iter().flatten()
}

fn predict(draft: &Draft, offers: &[Arc<Offer>], serial: u64) -> Option<(Vec<Draw>, HashMap<u32, Key>)> {
    let p = &draft.p;
    let mut draws = Vec::new();
    let mut spare = HashMap::new();
    for o in offers {
        let unit = o.class.hdr;
        super::stats::unit(unit);
        let id = *p
            .p9_identity
            .get(&unit)
            .or_else(|| super::why("predict_id", line!()))?;
        let alt = alias(unit);
        let detail = p.cast.has(alt) && !p.cast.pending(alt);
        let glass = visor::on() && crate::visor::key(alt).is_some_and(|k| p.decoded.contains_key(&k));
        for &i in &o.instances {
            for k in classes(
                unit,
                detail && !p.jobs.low.contains(&(unit, i.record)),
                i,
                draft.binding,
                glass,
            ) {
                let key = key(
                    o,
                    i,
                    k,
                    p.decoded
                        .get(&k)
                        .or_else(|| super::why("predict_variant", line!()))?,
                    id,
                    draft.binding,
                    serial,
                );
                draws.push(Draw {
                    record: i.record,
                    key,
                    slot: 0,
                });
                spare.entry(k).or_insert(key);
            }
        }
        // Inactive copies of a replaced variant must also lose the previous mesh.
        if draft.rebuilt.contains(&unit) {
            for k in pack::variants(unit).filter(|k| p.by_class.get(k).is_some_and(|v| !v.is_empty())) {
                let Some(class) = p.decoded.get(&k) else { continue };
                let other = key(
                    o,
                    *o.instances
                        .first()
                        .or_else(|| super::why("predict_empty", line!()))?,
                    k,
                    class,
                    id,
                    draft.binding,
                    serial,
                );
                spare.entry(k).or_insert(other);
            }
        }
    }
    Some((draws, spare))
}

pub(super) fn plan(
    draft: &mut Draft,
    offers: &[Arc<Offer>],
    base: Layout,
    serial: u64,
) -> Option<(Source, Vec<Draw>)> {
    let count = offers
        .iter()
        .try_fold(0usize, |n, o| n.checked_add(o.instances.len()))
        .or_else(|| super::why("plan", line!()))?;
    let old = draft.p.slots.len();
    let bytes = old
        .checked_add(count.checked_mul(4).or_else(|| super::why("plan", line!()))?)
        .and_then(|n| n.checked_add(16))
        .and_then(|n| n.checked_mul(1024))
        .or_else(|| super::why("plan", line!()))?;
    draft
        .charges
        .push(HOST.reserve(bytes).or_else(|| super::why("plan", line!()))?);
    draft.materials.serial = serial;
    let (mut draws, spare) = predict(draft, offers, serial)?;
    let p = &mut draft.p;
    let mut need = HashMap::new();
    for d in &draws {
        *need.entry(d.key.class_id).or_default() += 1usize;
    }
    let mut recast = p.give_back();
    for o in offers.iter().filter(|o| draft.rebuilt.contains(&o.class.hdr)) {
        for k in pack::variants(o.class.hdr) {
            if p.decoded.contains_key(&k) {
                continue;
            }
            for slot in p.by_class.remove(&k).into_iter().flatten() {
                p.slots[slot] = NOBODY;
                p.free.push(slot);
                recast.insert(slot, NOBODY);
            }
        }
    }
    p.grow_counts(need, &mut recast);
    let mut active = HashMap::new();
    let mut used = HashMap::<u32, usize>::new();
    for d in &mut draws {
        let k = d.key.class_id;
        let n = used.entry(k).or_default();
        d.slot = *p
            .by_class
            .get(&k)
            .or_else(|| super::why("plan", line!()))?
            .get(*n)
            .or_else(|| super::why("plan", line!()))?;
        *n += 1;
        active.insert(d.slot, d.key);
    }
    let mut changes = Vec::new();
    let mut keys = HashSet::new();
    let mut seen = HashSet::new();
    for (index, &k) in p.slots.iter().enumerate() {
        let replaced = spare.get(&k).is_some_and(|key| draft.rebuilt.contains(&key.unit));
        if index < old && !recast.contains_key(&index) && !replaced {
            continue;
        }
        let body = if k == NOBODY {
            None
        } else {
            let key = *active
                .get(&index)
                .or_else(|| spare.get(&k))
                .or_else(|| super::why("plan", line!()))?;
            let class = p.decoded.get(&k).or_else(|| super::why("plan", line!()))?;
            if seen.insert(k) {
                keys.extend(class.mesh.faces.iter().map(|f| f.0 & KEY_MASK));
            }
            Some((key, class.clone()))
        };
        changes.push(Slot { index, body });
    }
    if changes.is_empty() || !base.epoch.live() {
        return super::why("plan", line!());
    }
    if keys.iter().any(|&k| p.plain.open(k)) {
        return super::why("plan_page", line!());
    }
    let textures = p
        .tex
        .subset(keys)
        .or_else(|| super::why("plan_texture", line!()))?;
    let mut chains = std::mem::take(&mut draft.materials.chains);
    chains.retain(|k, _| textures.contains_key(k));
    let source = Source {
        base,
        classes: p.slots.clone(),
        changes,
        textures,
        chains,
    };
    source
        .valid(old)
        .then_some((source, draws))
        .or_else(|| super::why("plan_source", line!()))
}

pub(super) fn records_match(o: &Offer, list: &[MobyRec]) -> bool {
    list.iter()
        .filter(|m| m.class == o.class.hdr)
        .map(|m| instance(m, &o.class.class))
        .eq(o.instances.iter().copied())
}

// A part needs the current parent's identity. Other arrivals can grow after this swap.
fn parents(p: &Props, picture: &Picture, offers: &[Arc<Offer>]) -> bool {
    for (i, o) in offers.iter().enumerate() {
        let (root, part) = crate::moby_parts::split(o.class.hdr);
        if part.is_some()
            && picture
                .classes
                .iter()
                .any(|c| c.hdr == root && p.taken.get(&root) != Some(&c.rev))
            && !offers[..i].iter().any(|parent| parent.class.hdr == root)
        {
            return false;
        }
    }
    true
}

fn decline(name: &'static str, line: u32) -> bool {
    super::stats::note(name, line);
    false
}

pub(super) fn selected(
    p: &Props,
    g: &Gpu,
    picture: &Picture,
    list: &[MobyRec],
    eye: Option<[f32; 3]>,
    offers: &[Arc<Offer>],
    draws: &[Draw],
    patch: &mut Patch,
    source: &Source,
) -> bool {
    if !pack::stable(p) || !patch.agrees(p, &source.textures) {
        return decline("selected_layout", line!());
    }
    if !patch.materials.current() {
        return decline("selected_material", line!());
    }
    if !source.base.epoch.same(&picture.epoch) {
        return decline("selected_epoch", line!());
    }
    if !parents(p, picture, offers) {
        return decline("selected_parent", line!());
    }
    for o in offers {
        super::stats::unit(o.class.hdr);
        if !o.current(picture) {
            return decline("selected_revision", line!());
        }
        if !records_match(o, &picture.records) || !records_match(o, list) {
            return decline("selected_records", line!());
        }
    }
    let anchor = if rac_engine::viewer::studio::active(g.level) {
        studio::anchor(list)
    } else {
        let [x, y, z, _] = g.studio_anchor;
        [x, y, z]
    };
    if !patch
        .cast()
        .preview(&p.cast, g.level, g.fog_film, eye, anchor, studio::instances(list))
    {
        return decline("selected_places", line!());
    }
    let mut planned = draws.iter();
    let mut used = HashMap::<u32, usize>::new();
    for o in offers {
        let unit = o.class.hdr;
        super::stats::unit(unit);
        let alt = alias(unit);
        let glass = visor::on() && crate::visor::key(alt).is_some_and(|k| patch.model(k).is_some());
        for &i in &o.instances {
            let detail = patch.cast().applies(alt, i.record);
            for k in classes(unit, detail, i, patch.binding, glass) {
                let Some(d) = planned.next() else {
                    return decline("selected_key", line!());
                };
                let Some((class, id)) = patch.model(k) else {
                    return decline("selected_key", line!());
                };
                let now = key(o, i, k, class, id, patch.binding, patch.materials.serial);
                let n = used.entry(k).or_default();
                if d.record != i.record
                    || now != d.key
                    || patch.slot(k, *n) != Some(d.slot)
                    || source.classes.get(d.slot) != Some(&k)
                {
                    return decline("selected_key", line!());
                }
                *n += 1;
            }
        }
    }
    (planned.next().is_none() && patch.materials.current() && offers.iter().all(|o| o.current(picture)))
        || decline("selected_changed", line!())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn costume_changes_the_winner_palette_only_for_its_wearer() {
        let suit = Some((8, 2, 123, 111, 3));
        assert_eq!(dressed(suit, 8, Some(111), true), (123, Some(114)));
        assert_eq!(dressed(suit, 8, Some(110), true), (123, Some(110)));
        assert_eq!(dressed(suit, 9, Some(111), true), (0, Some(111)));
        assert_eq!(dressed(None, 8, Some(111), true), (0, Some(111)));
    }

    #[test]
    fn growth_reuses_free_slots_in_order_and_keeps_spares() {
        let mut p = Props::default();
        p.slots = vec![NOBODY, 7, NOBODY];
        p.by_class.insert(7, vec![1]);
        p.free = vec![0, 2];
        let mut moves = p.give_back();
        assert!(p.grow_counts(HashMap::from([(9, 1), (7, 4)]), &mut moves));
        assert_eq!(p.by_class[&7], [1, 2, 0, 3, 4, 5]);
        assert_eq!(p.by_class[&9], [6, 7]);
        assert_eq!(moves.into_iter().collect::<Vec<_>>(), [(0, 7), (2, 7)]);
        assert!(!p.grow_counts(HashMap::from([(7, 6)]), &mut Default::default()));
    }
}
