//! Capture after publication. No worker sees the reader or its RAM.
use super::super::{Image, Instance, Offer, Priority, body_jobs, cancel};
use super::warm::Warm;
use super::{Charge, Epoch, HOST, NativeState, Picture};
use crate::file_tex::LevelTex;
use crate::scene::{MobyRec, RamClass};
use rac_engine::viewer::gpu::plan64::why;
use rac_formats::mobies::MobyClass;
use std::mem::size_of;
use std::sync::{Arc, Mutex, Weak};

#[derive(Default)]
pub(crate) struct Producer {
    pub(super) epoch: Option<Epoch>,
    pub(super) warm: Warm,
    uncertain: bool,
    primed: bool,
}

impl Producer {
    pub(crate) fn begin(&mut self, epoch: Option<Epoch>) {
        if self
            .epoch
            .as_ref()
            .zip(epoch.as_ref())
            .is_some_and(|(a, b)| a.same(b))
        {
            return;
        }
        *self = Self {
            epoch,
            ..Self::default()
        };
    }

    pub(crate) fn started(&self) -> bool {
        self.epoch.is_some()
    }

    pub(crate) fn uncertain(&self) -> bool {
        self.uncertain
    }

    // A picture already in the window can still hold the previous class.
    pub(crate) fn invalidate(&mut self) {
        if let Some(epoch) = self.epoch.as_ref() {
            self.uncertain = true;
            if epoch.live() {
                cancel(epoch);
            }
        }
    }

    pub(crate) fn publish(&mut self, field: u64, classes: &[Arc<RamClass>], list: &[MobyRec]) {
        let Some(epoch) = self.epoch.as_ref() else {
            return;
        };
        if self.uncertain {
            return;
        }
        let result = epoch.attempt(|| {
            self.warm.shed();
            // The builder coalesces exact duplicates. Repeat all live demand, including
            // late mips and image changes under a stationary TEX0.
            for (unit, wanted) in demand(list) {
                if !epoch.live() {
                    return;
                }
                if let Some(c) = classes.iter().find(|c| c.hdr == unit) {
                    send(epoch, field, c, list, wanted);
                }
            }
            if !self.primed {
                self.primed = classes
                    .iter()
                    .filter(|c| {
                        c.class.mesh.name.starts_with("costume/") && !list.iter().any(|m| m.class == c.hdr)
                    })
                    .all(|c| send(epoch, field, c, &[], Priority::Ahead));
            }
            self.warm.offer(epoch, field);
        });
        if result.is_err() {
            cancel(epoch);
        }
    }
}

// Send one complete ordered slice per unit. Capture keeps every occurrence.
fn demand(list: &[MobyRec]) -> impl Iterator<Item = (u32, Priority)> + '_ {
    [Priority::PlayerOrWeapon, Priority::Visible]
        .into_iter()
        .flat_map(move |p| {
            list.iter().enumerate().filter_map(move |(i, m)| {
                (priority(m) == Some(p) && !list[..i].iter().any(|r| r.class == m.class))
                    .then_some((m.class, p))
            })
        })
}

fn priority(m: &MobyRec) -> Option<Priority> {
    if crate::wx2_menu::is_menu(m) {
        None
    } else if m.retail_id == 0 || crate::addrs_moby::BOOT_DATA.contains(&m.hdr) {
        Some(Priority::PlayerOrWeapon)
    } else {
        Some(Priority::Visible)
    }
}

pub(super) fn buffer<T>(v: &Vec<T>) -> usize {
    v.capacity().saturating_mul(size_of::<T>())
}

