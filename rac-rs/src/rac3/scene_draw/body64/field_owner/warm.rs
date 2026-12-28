//! Speculation never publishes a class or changes GS routing.
use super::super::Priority;
use super::inputs::{Producer, class_bytes, geometry, level_charge, send};
use super::{Charge, Epoch, HOST};
use crate::file_tex::LevelTex;
use crate::scene::{MobyRec, RamClass};
use crate::{addrs_moby as am, moby_parts};
use rac_formats::mobies::{MobyClass, ShadowPrim, Skin};
use rac_formats::rc2::mobies::{PartLods, PartTable};
use std::collections::HashSet;
use std::mem::{size_of, size_of_val};
use std::sync::{Arc, Weak};

const ENTRIES: usize = 128;
const CACHE: usize = 12 << 20;
const HEADROOM: usize = 80 << 20;

#[derive(Default)]
pub(super) struct Warm {
    entries: Vec<Entry>,
    storage: Option<Charge>,
    level: Option<(Weak<LevelTex>, Arc<Charge>)>,
    bytes: usize,
    cursor: usize,
    next_offer: usize,
    next_unit: usize,
}

struct Entry {
    unit: Arc<RamClass>,
    id: u16,
    part: Option<PartLods>,
    sent: bool,
    _memory: Charge,
}

fn part(ram: &[u8], unit: u32) -> Option<PartLods> {
    let (hdr, bit) = moby_parts::split(unit);
    let bit = bit?;
    PartTable::read(ram, hdr as usize)?.get(bit)
}

fn fixed(hdr: u32) -> bool {
    !am::BOOT_DATA.contains(&hdr) && hdr != crate::wx2_menu::MENU_CLASS
}

impl Warm {
    fn room(&self) -> bool {
        self.entries.len() < ENTRIES && self.bytes < CACHE && HOST.used() < HEADROOM
    }

    fn keep(&mut self, ram: &[u8], record: u32, c: RamClass) -> Option<()> {
        let (hdr, bit) = moby_parts::split(c.hdr);
        let id = am::class_id(ram, record)?;
        let part = part(ram, c.hdr);
        if self.entries.len() >= ENTRIES
            || !fixed(hdr)
            || c.class.mesh.faces.is_empty()
            || am::class_header(ram, record)? != hdr
            || bit.is_some() != part.is_some()
            || crate::scene::watched(ram, c.hdr)? != c.words
        {
            return None;
        }
        let bytes = class_bytes(&c);
        if bytes > CACHE - self.bytes || self.entries.iter().any(|e| e.unit.hdr == c.hdr) {
            return None;
        }
        if let Some(l) = &c.level_tex {
            match &self.level {
                Some((old, _)) if !old.ptr_eq(&Arc::downgrade(l)) => return None,
                Some(_) => {}
                None => self.level = Some((Arc::downgrade(l), level_charge(l)?)),
            }
        }
        if self.storage.is_none() {
            self.storage = Some(HOST.reserve(ENTRIES * size_of::<Entry>())?);
            self.entries = Vec::with_capacity(ENTRIES);
        }
        let memory = HOST.reserve(bytes)?;
        if rac_engine::devtune::f32("body_ahead", 1.) > 0.5 {
            rac_engine::texpack::body_mat::expect(rac_engine::viewer::studio::visual_identity(&c.class));
        }
        self.entries.push(Entry {
            unit: Arc::new(c),
            id,
            part,
            sent: false,
            _memory: memory,
        });
        self.bytes += bytes;
        Some(())
    }

    pub(super) fn shed(&mut self) {
        if HOST.used() >= 96 << 20 {
            *self = Self::default();
        }
    }

    pub(super) fn offer(&mut self, epoch: &Epoch, field: u64) {
        let n = self.entries.len();
        let mut left = 2;
        for _ in 0..n {
            if left == 0 || !epoch.live() || HOST.used() >= HEADROOM {
                break;
            }
            let i = self.next_offer % n;
            self.next_offer = i + 1;
            let entry = &mut self.entries[i];
            if !entry.sent {
                left -= 1;
                entry.sent = send(epoch, field, &entry.unit, &[], Priority::Ahead);
            }
        }
    }

