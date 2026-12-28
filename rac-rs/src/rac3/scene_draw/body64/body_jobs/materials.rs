//! Capture only complete, owned material sets.
use super::super::super::{FLAT_SLOT, GADGET_TEXTURE_BASE, Props, RAM_GROUP, WHITE_KEY};
use super::super::{Image, Offer};
use super::why;
use crate::p6b_moby::{self, Swap};
use rac_engine::gsfull::layer_repl::{self, Repl};
use rac_engine::gsfull::{texreq_mips, texreq_name};
use rac_engine::texpack::{self, body_mat, dds, hudrepl, name::TexName, veil};
use rac_engine::viewer::gpu::plan64::{Charge, HOST};
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::mobies::{K_CODE_SHIFT, KEY_MASK, MobyClass};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

pub(in crate::scene_draw) fn page_fits(id: u64, mesh: &Mesh) -> bool {
    !body_mat::has(id) || rac_engine::viewer::studio::body_page::place(&mut mesh.clone())
}

// body_mat::page removes the live read when it succeeds.
pub(super) fn body_page(id: u64, name: &TexName) -> Option<Repl> {
    let slot = hudrepl::lookup_body(id, name)?;
    let Some(image) = slot.image() else {
        if slot.state() == hudrepl::State::Pending {
            PENDING.set(Some(slot));
            super::stats::note("body_pending", line!());
        }
        return Some(Repl::Pending);
    };
    let colour = layer_repl::texture_of(&image);
    if !body_mat::has(id) {
        return Some(Repl::Done(colour));
    }
    Some(companion(id, name, colour).map_or(Repl::Pending, Repl::Done))
}

fn companion(id: u64, name: &TexName, colour: Texture) -> Option<Texture> {
    let mut colour = match body_mat::cached_page(id, name, colour) {
        Ok(t) => return Some(t),
        Err(t) => t,
    };
    let packs = texpack::packs().or_else(|| why("companion_pack", line!()))?;
    let path = &packs
        .bodies
        .get(&(id, *name))
        .or_else(|| why("companion_name", line!()))?
        .path;
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .or_else(|| why("companion_path", line!()))?;
    let path = path.with_file_name(format!("mat-{file}"));
    let Some(size) = rac_engine::slim::size(&path)
        .ok()
        .and_then(|n| usize::try_from(n).ok())
    else {
        return Some(body_mat::plain(colour));
    };
    let _memory = HOST
        .reserve(size.saturating_add(128 << 10))
        .or_else(|| why("companion_host", line!()))?;
    if colour.w != colour.h
        || !rac_engine::slim::read(path)
            .is_ok_and(|b| b.len() == size && dds::append_companion(&b, colour.w, &mut colour.rgba).is_some())
    {
        return Some(body_mat::plain(colour));
    }
    colour.h *= 2;
    Some(colour)
}

pub(super) fn complete(image: &Image) -> bool {
    let Some((base, _)) = &image.base else {
        return false;
    };
    let Some(regs) = image.regs else {
        return image.lower.is_none();
    };
    if texreq_mips::k_l(regs[0]).1 != 0 {
        return true;
    }
    let count = texreq_mips::mxl(regs[0]).min(3) as usize;
    let Some(lower) = &image.lower else {
        return false;
    };
    count > 0
        && lower.len() >= count
        && lower
            .iter()
            .take(count)
            .enumerate()
            .all(|(i, t)| (t.w, t.h) == ((base.w >> (i + 1)).max(1), (base.h >> (i + 1)).max(1)))
}

pub(super) fn ready(image: &Image) -> bool {
    complete(image)
        || (image.base.is_some()
            && p6b_moby::on()
            && texreq_name::named(image.word)
                .is_some_and(|n| hudrepl::lookup(&n).state() == hudrepl::State::Ready))
}

fn k_code(image: &Image, visible: bool) -> Option<u32> {
    let Some(regs) = image.regs else { return Some(0) };
    let (k, l) = texreq_mips::k_l(regs[0]);
    if l != 0 {
        return Some(0);
    }
    if visible {
        return Some(rac_formats::mobies::intern_k(k));
    }
    rac_formats::mobies::with_ks(|table| {
        table
            .iter()
            .position(|&old| old == k)
            .map(|i| i as u32 + 1)
            .or_else(|| (table.len() >= 15).then_some(0))
    })
}

pub(super) fn copy(t: &Texture) -> Texture {
    Texture {
        w: t.w,
        h: t.h,
        rgba: t.rgba.clone(),
    }
}

pub(super) fn bytes(t: &Texture) -> usize {
    t.rgba.len().saturating_mul(4).saturating_add(128)
}

thread_local! {
    static PENDING:std::cell::RefCell<Option<Arc<hudrepl::Slot>>>=const{std::cell::RefCell::new(None)};
}
pub(super) fn pending() -> Option<Arc<hudrepl::Slot>> {
    PENDING.take()
}

struct Page {
    slot: Arc<hudrepl::Slot>,
    state: hudrepl::State,
    image: Option<Weak<hudrepl::HudImg>>,
}