pub(super) fn geometry(c: &MobyClass) -> usize {
    let m = &c.mesh;
    let mut bytes = size_of::<MobyClass>()
        + 32
        + m.name.capacity()
        + buffer(&m.positions)
        + buffer(&m.uvs)
        + buffer(&m.faces)
        + buffer(&m.colours)
        + buffer(&m.strip_phase)
        + buffer(&m.normals)
        + buffer(&c.skin)
        + buffer(&c.normals)
        + buffer(&c.flat)
        + buffer(&c.shadow_prims)
        + buffer(&c.metal);
    for p in &c.metal {
        bytes += buffer(&p.positions) + buffer(&p.normals) + buffer(&p.skin) + buffer(&p.faces);
    }
    if let Some(l) = &m.lit {
        bytes += buffer(&l.normals) + buffer(&l.raw);
    }
    if let Some(h) = &c.collision {
        bytes += buffer(&h.prims) + buffer(&h.verts) + buffer(&h.faces) + buffer(&h.raw);
    }
    bytes
}

pub(super) fn class_bytes(c: &RamClass) -> usize {
    size_of::<RamClass>() + 32 + geometry(&c.class) + buffer(&c.tex0) + buffer(&c.words)
}

pub(super) fn level_bytes(l: &LevelTex) -> usize {
    // Include empty buckets, control bytes and the glow planes.
    let mut bytes = size_of::<LevelTex>()
        + 256
        + 2 * (l.slots.capacity() * 16
            + l.remap.capacity() * 32
            + l.tex.capacity() * 64
            + l.glow.capacity() * 32);
    for t in l.tex.values() {
        bytes += buffer(&t.rgba);
    }
    for (_, _, plane) in l.glow.values() {
        bytes += 64 + buffer(plane);
    }
    bytes
}

// Pins, speculative entries and offers share one level allocation.
pub(super) fn level_charge(l: &Arc<LevelTex>) -> Option<Arc<Charge>> {
    static LEVEL: Mutex<Option<(Weak<LevelTex>, Weak<Charge>)>> = Mutex::new(None);
    {
        let slot = LEVEL.try_lock().ok()?;
        if let Some((old, charge)) = &*slot
            && old.as_ptr() == Arc::as_ptr(l)
            && let Some(c) = charge.upgrade()
        {
            return Some(c);
        }
    }
    let bytes = level_bytes(l);
    let mut slot = LEVEL.try_lock().ok()?;
    if let Some((old, charge)) = &*slot
        && old.as_ptr() == Arc::as_ptr(l)
        && let Some(c) = charge.upgrade()
    {
        return Some(c);
    }
    let charge = Arc::new(HOST.reserve(bytes)?);
    *slot = Some((Arc::downgrade(l), Arc::downgrade(&charge)));
    Some(charge)
}

fn pixels(image: &Image) -> usize {
    let mut bytes = image.base.as_ref().map_or(0, |(t, _)| 64 + buffer(&t.rgba));
    if let Some(levels) = &image.lower {
        bytes += 64 + buffer(levels);
        for t in levels.iter() {
            bytes += buffer(&t.rgba);
        }
    }
    bytes
}

pub(super) fn send(epoch: &Epoch, field: u64, c: &Arc<RamClass>, list: &[MobyRec], priority: Priority) -> bool {
    if !epoch.live() || c.class.mesh.faces.is_empty() {
        return false;
    }
    if body_jobs::refused(epoch, c) {
        return true;
    }
    why::unit(c.hdr);
    let shared = match &c.level_tex {
        Some(l) => {
            let Some(pin) = level_charge(l) else {
                why::note("offer_level", line!());
                return false;
            };
            Some(pin)
        }
        None => None,
    };
    let count = list.iter().filter(|m| m.class == c.hdr).count();
    let fixed = size_of::<Offer>() + 128 + class_bytes(c);
    let mut bytes = fixed + count.max(4) * 2 * size_of::<Instance>() + c.tex0.len().max(4) * size_of::<Image>();
    for &word in &c.tex0 {
        bytes = bytes.saturating_add(pixels(&Image::read(word)));
    }
    let Some(memory) = HOST.reserve(bytes).map(|m| m.retain(shared)) else {
        why::note("offer_host", line!());
        return false;
    };
    let Some(offer) = Offer::capture(epoch, field, c.clone(), list, priority, memory) else {
        return false;
    };
    // GS can replace an image between measurement and capture.
    let actual = fixed
        + buffer(&offer.instances)
        + buffer(&offer.images)
        + offer.images.iter().map(pixels).sum::<usize>();
    actual <= bytes && epoch.live() && body_jobs::offer(offer)
}