    fn scan(
        &mut self,
        epoch: &Epoch,
        ram: &[u8],
        (level, core): (u32, u32),
        records: impl Iterator<Item = u32>,
        tried: &HashSet<u32>,
        lt: Option<&Arc<LevelTex>>,
    ) {
        if !self.room() {
            return;
        }
        let Some(_scan) = HOST.reserve(4096) else {
            return;
        };
        let mut left = 2;
        let mut rows = records.skip(self.cursor);
        // Keep the search and the decode bounded even for a sparse table.
        for _ in 0..64 {
            let Some(r) = rows.next() else {
                self.cursor = 0;
                return;
            };
            self.cursor += 1;
            let start = std::mem::take(&mut self.next_unit);
            let (Some(hdr), Some(raw)) = (am::class_header(ram, r), am::part_mask(ram, r)) else {
                continue;
            };
            if !fixed(hdr) || !am::live_record(ram, r, core) || !am::class_shape(ram, hdr) {
                continue;
            }
            for (index, unit) in moby_parts::units(ram, hdr, raw)
                .into_iter()
                .enumerate()
                .skip(start)
            {
                if tried.contains(&unit) || self.entries.iter().any(|e| e.unit.hdr == unit) {
                    continue;
                }
                // A new metal scan would change the order of the environment maps.
                if unit == hdr && ram.get(hdr as usize + 6) != Some(&0) {
                    continue;
                }
                if left == 0 || !self.room() || !epoch.live() {
                    self.cursor -= 1;
                    self.next_unit = index;
                    return;
                }
                left -= 1;
                let Some(_decode) = HOST.reserve(ram.len().saturating_sub(hdr as usize) + CACHE) else {
                    return;
                };
                let Ok((mut class, tex0, words, file)) =
                    crate::scene::read_textures(ram, unit, core, lt.map(Arc::as_ref), false)
                else {
                    continue;
                };
                crate::ice_floor::shell(level, am::class_id(ram, r), &mut class.mesh);
                crate::studio::mark(level, am::class_id(ram, r), &mut class);
                let level_tex = lt.filter(|_| file).cloned();
                let _ = self.keep(
                    ram,
                    r,
                    RamClass {
                        hdr: unit,
                        class: Arc::new(class),
                        tex0,
                        words,
                        file,
                        level_tex,
                        rev: 0,
                        model: 0,
                    },
                );
            }
        }
    }
}

impl Producer {
    pub(crate) fn scout(
        &mut self,
        ram: &[u8],
        key: (u32, u32),
        records: impl Iterator<Item = u32>,
        tried: &HashSet<u32>,
        lt: Option<&Arc<LevelTex>>,
    ) {
        if let Some(epoch) = &self.epoch {
            let _ = epoch.attempt(|| self.warm.scan(epoch, ram, key, records, tried, lt));
        }
    }

    pub(crate) fn load(&mut self, ram: &[u8], basis: u32, key: (u32, u32), field: u64) {
        let Some(epoch) = &self.epoch else { return };
        let _ = epoch.attempt(|| {
            let Some(table) = am::MobyAddrs::find(ram, basis, key.1).and_then(|a| a.read(ram, key.1)) else {
                return;
            };
            let level = crate::file_tex::level(u64::from(key.0));
            self.warm
                .scan(epoch, ram, key, table.records(), &HashSet::new(), level.as_ref());
            self.warm.offer(epoch, field);
        });
    }

