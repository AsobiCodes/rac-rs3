//! Native material slots and authored levels belong to the same install as the mesh.
use super::{Source, Stale, record::Recorder};
use crate::viewer::gpu::plan64::why as trace;
use crate::viewer::{
    Gpu, Scene,
    gpu::{draw::clear_slots, pixels, plan64::HOST, scene_ctx::GS_LEVELS},
    metalfx, studio, targets, tie_alpha,
};
use rac_formats::{
    level::Texture,
    mobies::{K_CODE_SHIFT, KEY_MASK, SLOT_MASK},
};
use std::collections::{HashMap, HashSet};
use std::mem::swap;
use std::time::{Duration, Instant};

type LiveKey = (u32, (u32, bool));
type Binding = (wgpu::BindGroup, wgpu::TextureView);

pub(super) struct Materials {
    level: Option<usize>,
    stamp: pixels::Epoch,
    layout: wgpu::BindGroupLayout,
    plain: wgpu::Sampler,
    wrap: [wgpu::Sampler; 3],
    pub slots: HashMap<u32, usize>,
    old: HashSet<u32>,
    groups: Vec<wgpu::BindGroup>,
    words: Vec<u32>,
    clear: Vec<bool>,
    alpha: tie_alpha::Slots,
    original: usize,
    before: HashMap<u32, usize>,
    forgotten: HashSet<u32>,
    touched: Vec<(usize, wgpu::BindGroup)>,
    keys: Vec<u32>,
    live: HashMap<LiveKey, Binding>,
    retired: Vec<(LiveKey, Binding)>,
    codes: [Option<u32>; 16],
}

fn shape(t: &Texture, chain: &[Texture]) -> bool {
    chain.len() <= 4
        && chain.iter().enumerate().all(|(m, l)| {
            (m == 0 || (t.w.max(t.h) >> m) != 0) && (l.w, l.h) == ((t.w >> m).max(1), (t.h >> m).max(1))
        })
}

fn word(k: Option<u32>, count: usize, runtime: bool) -> u32 {
    match (k, count) {
        (Some(k), 1..=4) => (k & 0xfff) << 2 | ((count - 1) as u32) << 14 | if runtime { GS_LEVELS } else { 0 },
        _ => 0,
    }
}

fn codes() -> [Option<u32>; 16] {
    rac_formats::mobies::with_ks(|values| {
        std::array::from_fn(|i| i.checked_sub(1).and_then(|j| values.get(j).copied()))
    })
}

impl Materials {
    pub(super) fn capture(g: &Gpu, scene: &Scene) -> Option<Self> {
        let n = scene.bind_groups.len();
        if scene.slot_words.len() != n
            || scene.clear_tex.len() != n
            || scene.tex_slots.values().any(|&i| i >= n)
        {
            return trace::none("materials_capture");
        }
        Some(Self {
            level: g.metalenv.studio.level,
            stamp: pixels::epoch(),
            layout: g.tex_layout.clone(),
            plain: g.sampler.clone(),
            wrap: g.wrap_samplers.clone(),
            slots: scene.tex_slots.clone(),
            old: scene.old_slots.clone(),
            groups: scene.bind_groups.clone(),
            words: scene.slot_words.clone(),
            clear: scene.clear_tex.clone(),
            original: n,
            before: HashMap::new(),
            forgotten: HashSet::new(),
            touched: Vec::new(),
            alpha: Default::default(),
            keys: Vec::new(),
            retired: Vec::new(),
            live: HashMap::with_capacity(scene.live_tex.len()),
            codes: Default::default(),
        })
    }

    pub(super) fn plan(&mut self, src: &Source, rec: &mut Recorder<'_>) -> Result<(), Stale> {
        let mut wanted = std::collections::BTreeSet::new();
        for change in &src.changes {
            if let Some((key, class)) = &change.body {
                trace::unit(key.unit);
                for &(m, _) in &class.mesh.faces {
                    if !wanted.contains(&(m & SLOT_MASK)) {
                        rec.memory.host(2048)?;
                        wanted.insert(m & SLOT_MASK);
                    }
                }
            }
        }
        wanted.retain(|slot| {
            !self.slots.contains_key(slot)
                || self.old.contains(slot)
                || !src.textures.resident(&(slot & KEY_MASK))
        });
        if wanted.is_empty() {
            return Ok(());
        }
        self.codes = codes();
        self.before = self.slots.clone();
        self.forgotten = self.old.clone();
        self.keys = wanted.iter().map(|k| k & KEY_MASK).collect();
        self.keys.sort_unstable();
        self.keys.dedup();
        for slot in wanted {
            let key = slot & KEY_MASK;
            if !src.textures.contains_key(&key) {
                return Err(trace::stale("materials_plan"));
            }
            let next = self.original + (self.slots.len() - self.before.len());
            self.slots.entry(slot).or_insert(next);
        }
        Ok(())
    }

