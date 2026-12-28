//! [PC] (speed, exact) The props batch without its dead slots, for the passes that draw it again (the water bed and the planar
//! mirrors, `mirror.rs`). The batch holds one slot per moby of the pool; `vs_props` (viewer.rs) poses a live slot and collapses
//! every other slot (hidden, past the draw distance, sun-shadow-only, deferred-list overflow, prompt) to the one point
//! `HIDDEN_POS`, so its triangles have no area and no pixel. They still cost an index fetch and a vertex shader run each, and
//! on Hoven that is 1.9 M of the 2.2 M triangles a bed or mirror pass draws. A slot is live when its record (`PropInst::k[0]`) is
//! a prop or an actor without the prompt flag, the exact test of `vs_props_pose`; `draws_of` rebuilds the draws from the live
//! slots' runs (`Scene::slot_runs`) in the batch's own order, so the surviving triangles draw in the order they did before.

use super::*;

mod depth;
pub(super) mod tint;

// Presentation fixes are optional. The effect clock has no frame stamp
// when they are off. Only optional CPU reports use this wall-clock value.
fn report_stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |v| v.as_nanos() as u64)
}
#[cfg(feature="scene-winner")]
pub(super) mod frustum;

pub(in crate::viewer) struct Ordered {
    pub lists:[Vec<Draw>;2],
    pub immediate:Vec<bool>,
    // Families are selected from the full regular list, even when only
    // a subset reaches either blend pass. None keeps the original scan.
    pub family_culls:Option<[bool;2]>,
}

/// Does `vs_props_pose` pose this record's slot (true) or collapse it to `HIDDEN_POS` (false)? `k0` = `PropInst::k[0]`.
pub(super) fn live_kind(k0: u32) -> bool {
	matches!(k0 & 0xff, gpuskin::KIND_PROP | gpuskin::KIND_ACTOR) && k0 & gpuskin::FLAG_PROMPT == 0
}

/// The draws of the slots `take` accepts: their runs `(draw, first index, count)` in index order, runs that touch merged, each
/// cut taking its draw's texture, cull and instance word.
pub(super) fn draws_of(draws: &[Draw], runs: &[Vec<(u32, u32, u32)>], take: impl Fn(usize) -> bool) -> Vec<Draw> {
	let mut cut: Vec<(u32, u32, u32)> = runs.iter().enumerate().filter(|(s, _)| take(*s)).flat_map(|(_, r)| r.iter().copied()).filter(|r| r.2 > 0).collect();
	cut.sort_unstable();
	let mut out: Vec<Draw> = Vec::with_capacity(cut.len().min(draws.len() * 4));
	let mut last: Option<u32> = None;
	for (di, start, count) in cut {
		let Some(d) = draws.get(di as usize) else { continue };
		match out.last_mut() {
			Some(p) if last == Some(di) && p.start + p.count == start => p.count += count,
			_ => out.push(Draw { start, count, ..*d }),
		}
		last = Some(di);
	}
	out
}

/// The draws of the live slots (`live`) `take` accepts, for the normal passes (`additive` false: the slots without the additive draw
/// flag, `add`) or for the additive pass (`additive` true: the slots with it). The two selections of one frame share `live` and `add`,
/// so they split the live slots: every face of a live slot is in exactly one of them (`moby_add.rs` tests).
pub(super) fn split_draws(draws: &[Draw], runs: &[Vec<(u32, u32, u32)>], live: impl Fn(usize) -> bool, add: impl Fn(usize) -> bool, additive: bool, take: impl Fn(usize) -> bool) -> Vec<Draw> {
	// Slot membership and auxiliary-view tests are read-only. Avoid
	// asking them about empty, dead or opposite-pass slots.
	if crate::devtune::f32("prop_lists", 0.) > 0.5 {
		draws_of(draws, runs, |s| !runs[s].is_empty() && live(s) && add(s) == additive && take(s))
	} else {
		draws_of(draws, runs, |s| take(s) && live(s) && add(s) == additive)
	}
}