    // The existing film reader consumes its class by value.
    pub(crate) fn remember(
        &mut self,
        ram: &[u8],
        record: u32,
        unit: u32,
        class: &MobyClass,
        tex0: &[u64],
        words: &[(u32, u64)],
        level: Option<&Arc<LevelTex>>,
    ) {
        let Some(epoch) = &self.epoch else { return };
        let _ = epoch.attempt(|| {
            if !self.warm.room() {
                return;
            }
            let bytes = geometry(class) + size_of::<RamClass>() + size_of_val(tex0) + size_of_val(words);
            let Some(_copy) = HOST.reserve(bytes) else {
                return;
            };
            let _ = self.warm.keep(
                ram,
                record,
                RamClass {
                    hdr: unit,
                    class: Arc::new(class.clone()),
                    tex0: tex0.to_vec(),
                    words: words.to_vec(),
                    level_tex: level.cloned(),
                    file: level.is_some(),
                    rev: 0,
                    model: 0,
                },
            );
        });
    }

    pub(crate) fn promote(&mut self, ram: &[u8], m: &MobyRec, live: RamClass) -> Arc<RamClass> {
        if !self.warm.entries.is_empty()
            && let Some(epoch) = &self.epoch
            && let Ok(Some(unit)) = epoch.attempt(|| {
                let i = self.warm.entries.iter().position(|e| e.unit.hdr == live.hdr)?;
                let e = self.warm.entries.swap_remove(i);
                self.warm.bytes -= class_bytes(&e.unit);
                e.matches(ram, m, &live).then_some(e.unit)
            })
        {
            return unit;
        }
        Arc::new(live)
    }
}

impl Entry {
    fn matches(&self, ram: &[u8], m: &MobyRec, live: &RamClass) -> bool {
        let c = &self.unit;
        c.hdr == m.class
            && m.class == live.hdr
            && moby_parts::split(c.hdr).0 == m.hdr
            && self.id == m.retail_id
            && am::class_header(ram, m.addr) == Some(m.hdr)
            && self.part == part(ram, c.hdr)
            && (c.model, c.rev) == (live.model, live.rev)
            && c.words == live.words
            && c.tex0 == live.tex0
            && c.file == live.file
            && match (&c.level_tex, &live.level_tex) {
                (Some(a), Some(b)) => c.file && Arc::ptr_eq(a, b),
                (None, None) => !c.file,
                _ => false,
            }
            && same_model(&c.class, &live.class)
    }
}

fn exact<const N: usize>(a: &[[f32; N]], b: &[[f32; N]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.map(f32::to_bits) == y.map(f32::to_bits))
}

fn skin(a: &[Skin], b: &[Skin]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(l, r)| l.joints == r.joints && l.weights.map(f32::to_bits) == r.weights.map(f32::to_bits))
}

fn matching_parts(a: &MobyClass, b: &MobyClass) -> bool {
    let collision = match (&a.collision, &b.collision) {
        (None, None) => true,
        (Some(l), Some(r)) => {
            l.unit.to_bits() == r.unit.to_bits()
                && l.raw == r.raw
                && l.prims == r.prims
                && l.faces == r.faces
                && exact(&l.verts, &r.verts)
        }
        _ => false,
    };
    let lit = match (&a.mesh.lit, &b.mesh.lit) {
        (None, None) => true,
        (Some(l), Some(r)) => {
            l.kind == r.kind
                && l.sphere.map(f32::to_bits) == r.sphere.map(f32::to_bits)
                && l.origin.map(f32::to_bits) == r.origin.map(f32::to_bits)
                && l.cap.to_bits() == r.cap.to_bits()
                && exact(&l.normals, &r.normals)
                && exact(&l.raw, &r.raw)
        }
        _ => false,
    };
    collision
        && lit
        && a.metal.len() == b.metal.len()
        && a.metal.iter().zip(&b.metal).all(|(l, r)| {
            l.cull == r.cull
                && l.faces == r.faces
                && exact(&l.positions, &r.positions)
                && exact(&l.normals, &r.normals)
                && skin(&l.skin, &r.skin)
        })
        && a.shadow_prims.len() == b.shadow_prims.len()
        && a.shadow_prims
            .iter()
            .zip(&b.shadow_prims)
            .all(|(l, r)| match (*l, *r) {
                (ShadowPrim::Capsule, ShadowPrim::Capsule) => true,
                (
                    ShadowPrim::Sphere { joint, n, at, r },
                    ShadowPrim::Sphere {
                        joint: j,
                        n: m,
                        at: p,
                        r: s,
                    },
                ) => {
                    joint == j
                        && n == m
                        && at.map(f32::to_bits) == p.map(f32::to_bits)
                        && r.to_bits() == s.to_bits()
                }
                _ => false,
            })
}