impl Page {
    fn current(&self) -> bool {
        self.state == self.slot.state()
            && self.image.as_ref().is_none_or(|old| {
                self.slot
                    .image()
                    .is_some_and(|now| std::ptr::eq(old.as_ptr(), Arc::as_ptr(&now)))
            })
    }
}

#[derive(Default)]
pub(super) struct Materials {
    pub serial: u64,
    enabled: bool,
    packs: Option<Weak<texpack::Packs>>,
    names: Vec<(u64, Option<TexName>)>,
    files: Vec<(u64, u32, Option<TexName>, Option<TexName>)>,
    companions: Vec<(u64, bool)>,
    pages: Vec<Page>,
    charges: Vec<Charge>,
    pub chains: HashMap<u32, Vec<Texture>>,
    pub register: Vec<(u32, Option<Vec<Texture>>)>,
}

impl Materials {
    pub fn new() -> Self {
        Self {
            enabled: p6b_moby::on(),
            packs: texpack::packs().as_ref().map(Arc::downgrade),
            ..Self::default()
        }
    }

    pub fn current(&self) -> bool {
        let same = match (&self.packs, texpack::packs()) {
            (None, None) => true,
            (Some(old), Some(now)) => std::ptr::eq(old.as_ptr(), Arc::as_ptr(&now)),
            _ => false,
        };
        same && self.enabled == p6b_moby::on()
            && self.names.iter().all(|&(word, n)| texreq_name::named(word) == n)
            && self
                .files
                .iter()
                .all(|&(id, k, n, b)| texpack::prepared::moby_name(k) == n && body_mat::level_page(id, k) == b)
            && self.companions.iter().all(|&(id, had)| body_mat::has(id) == had)
            && self.pages.iter().all(Page::current)
    }

    fn reserve(&mut self, n: usize) -> Option<()> {
        self.charges
            .push(HOST.reserve(n).or_else(|| why("material_host", line!()))?);
        Some(())
    }

    fn slot(&mut self, slot: Arc<hudrepl::Slot>, pair: bool) -> Option<()> {
        if self.pages.iter().any(|p| Arc::ptr_eq(&p.slot, &slot)) {
            return Some(());
        }
        let state = slot.state();
        let image = match state {
            hudrepl::State::Ready => {
                let t = slot.image().or_else(|| why("page_race", line!()))?;
                self.reserve(
                    t.rgba
                        .len()
                        .saturating_mul(if pair { 2 } else { 1 })
                        .saturating_add(512),
                )?;
                Some(Arc::downgrade(&t))
            }
            hudrepl::State::Missing | hudrepl::State::Broken | hudrepl::State::TooBig => None,
            _ => {
                slot.rearm();
                if slot.state() == hudrepl::State::Pending {
                    PENDING.set(Some(slot));
                    return why("page_pending", line!());
                }
                return why("page_unavailable", line!());
            }
        };
        self.pages.push(Page { slot, state, image });
        Some(())
    }

    fn watch(&mut self, id: u64, name: Option<TexName>, body: Option<TexName>, pair: bool) -> Option<()> {
        if let Some(n) = name {
            self.slot(hudrepl::lookup(&n), false)?;
            if hudrepl::is_top(&n) {
                self.slot(hudrepl::lookup_under(&n), false)?;
            }
        }
        if let Some(n) = body.or(name)
            && let Some(s) = hudrepl::lookup_body(id, &n)
        {
            self.slot(s, pair)?;
        }
        Some(())
    }

    pub fn check_resident(&mut self, p: &Props, o: &Offer) -> Option<()> {
        for image in &o.images {
            let word = image.word;
            let (key, version) = *p.ram_tex.get(&word).or_else(|| why("resident_word", line!()))?;
            if !image.current()
                || Some(version) != image.base.as_ref().map(|b| b.1)
                || !p.tex.contains_key(&key)
            {
                return why("resident_version", line!());
            }
            self.names.push((word, texreq_name::named(word)));
        }
        Some(())
    }

    pub fn inspect(&mut self, p: &Props, o: &Offer) -> Option<u64> {
        let c = &o.class;
        if c.tex0.len() != o.images.len() {
            return why("image_count", line!());
        }
        let id = rac_engine::viewer::studio::visual_identity(&c.class);
        let pair = body_mat::has(id);
        self.companions.push((id, pair));
        for (&word, image) in c.tex0.iter().zip(&o.images) {
            if image.word != word || !image.current() {
                return why("image_mips", line!());
            }
            let name = texreq_name::named(word);
            self.names.push((word, name));
            self.watch(id, name, None, pair)?;
            let base = &image.base.as_ref().or_else(|| why("image_base", line!()))?.0;
            if !p.ram_tex.contains_key(&word) && image.lower.is_some() && complete(image) {
                self.reserve(bytes(base) * 2)?;
            }
            if let Some(lower) = &image.lower {
                for t in lower.iter().take(3) {
                    self.reserve(bytes(t).checked_mul(2).or_else(|| why("mip_bytes", line!()))?)?;
                }
            }
        }
        if c.file {
            let level = c.level_tex.as_ref().or_else(|| why("level_missing", line!()))?;
            let mut seen = HashSet::new();
            for &(f, _) in &c.class.mesh.faces {
                let k = f & KEY_MASK;
                if f & 0xffff == FLAT_SLOT || !seen.insert(k) {
                    continue;
                }

                let t = level.tex.get(&k).or_else(|| why("level_key", line!()))?;
                if !p.tex.contains_key(&k) {
                    self.reserve(bytes(t))?;
                }
                let name = texpack::prepared::moby_name(k);
                let body = body_mat::level_page(id, k);
                self.files.push((id, k, name, body));
                self.watch(id, name, body, pair)?;
            }
        }
        self.current()
            .then_some(id)
            .or_else(|| why("material_changed", line!()))
    }

