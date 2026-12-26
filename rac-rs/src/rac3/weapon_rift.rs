//! PAL 186b only. Ownership, continuity and live/retired identity are decided
//! by Tracks. Keep the dye and maximum observed opening with that exact ID.
use super::{ALL, Frame, Look, Stream, WfxPoint, hits, point, tint, u32_at};
use rac_engine::viewer::wfx::{look_power::tune, look_rift};

const BASE: u8 = 0x5f;
const ACTOR: u16 = 0x186b;
const PROBE: f32 = 1.; // 37a72c/750. The +4.5/+9 searches are not aperture sizes.
const OUTER_QUERY: f32 = 9.;
const LAMP: f32 = 5.; // retail Rift charge light, capped again by WFX exposure

pub(super) fn enabled() -> bool {
    static ON: rac_engine::serve::PerOrder<bool> = rac_engine::serve::PerOrder::new();
    *ON.get_or_init(|| tune("wfx_rift_g37", 1.) >= 0.5)
}

pub(super) fn look(name: &'static str) -> &'static Look {
    let tag = ALL.iter().position(|f| f.base == BASE).expect("Rift family") as u8;
    look_rift::look(name, [tag, 32 + tag, hits::TAG + tag], PROBE + OUTER_QUERY, LAMP, tint(BASE).glow)
}

// Unlike the legacy aperture, a missing or zero scale never implies full size.
pub(super) fn publish(ram: &[u8], vars: u32, mut p: WfxPoint, out: &mut Vec<WfxPoint>) {
    let Some(s) = u32_at(ram, vars + 0x68).map(f32::from_bits).filter(|s| s.is_finite() && *s >= 0.) else { return };
    p.normal = Some([s.min(PROBE), 0., 0.]);
    out.push(p);
}

// Called only for a confirmed free/reuse, never for a missing hand or track limit.
// Carry the original shot ID instead of starting the generic three-field hit.
pub(super) fn retire(class: u16, index: u8, id: u32, pos: [f32; 3], out: &mut Vec<WfxPoint>) -> bool {
    if class != ACTOR || !enabled() { return false; }
    if crate::weapon_options::enabled(index as usize) {
        out.push(point(hits::TAG + index, id, pos));
    }
    true
}

#[derive(Default)]
pub(super) struct State(Vec<Opening>);

struct Opening {
    id: u32,
    version: u8,
    rec: u32,
    vars: u32,
    dye: [f32; 3],
    peak: f32,
    field: u64,
}

impl State {
    // At most the current shot list. No image history, expiry clock or guessed
    // motion. A switch of hand cannot donate a different upgrade's colour.
    pub(super) fn finish(&mut self, field: u64, hand: Option<Frame>, tracks: &super::tracks::Tracks, stream: Option<&Stream>, points: &mut [WfxPoint]) {
        if !enabled() { return; }
        let Some(tag) = super::index(BASE) else { self.0.clear(); return };
        for p in points.iter_mut().filter(|p| p.tag == 32 + tag || p.tag == hits::TAG + tag) {
            let end = p.tag == hits::TAG + tag;
            let index = self.0.iter().position(|o| o.id == p.id);
            let o = match index {
                Some(i) => &mut self.0[i],
                None => {
                    let Some((version, rec, vars)) = tracks.rift_record(p.id).filter(|_| !end) else { continue };
                    self.0.push(Opening { id: p.id, version, rec, vars, dye: tint(BASE).glow, peak: 0., field });
                    self.0.last_mut().unwrap()
                }
            };
            let mut sampled = false;
            let radius = if end { o.peak } else {
                if let Some(s) = stream.filter(|_| hand.is_some_and(|f| f.base == BASE && f.version == o.version)) {
                    // weapon_stream already filters to type 61 hex, texture 45 decimal.
                    let dye = s.hue_or(p.pos, [-1.; 3]);
                    if dye[0] >= 0. { o.dye = dye; sampled = true; }
                }
                o.field = field;
                let Some([r, ..]) = p.normal else { continue };
                o.peak = r.max(o.peak);
                r
            };
            p.rgb = Some(o.dye);
            p.normal = Some([radius, o.peak, if end { 1. } else { 0. }]);
            if hits::log() {
                eprintln!("[wfx rift] field {field} rec {:08x} vars {:08x} id {} V{} sampled {sampled} tag {} at {:?} from {:?} radius/peak/end {:?} rgb {:?}",
                    o.rec, o.vars, p.id, o.version, p.tag, p.pos, p.to, p.normal, p.rgb);
            }
        }
        self.0.retain(|o| o.field == field);
    }
}