// Compare the promoted decode including all auxiliary geometry.
fn same_model(a: &MobyClass, b: &MobyClass) -> bool {
    let (x, y) = (&a.mesh, &b.mesh);
    matching_parts(a, b)
        && a.scale.to_bits() == b.scale.to_bits()
        && skin(&a.skin, &b.skin)
        && exact(&a.normals, &b.normals)
        && a.flat == b.flat
        && a.bsphere.map(f32::to_bits) == b.bsphere.map(f32::to_bits)
        && a.colour_start == b.colour_start
        && a.joints == b.joints
        && a.second_last_start == b.second_last_start
        && a.last_start == b.last_start
        && a.glow == b.glow
        && a.kind == b.kind
        && x.name == y.name
        && exact(&x.positions, &y.positions)
        && exact(&x.uvs, &y.uvs)
        && x.faces == y.faces
        && exact(&x.colours, &y.colours)
        && x.strip_phase == y.strip_phase
        && exact(&x.normals, &y.normals)
}

#[cfg(test)]
mod tests {
    use super::super::cases::{class, record};
    use super::*;

    #[test]
    fn collision_and_shadow_data_must_match_at_promotion() {
        let mut a = (*class(9, 0).class).clone();
        a.collision = Some(Default::default());
        a.shadow_prims.push(ShadowPrim::Sphere {
            joint: 0,
            n: 6,
            at: [0.; 3],
            r: 3.,
        });
        let mut b = a.clone();
        assert!(same_model(&a, &b));
        b.collision.as_mut().unwrap().raw.push([0; 32]);
        assert!(!same_model(&a, &b));
        b.collision.clone_from(&a.collision);
        b.shadow_prims.clear();
        assert!(!same_model(&a, &b));
    }

    #[test]
    fn promotion_requires_the_same_part_words_remap_and_decoded_mesh() {
        let mut ram = vec![0u8; 0x3000];
        let hdr = 0x1000u32;
        let addr = 0x200u32;
        let at = (addr + am::CLASS) as usize;
        ram[at..at + 4].copy_from_slice(&hdr.to_le_bytes());
        ram[0x102c] = 4;
        ram[0x1044..0x1048].copy_from_slice(&[1, 2, 8, 3]);
        let key = moby_parts::key(hdr, 0);
        let rec = record(addr, key);
        let level = Arc::new(LevelTex::default());
        let make = || {
            let mut c = class(key, 0);
            c.file = true;
            c.level_tex = Some(level.clone());
            c.words.push((7, 9));
            c
        };
        let entry = Entry {
            unit: Arc::new(make()),
            id: rec.retail_id,
            part: part(&ram, key),
            sent: false,
            _memory: HOST.reserve(4096).unwrap(),
        };
        assert!(entry.matches(&ram, &rec, &make()));
        let mut changed = make();
        changed.words[0].1 += 1;
        assert!(!entry.matches(&ram, &rec, &changed));
        let mut changed = make();
        changed.level_tex = Some(Arc::new(LevelTex::default()));
        assert!(!entry.matches(&ram, &rec, &changed));
        let mut changed = make();
        Arc::make_mut(&mut changed.class).mesh.positions[0][1] = 1.;
        assert!(!entry.matches(&ram, &rec, &changed));
        Arc::make_mut(&mut changed.class).mesh.positions[0][1] = -0.0;
        assert!(!entry.matches(&ram, &rec, &changed));
        ram[0x1046] += 1;
        assert!(!entry.matches(&ram, &rec, &make()));
        assert!(!fixed(0x191ed0));
    }
}
