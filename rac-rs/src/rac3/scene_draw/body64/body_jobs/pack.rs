//! The builder copies indices and immutable handles. Live pose caches stay in Props.
use super::super::super::{MISSING, Props, WHITE_KEY};
use super::super::Offer;
use super::materials::{self, Materials};
use crate::studio::alias;
use rac_engine::viewer::gpu::plan64::{Charge, HOST, Images, why as stats};
use rac_engine::viewer::studio::{Casting, Wardrobe};
use rac_formats::{level::Texture, mesh::Mesh, mobies::MobyClass};
use std::collections::{HashMap, HashSet};
use std::mem::swap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) type Binding = Option<(u32, u32, u32, usize, usize)>;

fn geometry(c: &MobyClass) -> usize {
    let m = &c.mesh;
    let mut n = 2048
        + m.name.len()
        + m.positions.len() * 12
        + m.faces.len() * 16
        + m.uvs.len() * 8
        + m.colours.len() * 16
        + m.strip_phase.len()
        + m.normals.len() * 12
        + c.skin.len() * 16
        + c.normals.len() * 12
        + c.flat.len() * 12
        + c.shadow_prims.len() * 48;
    if let Some(l) = &m.lit {
        n += l.raw.len() * 16 + l.normals.len() * 12;
    }
    for t in &c.metal {
        n += 128 + (t.positions.len() + t.normals.len()) * 12 + (t.skin.len() + t.faces.len()) * 16;
    }
    if let Some(t) = &c.collision {
        n += t.prims.len() * 64 + t.verts.len() * 12 + t.faces.len() * 8 + t.raw.len() * 32;
    }
    n
}

pub(super) fn variants(unit: u32) -> impl Iterator<Item = u32> {
    [Some(unit), Some(alias(unit)), crate::visor::key(alias(unit))]
        .into_iter()
        .flatten()
}

#[derive(Default)]
struct Maps {
    cast: Casting,
    plain: crate::plain_page::Plain,
    parents: HashMap<u32, u64>,
    ids: HashMap<u32, u64>,
    taken: HashMap<u32, u32>,
    models: HashMap<u32, u32>,
    keys: HashMap<u32, Vec<u32>>,
    ram: HashMap<u64, (u32, u32)>,
    replaced: HashSet<u64>,
    slots: Vec<u32>,
    by_class: HashMap<u32, Vec<usize>>,
    free: Vec<usize>,
    lt: Option<Arc<crate::file_tex::LevelTex>>,
}

impl Maps {
    fn snapshot(p: &Props) -> Option<Self> {
        Some(Self {
            cast: p.cast.templates(),
            plain: p.plain.snapshot()?,
            parents: p.p5_parents.clone(),
            ids: p.p9_identity.clone(),
            taken: p.taken.clone(),
            models: p.models.clone(),
            keys: p.last_keys.clone(),
            ram: p.ram_tex.clone(),
            replaced: p.repl_done.clone(),
            slots: p.slots.clone(),
            by_class: p.by_class.clone(),
            free: p.free.clone(),
            lt: p.lt.clone(),
        })
    }

    fn exchange(&mut self, p: &mut Props) {
        self.cast.swap_templates(&mut p.cast);
        self.plain.swap_pages(&mut p.plain);
        swap(&mut self.parents, &mut p.p5_parents);
        swap(&mut self.ids, &mut p.p9_identity);
        swap(&mut self.taken, &mut p.taken);
        swap(&mut self.models, &mut p.models);
        swap(&mut self.keys, &mut p.last_keys);
        swap(&mut self.ram, &mut p.ram_tex);
        swap(&mut self.replaced, &mut p.repl_done);
        swap(&mut self.slots, &mut p.slots);
        swap(&mut self.by_class, &mut p.by_class);
        swap(&mut self.free, &mut p.free);
        swap(&mut self.lt, &mut p.lt);
    }
}

pub(super) struct Seed {
    maps: Maps,
    binding: Binding,
    images: Images,
    resident: HashMap<u32, Arc<MobyClass>>,
    low: HashSet<(u32, u32)>,
    settling: HashSet<u32>,
    charges: Vec<Charge>,
}

fn index_bytes(p: &Props) -> usize {
    let entries = p.taken.capacity()
        + p.models.capacity()
        + p.p5_parents.capacity()
        + p.p9_identity.capacity()
        + p.last_keys.capacity()
        + p.ram_tex.capacity()
        + p.repl_done.capacity()
        + p.by_class.capacity()
        + p.decoded.capacity()
        + p.meshes.capacity()
        + p.tex.capacity();
    (256 << 10)
        + entries * 112
        + p.slots.len() * 128
        + p.last_keys.values().map(|k| k.len() * 8).sum::<usize>()
        + p.cast.template_bytes()
        + p.plain.snapshot_bytes()
}