pub(super) fn pin_memory(s: &NativeState, packet: u64) -> Option<Charge> {
    let wanted = packet.saturating_sub(crate::field_lag::mobies());
    let (sample, list) = s
        .mobies
        .iter()
        .rev()
        .find(|m| m.0 <= wanted)
        .or(s.mobies.front())?;
    let mut bytes = size_of::<Picture>() + 128 + buffer(list);
    for m in list.iter() {
        if let Some(p) = &m.pose {
            bytes += 64 + buffer(p);
        }
    }
    let mut level = None;
    for c in s.classes_at(*sample) {
        bytes += size_of::<Arc<RamClass>>() + class_bytes(c);
        if let Some(l) = c.level_tex.as_ref() {
            if let Some(old) = level {
                if !Arc::ptr_eq(old, l) {
                    return None;
                }
            } else {
                level = Some(l);
            }
        }
    }
    if let Some((_, candidates)) = s.residual.iter().rev().find(|r| r.0 == packet) {
        bytes += candidates.len().max(4) * 2 * size_of::<u32>();
    }
    let shared = match level {
        Some(l) => Some(level_charge(l)?),
        None => None,
    };
    HOST.reserve(bytes).map(|m| m.retain(shared)).or_else(|| {
        why::note("pin_host", line!());
        None
    })
}

#[cfg(test)]
mod tests {
    use super::super::cases::{class, record};
    use super::*;

    #[test]
    fn player_weapon_parts_and_menu_have_distinct_routes() {
        let mut player = record(1, 0x401000);
        player.retail_id = 0;
        assert_eq!(priority(&player), Some(Priority::PlayerOrWeapon));
        let gun = record(2, crate::moby_parts::key(0x191ed0, 3));
        assert_eq!(priority(&gun), Some(Priority::PlayerOrWeapon));
        assert_eq!(priority(&record(3, 0x401000)), Some(Priority::Visible));
        assert_eq!(priority(&record(0, crate::wx2_menu::MENU_CLASS)), None);
    }

    #[test]
    fn repeat_demand_keeps_field_order_and_retries_with_the_new_count() {
        let part = crate::moby_parts::key(0x401000, 3);
        let mut list = vec![
            record(31, part),
            record(10, 0x191ed0),
            record(13, part),
            record(20, 0x401000),
        ];
        let order = [
            (0x191ed0, Priority::PlayerOrWeapon),
            (part, Priority::Visible),
            (0x401000, Priority::Visible),
        ];
        assert!(demand(&list).eq(order));
        list.push(record(9, part));
        assert!(demand(&list).eq(order));
        let matching: Vec<_> = list.iter().filter(|r| r.class == part).map(|r| r.addr).collect();
        assert_eq!(matching, [31, 13, 9]);
    }

    #[test]
    fn charge_counts_spare_capacity_and_every_mip() {
        let mut c = class(0x401000, 0);
        let before = class_bytes(&c);
        c.words.reserve_exact(22);
        assert!(class_bytes(&c) >= before + 22 * size_of::<(u32, u64)>());
        let level = |w| rac_formats::level::Texture {
            w,
            h: 1,
            rgba: vec![[0; 4]; w],
        };
        let mut image = Image {
            word: 1,
            regs: None,
            base: Some((Arc::new(level(8)), 1)),
            lower: None,
        };
        let bytes = pixels(&image);
        image.lower = Some(Arc::new(vec![level(4), level(2)]));
        assert!(pixels(&image) >= bytes + 24 + 2 * size_of::<rac_formats::level::Texture>());
    }
}