/// [probe] RAC_PROPS_LIVE=0 draws every slot again (the dead ones too), for A/B runs of one exe.
pub(super) fn enabled() -> bool {
	static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*S.get_or_init(|| std::env::var("RAC_PROPS_LIVE").map_or(true, |v| v != "0"))
}

/// [probe] RAC_COPY_STATS=1: the level pass's props draws and triangles, live against the whole batch (stderr, `copystat`).
pub(in crate::viewer) fn level_stats(all: &[Draw], live: &[Draw]) {
	if stats_enabled() {
		let tris = |d: &[Draw]| d.iter().map(|d| d.count as u64 / 3).sum::<u64>();
		eprintln!("copystat level props draws {} of {} tris {} of {}", live.len(), all.len(), tris(live), tris(all));
	}
}

pub(super) fn stats_enabled() -> bool {
	static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*S.get_or_init(|| std::env::var("RAC_COPY_STATS").is_ok())
}

impl Scene {
    // With no volume split the regular list in props_level_draws is
    // precisely the live non-additive, non-late, non-transferred slots.
    // Sorting and merging runs of the same draw cannot change its cull.
    // Do not filter by visibility, solidity, tint or ABE thresholds here.
    #[cfg(feature="scene-winner")]
    pub(super) fn family_culls(&self, stage:&crate::viewer::studio::winner::Stage)->[bool;2] {
        let mut have = [false;2];
        for (s,runs) in self.slot_runs.iter().enumerate() {
            if runs.is_empty() || !self.prop_live(s) || self.tail.in_add(s) || self.tail.is_late(s)
                || stage.blended(s) || stage.faded(s) { continue; }
            for &(di,_,count) in runs {
                if count==0 { continue; }
                let Some(d) = self.props.draws.get(di as usize) else { continue };
                have[usize::from(d.cull!=0)] = true;
                if have == [true,true] { return have; }
            }
        }
        have
    }