    /// The public runtime registry is only changed by the window after admission.
    fn word(&mut self, p: &mut Props, image: &Image, visible: bool) -> Option<u32> {
        let (base, version) = image.base.as_ref().or_else(|| why("image_base", line!()))?;
        let word = image.word;
        let new = !p.ram_tex.contains_key(&word);
        let n = u32::try_from(p.ram_tex.len())
            .ok()
            .and_then(|n| n.checked_add(1))
            .or_else(|| why("ram_count", line!()))?;
        if new && n > 0xffff {
            return why("ram_keys", line!());
        }
        let (key, old) = *p.ram_tex.entry(word).or_insert((RAM_GROUP << 16 | n, *version));
        if old != *version {
            return why("ram_version", line!());
        }
        if !p.tex.contains_key(&key) {
            let texture = match p6b_moby::swap(word) {
                Swap::Done(mut t) => {
                    veil::keep(key, base, &mut t);
                    if !new && !p.repl_done.contains(&word) {
                        return why("ram_replacement", line!());
                    }
                    p.repl_done.insert(word);
                    Arc::new(t)
                }
                Swap::None if !p.repl_done.contains(&word) => base.clone(),
                _ => return why("ram_pending", line!()),
            };
            p.tex.share(key, texture);
        }
        let code = if p.repl_done.contains(&word) {
            0
        } else {
            k_code(image, visible).or_else(|| why("mip_code", line!()))?
        };
        if code != 0 && !complete(image) {
            return why("mip_incomplete", line!());
        }
        if code != 0 && !self.chains.contains_key(&key) {
            let lower = image.lower.as_ref().or_else(|| why("mip_missing", line!()))?;
            if !new && !rac_engine::viewer::gpu::runtime_matches(key, base, lower) {
                return why("mip_changed", line!());
            }
            let chain: Vec<_> = std::iter::once(copy(base))
                .chain(lower.iter().take(3).map(copy))
                .collect();
            if new {
                self.register.push((key, Some(chain.iter().map(copy).collect())));
            }
            self.chains.insert(key, chain);
        } else if new {
            self.register.push((key, None));
        }
        Some(key | code << K_CODE_SHIFT)
    }

    pub fn remap(&mut self, p: &mut Props, o: &Offer) -> Option<MobyClass> {
        let c = &o.class;
        let keys = o
            .images
            .iter()
            .map(|i| self.word(p, i, o.priority != super::Priority::Ahead))
            .collect::<Option<Vec<_>>>()?;
        let mut cl = (*c.class).clone();
        for f in &mut cl.mesh.faces {
            let s = f.0 & 0xffff;
            let key = if s == FLAT_SLOT {
                WHITE_KEY
            } else if c.file {
                let k = f.0 & KEY_MASK;
                if !p.tex.contains_key(&k) {
                    let t = c
                        .level_tex
                        .as_ref()
                        .and_then(|lt| lt.tex.get(&k))
                        .or_else(|| why("remap_key", line!()))?;
                    let image = match p6b_moby::swap_key(k) {
                        Swap::Done(mut image) => {
                            veil::keep(k, t, &mut image);
                            image
                        }
                        Swap::None => copy(t),
                        Swap::Pending => return why("level_pending", line!()),
                    };
                    p.tex.insert(k, image);
                }
                k
            } else {
                *keys
                    .get(
                        s.checked_sub(GADGET_TEXTURE_BASE)
                            .or_else(|| why("slot_base", line!()))? as usize,
                    )
                    .or_else(|| why("slot_index", line!()))?
            };
            f.0 = f.0 & (0xf << 24) | key;
        }
        p.last_keys.insert(c.hdr, keys);
        if c.level_tex.is_some() {
            p.lt.clone_from(&c.level_tex);
        }
        Some(cl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_late_authored_levels() {
        let pixel = |n| Texture {
            w: n,
            h: n,
            rgba: vec![[1; 4]; n * n],
        };
        let mut image = Image {
            word: 7,
            base: Some((Arc::new(pixel(4)), 1)),
            regs: Some([8, 1, 0]),
            lower: None,
        };
        assert!(!complete(&image));
        image.lower = Some(Arc::new(vec![pixel(2)]));
        assert!(!complete(&image));
        image.lower = Some(Arc::new(vec![pixel(2), pixel(1)]));
        assert!(complete(&image));
        image.regs = None;
        assert!(!complete(&image));
        image.lower = None;
        assert!(complete(&image));
        image.base = None;
        assert!(!complete(&image));
    }
}