pub(super) fn stable(p: &Props) -> bool {
    !p.stale && p.replace.is_empty() && p.file_push.is_empty() && p.plain.stable() && !p.slots.is_empty()
}

impl Seed {
    pub fn accepts(&self, o: &Offer) -> bool {
        let unit = o.class.hdr;
        if unit == crate::wx2_menu::MENU_CLASS || self.settling.contains(&unit) {
            return false;
        }
        if o.images.iter().any(|i| {
            self.maps
                .ram
                .get(&i.word)
                .is_some_and(|&(_, v)| i.base.as_ref().map(|b| b.1) != Some(v))
        }) {
            return false;
        }
        if self.maps.taken.get(&unit) != Some(&o.class.rev)
            || self.maps.models.get(&unit) != Some(&o.class.model)
        {
            return true;
        }
        super::queue::needs_slots(
            o,
            &self.maps.cast,
            &self.low,
            &self.maps.by_class,
            self.binding.map(|b| b.1),
            &self.resident,
        )
    }

    pub fn capture(p: &Props) -> Option<Self> {
        if !stable(p) {
            return super::why("capture", line!());
        }
        let memory = HOST
            .reserve(index_bytes(p))
            .or_else(|| super::why("capture", line!()))?;
        let mut settling: HashSet<_> = p
            .waiting
            .iter()
            .map(|(c, _)| c.hdr)
            .chain(p.late.iter().map(|c| c.hdr))
            .collect();
        settling.extend(p.page_wait.iter().map(|w| w.0 & !0x0200_0000));
        settling.extend(
            p.gear_wait
                .iter()
                .filter(|w| {
                    w.1.iter()
                        .any(|(k, _)| p.plain.open(*k) || p.file_wait.contains(k))
                })
                .map(|w| w.0),
        );
        Some(Self {
            maps: Maps::snapshot(p).or_else(|| super::why("capture_maps", line!()))?,
            binding: p.wardrobe.binding(),
            images: p.tex.snapshot(),
            resident: p.decoded.clone(),
            low: p.jobs.low.clone(),
            settling,
            charges: vec![memory],
        })
    }

