//! Promote existing material jobs, keeping the shipped startup list first.
//! No new pipelines, worker pools, cache keys or draw-time choices.
use crate::viewer::{flitquad, metalfx, metalpipe::{Fls, set_of}, pipe_guard, sunshadow};
use std::collections::HashSet;
use super::Job;

// The current pass's global Metal flag is not established yet. Use the same
// settings as Gpu::prewarm_level_pipelines and the fire-map eligibility gate.
fn metal() -> Option<bool> {
    if crate::devtune::f32("fire_ready", 0.) <= 0.5 { return None; }
    let gfx = crate::gfx::graphics();
    if !gfx.enhanced() || !gfx.shadows || sunshadow::omni::lights(gfx.gi_q) == 0
        || pipe_guard::off(pipe_guard::Effect::Post)
    {
        return None;
    }
    Some(metalfx::active())
}

// Base owners include unselected world twins because fls_ready checks those
// sets too, even on a device with bindless draws. Only ordinary family tags
// already used with this Metal setting acquire their own fire lookups.
// Room, VRS glass, mirror and matte specializations retain their old rank.
fn priority(key: &str, list: &HashSet<String>, metal: bool, fire: bool) -> Option<usize> {
    let (prefix, index) = key.rsplit_once('/')?;
    let index = index.parse::<usize>().ok()?;
    let phase = if index == set_of(metal, Fls::Plain) {
        0
    } else if fire && index == set_of(metal, Fls::Fire) {
        1
    } else {
        return None;
    };
    match prefix.rsplit_once('/')?.1 {
        "0" => Some(phase),
        "20" | "40" | "60" if list.contains(&format!("{prefix}/{}", set_of(metal, Fls::Off))) => Some(2+phase),
        _ => None,
    }
}

/// Both speculative and joined boot use this same partition. The original
/// list has priority, then base Plain, base Fire, family Plain and family
/// Fire. All remaining jobs keep their place in the deferred pool.
pub(super) fn split(jobs: Vec<Job>, list: &HashSet<String>) -> (Vec<Job>, Vec<Job>) {
    let (mut now, rest): (Vec<_>, Vec<_>) = jobs.into_iter().partition(|job| list.contains(&job.key));
    let Some(metal) = metal() else { return (now, rest) };
    let fire = !flitquad::fire_bad();
    let mut groups: [Vec<Job>; 4] = Default::default();
    let mut later = Vec::new();
    for job in rest {
        match priority(&job.key, list, metal, fire) {
            Some(i) => groups[i].push(job),
            None => later.push(job),
        }
    }
    now.extend(groups.into_iter().flatten());
    (now, later)
}