    pub(super) fn prepare(&mut self, src: &Source, rec: &mut Recorder<'_>) -> Result<(), Stale> {
        if self.keys.is_empty() {
            return Ok(());
        }
        let prior = self.live.capacity();
        self.retired = Vec::with_capacity(self.keys.len() * 8);
        let wanted: std::collections::BTreeSet<_> = self
            .slots
            .keys()
            .copied()
            .filter(|k| self.keys.binary_search(&(k & KEY_MASK)).is_ok())
            .collect();
        // The private table has space for every prop bound before the swap.
        self.alpha.prop_bounds(4095, Some((0, 255)));
        let mut built = HashMap::new();
        for slot in wanted {
            rec.check()?;
            let key = slot & KEY_MASK;
            let wrap = (slot >> crate::shrubs::WRAP_SHIFT) & 3;
            let t = src
                .textures
                .get(&key)
                .ok_or_else(|| trace::stale("materials_prepare"))?;
            let code = (slot >> K_CODE_SHIFT) as usize;
            let k = self.codes[code];
            if code != 0 && k.is_none() {
                return Err(trace::stale("materials_prepare"));
            }
            let registered = (k.is_some() && !src.chains.contains_key(&key))
                .then(|| crate::viewer::gpu::scene_ctx::moby_chain(slot, Some(t)))
                .flatten();
            let levels = src
                .chains
                .get(&key)
                .or(registered.as_deref())
                .filter(|c| k.is_some() && (key >> 16 == 1 || c.len() > 1));
            if !shape(t, levels.map(Vec::as_slice).unwrap_or_default()) {
                return Err(trace::stale("materials_prepare"));
            }
            let id = (key, wrap, levels.is_some());
            let (bind, flag, alpha, clear) = match built.get(&id) {
                Some(v) => Clone::clone(v),
                None => {
                    let (bind, view) = self.bind(
                        rec,
                        src.textures
                            .handle(&key)
                            .ok_or_else(|| trace::stale("materials_prepare"))?,
                        levels.map(Vec::as_slice),
                        wrap,
                    )?;
                    self.live
                        .insert((key, (wrap, levels.is_some())), (bind.clone(), view));
                    let flag = studio::actor_surface_rgb(self.level, t, metalfx::slot_hash(t));
                    let alpha = tie_alpha::bounds(Some(t), levels.map(Vec::as_slice));
                    let clear = clear_slots(&[(slot, 0)].into_iter().collect(), 1, &src.textures)[0];
                    let v = (bind, flag, alpha, clear);
                    built.insert(id, v.clone());
                    v
                }
            };
            let word = word(k, levels.map_or(0, Vec::len), key >> 16 != 1) | flag;
            let index = match self.before.get(&slot).copied() {
                Some(i) => {
                    self.touched
                        .push((i, std::mem::replace(&mut self.groups[i], bind)));
                    self.words[i] = word;
                    self.clear[i] = clear;
                    self.old.remove(&slot);
                    i
                }
                None => {
                    let i = self.groups.len();
                    self.groups.push(bind);
                    if self.slots[&slot] != i {
                        return Err(trace::stale("materials_prepare"));
                    }
                    self.words.push(word);
                    self.clear.push(clear);
                    i
                }
            };
            self.alpha.prop_bounds(index, alpha);
        }
        self.touched.sort_unstable_by_key(|t| t.0);
        if self.touched.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err(trace::stale("materials_prepare"));
        }
        self.live.reserve(prior);
        Ok(())
    }

    fn bind(
        &self,
        rec: &mut Recorder<'_>,
        pixels: std::sync::Arc<Texture>,
        chain: Option<&[Texture]>,
        wrap: u32,
    ) -> Result<Binding, Stale> {
        let t = pixels.as_ref();
        let max = rec.device.limits().max_texture_dimension_2d as usize;
        if t.w.max(t.h) > max {
            return Err(trace::stale("materials_bind"));
        }
        let _scratch = HOST.reserve(1024).ok_or_else(|| trace::stale("materials_host"))?;
        let mips = if wrap == 0 && chain.is_none() {
            rec.memory.host(512 + t.rgba.len() * 2)?;
            targets::mip_chain_on(t, false)
        } else {
            Vec::new()
        };
        let count = chain.map_or(mips.len() + 1, <[Texture]>::len);
        let bytes = (0..count)
            .map(|i| (t.w >> i).max(1) * (t.h >> i).max(1) * 4)
            .sum::<usize>();
        rec.memory.device(bytes.next_multiple_of(4096))?;
        let image = rec.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("body material"),
            size: wgpu::Extent3d {
                width: t.w as u32,
                height: t.h as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: count as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        rec.defer(&image, 0, pixels)?;
        if let Some(levels) = chain {
            for (i, t) in levels.iter().enumerate().skip(1) {
                rec.memory.host(128 + t.rgba.len() * 4)?;
                rec.defer(
                    &image,
                    i as u32,
                    std::sync::Arc::new(Texture {
                        w: t.w,
                        h: t.h,
                        rgba: t.rgba.clone(),
                    }),
                )?;
            }
        } else {
            for (i, (w, h, rgba)) in mips.into_iter().enumerate() {
                rec.defer(
                    &image,
                    1 + i as u32,
                    std::sync::Arc::new(Texture {
                        w: w as usize,
                        h: h as usize,
                        rgba,
                    }),
                )?;
            }
        }
        let sampler = if wrap == 0 {
            &self.plain
        } else {
            &self.wrap[wrap as usize - 1]
        };
        let view = image.create_view(&Default::default());
        let bind = rec.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("body material"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Ok((bind, view))
    }

    pub(super) fn valid(&self, s: &Scene, level: Option<usize>, tail: &super::snapshot::Tail) -> bool {
        self.stamp == pixels::epoch()
            && self.level == level
            && s.bind_groups.len() == self.original
            && s.slot_words.len() == self.original
            && s.clear_tex.len() == self.original
            && if self.keys.is_empty() {
                s.tex_slots == self.slots
            } else {
                s.tex_slots == self.before
                    && s.old_slots == self.forgotten
                    && self.touched.iter().all(|(i, b)| s.bind_groups.get(*i) == Some(b))
                    && self.live.capacity() - self.live.len() >= s.live_tex.len()
                    && s.live_tex.iter().all(|((key, _), (_, view))| {
                        self.keys.binary_search(key).is_err() || !tail.repainted(view.texture())
                    })
                    && self
                        .codes
                        .iter()
                        .zip(codes())
                        .all(|(a, b)| a.is_none() || *a == b)
            }
    }

    fn carry(
        &mut self,
        groups: &mut [wgpu::BindGroup],
        words: &[u32],
        clear: &[bool],
        alpha: &tie_alpha::Slots,
    ) {
        let mut changed = self.touched.iter().peekable();
        for i in 0..self.original {
            if changed.peek().is_some_and(|p| p.0 == i) {
                changed.next();
                continue;
            }
            swap(&mut self.groups[i], &mut groups[i]);
            self.words[i] = words[i];
            self.clear[i] = clear[i];
            self.alpha.prop_bounds(i, Some(alpha.bound(i)));
        }
    }

    // Measure the first exchange on private tables before the window has any samples.
    pub(super) fn measure(&mut self) -> Duration {
        if self.keys.is_empty() {
            return Duration::ZERO;
        }
        let mut groups = self.groups.clone();
        let words = self.words.clone();
        let clear = self.clear.clone();
        let mut worst = Duration::ZERO;
        for _ in 0..3 {
            let start = Instant::now();
            self.carry(&mut groups, &words, &clear, &Default::default());
            swap(&mut groups, &mut self.groups);
            std::hint::black_box(&groups);
            worst = worst.max(start.elapsed());
        }
        worst
    }

    pub(super) fn install(&mut self, s: &mut Scene) {
        if self.keys.is_empty() {
            return;
        }
        // Preserve unrelated animation writes made since the lease.
        self.carry(&mut s.bind_groups, &s.slot_words, &s.clear_tex, &s.tie_alpha);
        for (k, v) in s.live_tex.drain() {
            if self.keys.binary_search(&k.0).is_ok() {
                self.retired.push((k, v));
            } else {
                self.live.insert(k, v);
            }
        }
        swap(&mut s.live_tex, &mut self.live);
        swap(&mut s.bind_groups, &mut self.groups);
        swap(&mut s.tex_slots, &mut self.slots);
        swap(&mut s.old_slots, &mut self.old);
        swap(&mut s.clear_tex, &mut self.clear);
        swap(&mut s.slot_words, &mut self.words);
        swap(&mut s.tie_alpha, &mut self.alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_chain_shape_and_word() {
        let image = |w, h| Texture {
            w,
            h,
            rgba: vec![[1; 4]; w * h],
        };
        let t = image(5, 3);
        assert!(shape(&t, &[image(5, 3), image(2, 1), image(1, 1)]));
        assert!(!shape(&t, &[image(5, 3), image(1, 1)]));
        assert!(!shape(&t, &[image(5, 3), image(2, 1), image(1, 1), image(1, 1)]));
        assert_eq!(word(Some(37), 3, true), GS_LEVELS | (37 << 2) | (2 << 14));
        assert_eq!(word(None, 3, true), 0);
    }
}