    pub fn prepare(mut self, offers: &[Arc<Offer>]) -> Option<Draft> {
        let mut p = Props::default();
        self.maps.exchange(&mut p);
        p.plain.private_body(Some(materials::body_page));
        for o in offers {
            if p.taken.get(&o.class.hdr) == Some(&o.class.rev)
                && p.models.get(&o.class.hdr) == Some(&o.class.model)
            {
                for k in variants(o.class.hdr) {
                    if let Some(c) = self.resident.remove(&k) {
                        p.decoded.insert(k, c);
                    }
                }
            }
        }
        p.jobs.low = self.low;
        p.tex = self.images;
        p.tex.ensure_with(WHITE_KEY, || Texture {
            w: 1,
            h: 1,
            rgba: vec![MISSING],
        });
        let mut materials = Materials::new();
        let mut binding = self.binding;
        let mut rebuilt = HashSet::new();
        for o in offers {
            if !o.epoch.live() {
                return super::why("prepare", line!());
            }
            let c = &o.class;
            let unit = c.hdr;
            stats::unit(unit);
            if unit == crate::wx2_menu::MENU_CLASS
                || alias(unit) == unit
                || unit == 0
                || c.class.mesh.faces.is_empty()
            {
                return super::why("prepare", line!());
            }
            let same = resident(&p, o);
            if same {
                if !binding.is_some_and(|b| b.0 == unit) {
                    materials.check_resident(&p, o)?;
                }
                continue;
            }
            p.cast.forget_template(alias(unit));
            let held = geometry(&c.class)
                .checked_mul(2)
                .or_else(|| super::why("prepare", line!()))?;
            let remap = HOST.reserve(held).or_else(|| super::why("remap_host", line!()))?;
            let local = o.images.is_empty() && !c.tex0.is_empty() && c.class.mesh.name.starts_with("costume/");
            let identity = if local {
                rac_engine::viewer::studio::visual_identity(&c.class)
            } else {
                materials.inspect(&p, o)?
            };
            if !o.epoch.live() {
                return super::why("prepare", line!());
            }
            let cl = if local {
                if p.models.get(&unit) != Some(&c.model) {
                    p.last_keys.remove(&unit);
                }
                (*c.class).clone()
            } else {
                materials.remap(&mut p, o)?
            };
            let (scratch, size) = detail_memory(&cl, identity, &mut self.charges)?;
            if !o.epoch.live() {
                return super::why("prepare_cancelled", line!());
            }
            if !p.finish_class(c, cl, &[], local, true) {
                return super::why("finish_class", line!());
            }
            if !p.plain.stable() {
                return super::why("plain_full", line!());
            }
            if !p.gear_wait.is_empty() {
                return super::why("gear_wait", line!());
            }
            if !p.page_wait.is_empty() {
                return super::why("page_wait", line!());
            }
            if p.cast.has(alias(unit)) && !p.decoded.contains_key(&alias(unit)) {
                return super::why("prepare", line!());
            }
            if let Some(active) = p.wardrobe.binding() {
                binding = Some(active);
            } else if binding.is_some_and(|b| b.0 == unit) && rac_engine::devtune::f32("skin_off", 1.) > 0.5 {
                binding = None;
            }
            drop(scratch);
            drop(remap);
            if size > 0 && binding.is_some_and(|b| b.0 == unit) {
                let model = p
                    .decoded
                    .get(&unit)
                    .or_else(|| super::why("wardrobe_mesh", line!()))?;
                let mut seen = HashSet::new();
                let mut bytes = 4096;
                for &(word, _) in &model.mesh.faces {
                    let k = word & rac_formats::mobies::KEY_MASK;
                    if seen.insert(k) && !p.tex.resident(&k) {
                        bytes +=
                            materials::bytes(p.tex.get(&k).or_else(|| super::why("wardrobe_map", line!()))?);
                    }
                }
                self.charges.push(
                    HOST.reserve(bytes)
                        .or_else(|| super::why("wardrobe_maps", line!()))?,
                );
            }
            for k in variants(unit) {
                if let Some(model) = p.decoded.get(&k) {
                    self.charges.push(
                        HOST.reserve(
                            geometry(model)
                                .checked_mul(2)
                                .or_else(|| super::why("prepare", line!()))?,
                        )
                        .or_else(|| super::why("prepare", line!()))?,
                    );
                }
            }
            p.taken.insert(unit, c.rev);
            rebuilt.insert(unit);
        }
        if !materials.current() || !offers.iter().all(|o| o.images.iter().all(|i| i.current())) {
            return super::why("prepare", line!());
        }
        p.plain.private_body(None);
        Some(Draft {
            p,
            before: self.binding,
            binding,
            materials,
            rebuilt,
            charges: self.charges,
        })
    }
}

fn detail_memory(cl: &MobyClass, identity: u64, charges: &mut Vec<Charge>) -> Option<(Charge, usize)> {
    let costume = cl
        .mesh
        .name
        .strip_prefix("costume/")
        .and_then(|v| v.parse::<u32>().ok());
    let size = match costume {
        Some(look @ 0..=4) => {
            Wardrobe::asset_bytes(&format!("{look}.rskin")).or_else(|| super::why("wardrobe_size", line!()))?
        }
        _ => 0,
    };
    let scratch = HOST
        .reserve(super::SCRATCH.max(size.saturating_mul(2)))
        .or_else(|| super::why("detail_scratch", line!()))?;
    if rac_engine::viewer::studio::visor::on() && identity == crate::studio::HELMET {
        let n = Wardrobe::asset_bytes("visor/7f5747e8bea34c02.pane")
            .or_else(|| super::why("visor_size", line!()))?;
        if n > 0 {
            charges.push(
                HOST.reserve(n.saturating_mul(8))
                    .or_else(|| super::why("visor_host", line!()))?,
            );
        }
    }
    Some((scratch, size))
}

pub(super) fn resident(p: &Props, o: &Offer) -> bool {
    let c = &o.class;
    p.models.get(&c.hdr) == Some(&c.model)
        && p.taken.get(&c.hdr) == Some(&c.rev)
        && p.decoded.contains_key(&c.hdr)
}

pub(super) struct Draft {
    pub p: Props,
    pub before: Binding,
    pub binding: Binding,
    pub materials: Materials,
    pub rebuilt: HashSet<u32>,
    pub charges: Vec<Charge>,
}

struct Edits<T>(Vec<(u32, Option<T>)>);

impl<T> Edits<T> {
    fn take(map: HashMap<u32, T>) -> Self {
        Self(map.into_iter().map(|(k, v)| (k, Some(v))).collect())
    }