    /// Only filter opaque submissions. The full regular lists are still
    /// required by the ordered blend and additive rounds.
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn winner_draws(&self,stage:&crate::viewer::studio::winner::Stage,volumes:bool,visible:&[bool])
        ->(Vec<Draw>,Vec<Draw>){
        let keep=|s|visible.get(s)!=Some(&false) && !self.tail.is_late(s) && !stage.covered(s) && !stage.blended(s) && !self.blend_only(s);
        let late=|s|self.props_late.contains(&s);
        let main=self.props_live_draws(|s|keep(s) && (!volumes || !late(s)));
        let after=if volumes {self.props_live_draws(|s|keep(s) && late(s))}else{Vec::new()};
        let (mut main,mut after)=(main,after);
        // fs discards even tinted tails below .25. Leave filtering headroom.
        for list in [&mut main,&mut after]{
            list.retain(|d|self.tie_alpha.bound(d.texture).1>60);
        }
        (main,after)
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn blend_only(&self,slot:usize)->bool{
        // For lit vertices fs accepts only an opaque texel. Require a
        // certified bound at every mip and no negative/tail encoding.
        let Some(i)=self.props_inst.get(slot) else{return false};
        if self.props_sj.is_none() || i.a[1]<0. || (i.k[1]!=u32::MAX && i.tint[3]<0.) {return false;}
        // Opaque fs rejects a fractional fade even with an opaque texel.
        // Leave interpolation headroom and never extrapolate across a tint boundary.
        let a=i.a[1];
        if (0.0..8.0).contains(&a) && (0.002..0.49).contains(&a.fract())
            && (i.k[1]==u32::MAX || i.tint[3]==a) {return true;}
        self.slot_runs.get(slot).is_some_and(|runs|runs.iter().all(|&(di,_,_)|
                self.props.draws.get(di as usize).is_some_and(|d|self.tie_alpha.bound(d.texture).1<=250)))
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn ordered_draws(&self,take:impl Fn(usize)->bool)->Ordered{
        self.ordered_display(take,None)
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn ordered_display(&self,take:impl Fn(usize)->bool,
        stage:Option<&crate::viewer::studio::winner::Stage>)->Ordered{
        let prune=stage.is_some() && crate::devtune::f32("ordered_tint",0.)>0.5;
        let extra=stage.is_some() && self.tie_alpha.has_ordered() && !crate::splitview::two_passes()
            && crate::devtune::f32("slot_alpha",0.)>0.5;
        let visor=(prune || extra).then(||crate::viewer::studio::visor::slot(self)).flatten();
        if self.props_sj.is_none() || !enabled(){return Ordered{lists:std::array::from_fn(|_|self.props_live_draws(&take)),immediate:Vec::new(),family_culls:None};}
        let mut ranges=Vec::new();
        for (s,runs) in self.slot_runs.iter().enumerate(){
            if runs.is_empty() || !self.prop_live(s) || self.tail.in_add(s) || !take(s){continue;}
            let i=&self.props_inst[s];
            let constant=i.k[1]==u32::MAX || i.tint[3]==i.a[1];
            let solid=constant && i.a[1].fract()==0.;
            // Alpha is 128 - round(abs(fract)*512). Stay inside the zero interval.
            let fade=(i.a[1]-i.a[1].round()).abs();
            if constant && i.a[1].is_finite() && i.a[1].abs()<8. && fade>=0.2499 {continue;}
            let subject=self.props_class.get(s).and_then(|id|self.class_faces.get(id));
            for (g,&(di,start,count)) in runs.iter().enumerate(){
                let Some(d)=self.props.draws.get(di as usize) else{continue};
                let (lo,hi)=self.tie_alpha.bound(d.texture);
                if count==0 || hi==0 || (solid && lo==255){continue;}
                // Additional proof only for ordinary, constant-alpha actors.
                // Full opacity discards both rounds only at unit vertex alpha.
                // Leave depth-writing shortcuts and tint classification alone.
                let mut low_only=false;
                if extra && constant && (0.0..8.0).contains(&i.a[1])
                    && let Some((min,max))=self.tie_alpha.ordered(d.texture,&self.bind_groups)
                    && visor!=Some(d.texture)
                    && !stage.and_then(|w|w.optics.as_ref()).is_some_and(|o|o.pane_slot(d.texture))
                {
                    if max==0 || (solid && min==255) {continue;}
                    low_only=max<=186;
                }
                let (start,count)=if prune && !constant && lo==255 && visor!=Some(d.texture)
                    && !stage.and_then(|w|w.optics.as_ref()).is_some_and(|o|o.pane_slot(d.texture)) {
                    tint::possible(self,s,g,d,start,count).unwrap_or((start,count))
                }else{(start,count)};
                if count==0 {continue;}
                // moby_a rounds the fractional vertex fade in 1/512 units.
                // Keep both passes near 96/128 or at a possible tint boundary.
                // Only a certified opaque texture at every mip permits B to go.
                let known=constant && i.a[1].is_finite() && i.a[1].abs()<8.;
                let draw_a=!low_only && hi>186 && !(known && fade>0.066);
                let draw_b=!(known && lo==255 && fade<0.060);
                // The only admitted pipeline writes depth on every fragment. A
                // constant lit alpha 97..127, no UV shift, and every mip opaque
                // rule out both alpha discards. Styles 1..30 never run any
                // of the attachment, link, fixture or chart-glass discard paths.
                let immediate=known && i.a[1]>=0. && (0.0015..0.0606).contains(&fade)
                    && i.a[3]==0. && lo==255 && d.cull==0 && count>=384
                    && subject.is_some_and(|f| f.subject.get(g)==Some(&true)
                        && f.groups.get(g).is_some_and(|(key,ids)| ids.len()==count as usize
                            && self.tex_slots.get(&(*key & crate::mobies::SLOT_MASK))==Some(&d.texture)));
                if draw_a || draw_b {ranges.push((di,start,count,[draw_a,draw_b],immediate));}
            }
        }
        ranges.sort_unstable();
        let mut rounds:[Vec<Draw>;2]=Default::default();
        let mut immediate=Vec::new();
        for (di,start,count,enabled,fast) in ranges {
            let d=&self.props.draws[di as usize];
            for (k,(list,draw)) in rounds.iter_mut().zip(enabled).enumerate() {
                if !draw {continue;}
                if let Some(last)=list.last_mut() && (k!=0 || immediate.last()==Some(&fast)) && last.start+last.count==start &&
                last.texture==d.texture && last.cull==d.cull && last.inst==d.inst {last.count+=count;}
                else{list.push(Draw{start,count,..*d});if k==0 {immediate.push(fast);}}
            }
        }
        if crate::devtune::f32("winner_report",0.)>0.5 && !rounds[0].is_empty() {
            let n:u32=rounds[0].iter().zip(&immediate).filter(|(_,ok)|**ok).map(|(d,_)|d.count/3).sum();
            eprintln!("subject Z: {} of {} high-alpha triangles",n,rounds[0].iter().map(|d|d.count/3).sum::<u32>());
        }
        Ordered{lists:rounds,immediate,family_culls:None}
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn fully_solid(&self,slot:usize)->bool{
        let Some(i)=self.props_inst.get(slot) else{return false};
        // vs_props_pose substitutes tint at the end of some meshes. Require a
        // constant alpha across that boundary too. Unknown mips always draw.
        i.a[1].fract()==0. && (i.k[1]==u32::MAX || i.tint[3]==i.a[1]) &&
        self.slot_runs.get(slot).is_some_and(|runs|runs.iter().all(|&(di,_,_)|
            self.props.draws.get(di as usize).is_some_and(|d|self.tie_alpha.bound(d.texture).0==255)))
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn last_fade(&self,slot:usize)->bool{
        if !self.winner_blend_slot(slot,false){return false;}
        let i=&self.props_inst[slot];
        let value=i.a[1];
        // The vertex code packs (128-alpha)/512 into the fractional part.
        // Equal tint fade, fully opaque texture chain and a complete slot only.
        if !(0.0..8.).contains(&value) || (value-value.round()).abs()!=1./512.
            || (i.k[1]!=u32::MAX && i.tint[3]!=value) || i.a[3]!=0. {return false;}
        self.slot_runs[slot].iter().all(|&(di,_,_)|
            self.props.draws.get(di as usize).is_some_and(|d|d.cull==0 && self.tie_alpha.bound(d.texture).0==255))
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn winner_blend_slot(&self,slot:usize,add:bool)->bool{
        self.props_shown && self.props_inst.len()==self.slot_runs.len() && slot<self.props_inst.len() &&
            !self.slot_runs[slot].is_empty() && self.prop_live(slot) && !self.tail.is_late(slot) &&
            self.tail.in_add(slot)==add && !self.tail.in_fire(slot)
    }
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn winner_slot(&self,slot:usize)->bool{
        self.props_shown && self.props_inst.len()==self.slot_runs.len() && slot<self.props_inst.len() &&
            !self.slot_runs[slot].is_empty() && self.prop_live(slot) && !self.tail.is_late(slot) && !self.tail.in_add(slot) &&
            (crate::devtune::f32("r10_alpha",0.)<=0.5 || self.fully_solid(slot))
    }
	/// The level pass's props draws: (all live, live without the late slots, the late slots' live draws); the last two only with
	/// shadow volumes this frame (the deferred-list slots leave the opaque draws for the redraw after the volumes).
	pub(in crate::viewer) fn props_level_draws(&self, shown: bool, volumes: bool, transferred:impl Fn(usize)->bool) -> (Vec<Draw>, Vec<Draw>, Vec<Draw>) {
		// [PC] #29 (tail_order.rs): the slots ranked after a blended no-Z tail leave these draws for the second round (`props_tail_draws`).
		let early = |s: usize| !self.tail.is_late(s) && !transferred(s);
		let live = if shown { self.props_live_draws(early) } else { Vec::new() };
		level_stats(&self.props.draws, &live);
		if !volumes {
			return (live, Vec::new(), Vec::new());
		}
		let late = |s: usize| self.props_late.contains(&s);
		let (main, tail) = (self.props_live_draws(|s| !late(s) && early(s)), self.props_live_draws(|s| late(s) && early(s)));
		(live, main, tail)
	}

	/// Is slot `s` posed by `vs_props` this frame? Slots the records do not cover (a pool growth not yet followed by `set_props`)
	/// count as live.
	pub(super) fn prop_live(&self, s: usize) -> bool {
		self.props_inst.get(s).is_none_or(|i| live_kind(i.k[0]))
	}

	/// The props batch's draws without its dead slots, with `take` further limiting the live slots (the bed's still / moving split).
	/// All of the batch's draws when the records and the runs disagree in length. [PC] #29 (moby_add.rs): the additive slots have their
	/// own pass (`props_add_draws`), they are not in these draws.
	pub(in crate::viewer) fn props_live_draws(&self, take: impl Fn(usize) -> bool) -> Vec<Draw> {
		let every = !enabled() || self.props_inst.len() != self.slot_runs.len();
		split_draws(&self.props.draws, &self.slot_runs, |s| every || self.prop_live(s), |s| self.tail.in_add(s), false, take)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn d(texture: usize, start: u32, count: u32) -> Draw {
		Draw { inst: 7, cull: 1, texture, start, count }
	}

	#[test]
	fn only_posed_kinds_are_live() {
		use gpuskin::{FLAG_PROMPT, KIND_ACTOR, KIND_CAST, KIND_DEFERRED, KIND_HIDDEN, KIND_PROP};
		assert!(live_kind(KIND_PROP) && live_kind(KIND_ACTOR));
		assert!(!live_kind(KIND_HIDDEN) && !live_kind(KIND_CAST) && !live_kind(KIND_DEFERRED));
		assert!(!live_kind(KIND_PROP | FLAG_PROMPT) && !live_kind(KIND_ACTOR | FLAG_PROMPT));
		assert!(live_kind(KIND_PROP | 0x200));
	}

	/// Two draws (texture 5: indices 0..9, texture 6: 9..15) over three slots; dropping the middle slot splits draw 0 in two and
	/// merges draw 1's two runs (slot 1 holds none of it), in the batch's order, with draw 0's fields.
	#[test]
	fn dead_slots_leave_gaps_and_neighbours_merge() {
		let draws = [d(5, 0, 9), d(6, 9, 6)];
		let runs = vec![vec![(0, 0, 3), (1, 9, 3)], vec![(0, 3, 3), (1, 12, 0)], vec![(0, 6, 3), (1, 12, 3)]];
		let all = draws_of(&draws, &runs, |_| true);
		assert_eq!(all.iter().map(|x| (x.texture, x.start, x.count)).collect::<Vec<_>>(), vec![(5, 0, 9), (6, 9, 6)]);
		let two = draws_of(&draws, &runs, |s| s != 1);
		assert_eq!(two.iter().map(|x| (x.texture, x.start, x.count)).collect::<Vec<_>>(), vec![(5, 0, 3), (5, 6, 3), (6, 9, 6)]);
		assert!(two.iter().all(|x| x.inst == 7 && x.cull == 1));
		assert!(draws_of(&draws, &runs, |_| false).is_empty());
	}

	/// The faces drawn are exactly the live slots' faces, whatever the merge did.
	#[test]
	fn the_union_of_the_runs_is_unchanged() {
		let draws = [d(1, 0, 12), d(2, 12, 6)];
		let runs = vec![vec![(0, 0, 4), (1, 12, 2)], vec![(0, 4, 4), (1, 14, 2)], vec![(0, 8, 4), (1, 16, 2)]];
		for mask in 0..8u32 {
			let live = |s: usize| mask >> s & 1 == 1;
			let got: std::collections::BTreeSet<u32> = draws_of(&draws, &runs, live).iter().flat_map(|x| x.start..x.start + x.count).collect();
			let want: std::collections::BTreeSet<u32> = runs.iter().enumerate().filter(|(s, _)| live(*s)).flat_map(|(_, r)| r.iter().flat_map(|&(_, a, n)| a..a + n)).collect();
			assert_eq!(got, want, "mask {mask}");
		}
	}
}