    fn reserve(&self, map: &mut HashMap<u32, T>) -> bool {
        map.try_reserve(self.0.len()).is_ok()
    }

    fn exchange(&mut self, map: &mut HashMap<u32, T>) {
        for (k, v) in &mut self.0 {
            *v = match v.take() {
                Some(new) => map.insert(*k, new),
                None => map.remove(k),
            };
        }
    }
}

pub(super) struct Patch {
    maps: Maps,
    wardrobe: Option<Wardrobe>,
    pub before: Binding,
    pub binding: Binding,
    pub materials: Materials,
    pub rebuilt: HashSet<u32>,
    meshes: Edits<Mesh>,
    decoded: Edits<Arc<MobyClass>>,
    textures: Images,
    built: Option<HashMap<u32, u32>>,
    _charges: Vec<Charge>,
    pub cost: Duration,
}

impl Patch {
    pub fn finish(mut draft: Draft) -> Option<Self> {
        let p = &mut draft.p;
        let mut patch = Self {
            maps: Maps::default(),
            wardrobe: (draft.before != draft.binding).then(|| std::mem::take(&mut p.wardrobe)),
            before: draft.before,
            binding: draft.binding,
            materials: draft.materials,
            rebuilt: draft.rebuilt,
            meshes: Edits::take(std::mem::take(&mut p.meshes)),
            decoded: Edits::take(std::mem::take(&mut p.decoded)),
            textures: std::mem::take(&mut p.tex),
            built: Some(p.models.clone()),
            _charges: draft.charges,
            cost: Duration::ZERO,
        };
        for &unit in &patch.rebuilt {
            for k in variants(unit) {
                if !patch.decoded.0.iter().any(|e| e.0 == k) {
                    patch.decoded.0.push((k, None));
                    patch.meshes.0.push((k, None));
                }
            }
        }
        patch.maps.exchange(p);
        // Time a reversible publication before the first live one.
        if !patch.materials.current() {
            return super::why("finish_material", line!());
        }
        if !patch.reserve(p) {
            return super::why("finish", line!());
        }
        let mut built = None;
        for _ in 0..4 {
            let start = Instant::now();
            patch.exchange(p, &mut built);
            patch.cost = patch.cost.max(start.elapsed());
        }
        Some(patch)
    }

    pub fn reserve(&self, p: &mut Props) -> bool {
        if !self.meshes.reserve(&mut p.meshes) {
            stats::note("reserve_mesh", line!());
            return false;
        }
        if !self.decoded.reserve(&mut p.decoded) {
            stats::note("reserve_class", line!());
            return false;
        }
        true
    }

    pub fn agrees(&mut self, p: &Props, used: &Images) -> bool {
        if self.before != p.wardrobe.binding() || !self.textures.rebase(&p.tex, used) {
            return false;
        }
        self.maps.plain.carry(&p.plain);
        if self.maps.replaced.try_reserve(p.repl_done.len()).is_err() {
            stats::note("reserve_replaced", line!());
            return false;
        }
        for (&word, &version) in &p.ram_tex {
            let Some(v) = self.maps.ram.get_mut(&word) else {
                return false;
            };
            if v.0 != version.0 {
                return false;
            }
            *v = version;
            if p.repl_done.contains(&word) {
                self.maps.replaced.insert(word);
            } else {
                self.maps.replaced.remove(&word);
            }
        }
        true
    }

    pub fn cast(&mut self) -> &mut Casting {
        &mut self.maps.cast
    }

    pub fn model(&self, k: u32) -> Option<(&MobyClass, u64)> {
        let c = self.decoded.0.iter().find(|e| e.0 == k)?.1.as_deref()?;
        let id = if crate::visor::is(k) {
            crate::studio::HELMET
        } else {
            *self.maps.ids.get(&k)?
        };
        Some((c, id))
    }

    pub fn slot(&self, k: u32, n: usize) -> Option<usize> {
        self.maps.by_class.get(&k)?.get(n).copied()
    }

    pub fn exchange(&mut self, p: &mut Props, built: &mut Option<HashMap<u32, u32>>) {
        self.maps.exchange(p);
        if let Some(wardrobe) = &mut self.wardrobe {
            swap(wardrobe, &mut p.wardrobe);
        }
        self.meshes.exchange(&mut p.meshes);
        self.decoded.exchange(&mut p.decoded);
        swap(&mut self.textures, &mut p.tex);
        swap(built, &mut self.built);
    }
}
