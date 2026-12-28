//! Reserved ranges in the shared Winner buffers. No queue or frame state on the builder.
use super::*;
use crate::viewer::gpu::plan64::why as trace;
use crate::viewer::{
    Gpu,
    gpu::plan64::{Charge, HOST, Key, Source, Stale, body_install::Recorder},
};
use std::{
    cell::RefCell,
    mem::swap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

type Coat = (Weak<MobyClass>, Arc<OnceLock<coat::Coat>>);
type Rows = Vec<[f32; 20]>;
const PLANNING: u8 = 0;
const SEALED: u8 = 1;
const LOST: u8 = 2;

#[derive(Clone, Copy)]
struct Claim {
    vertices: usize,
    layers: u32,
    pages: u32,
}

#[derive(Default)]
struct Ticket {
    state: AtomicU8,
    claim: OnceLock<Claim>,
    holes: OnceLock<(HashSet<u32>, HashSet<u32>)>,
}

impl Ticket {
    fn seal(&self, claim: Claim) -> Result<(), Stale> {
        self.claim.set(claim).map_err(|_| trace::stale("winner_seal"))?;
        self.state
            .compare_exchange(PLANNING, SEALED, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| trace::stale("winner_seal"))
    }
    fn prevent(&self) -> Option<Claim> {
        // A legacy allocation wins until the command list is ready.
        if self
            .state
            .compare_exchange(PLANNING, LOST, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return None;
        }
        (self.state.load(Ordering::Acquire) == SEALED)
            .then(|| self.claim.get().copied())
            .flatten()
    }
}

struct Proof {
    painted: AtomicBool,
    image: Weak<Texture>,
}

#[derive(Default)]
pub(super) struct Reservations {
    pub(super) armed: bool,
    ticket: RefCell<Weak<Ticket>>,
    // The shelf grows up. The private layers grow down and return through the shelf.
    ceiling: Option<u32>,
    skipped: Option<(u32, u32)>,
    coat: Option<Coat>,
    rows: Rows,
    row_charge: Option<Charge>,
    images: HashMap<u32, Arc<Proof>>,
}

impl Reservations {
    pub(super) fn new() -> Self {
        Self {
            armed: crate::viewer::gpu::plan64::enabled(),
            ..Default::default()
        }
    }
}

impl Crowd {
    fn ticket(&self) -> Option<Arc<Ticket>> {
        self.private.ticket.borrow().upgrade()
    }

    pub(super) fn reserved(&self, n: u32, page: bool) -> bool {
        self.ticket().is_some_and(|t| {
            t.prevent().is_some()
                && t.holes
                    .get()
                    .is_some_and(|(l, p)| if page { p.contains(&n) } else { l.contains(&n) })
        })
    }

    pub(super) fn guard_pages(&mut self) {
        let Some(claim) = self.ticket().and_then(|t| t.prevent()) else {
            return;
        };
        let used = self.first_page + self.pages.len() as u32 + self.extra_descriptors;
        if used < claim.pages {
            self.private.skipped = Some((used, claim.pages));
            self.extra_descriptors += claim.pages - used;
        }
    }

    pub(super) fn return_reservations(&mut self) {
        if self.ticket().is_none() {
            if let Some((from, end)) = self.private.skipped.take() {
                self.extra_descriptors -= end - from;
                for page in from..end {
                    self.give_page(page);
                }
            }
        }
        if !self.private.images.is_empty() {
            self.private
                .images
                .retain(|k, p| self.layers.contains_key(k) && !p.painted.load(Ordering::Acquire));
        }
    }

    pub(super) fn reset_reservations(&mut self) {
        self.private.armed = self.ticket().is_some() || crate::viewer::gpu::plan64::enabled();
        self.private.skipped = None;

        self.private.ceiling = None;
        self.private.images.clear();
        self.private.coat = None;
        self.private.rows = Vec::new();
        self.private.row_charge = None;
        self.guard_pages();
    }

    pub(super) fn vertex_limit(&self) -> usize {
        self.ticket()
            .and_then(|t| t.prevent())
            .map_or(self.room, |c| c.vertices.min(self.room))
    }

    pub(super) fn guard_layers(&mut self) -> u32 {
        self.guard_pages();
        let limit = self.max_tex;
        self.max_tex = self.private.ceiling.unwrap_or(limit);
        if let Some(claim) = self.ticket().and_then(|t| t.prevent()) {
            self.max_tex = self.max_tex.min(claim.layers);
        }
        limit
    }

    pub(super) fn restore_layers(&mut self, limit: u32, needed: u32, _ok: bool, key: u32) {
        self.max_tex = limit;
        if needed != 0 {
            self.private.images.remove(&key);
        }
    }

    pub(super) fn coat_ready(&mut self, a: &Live<'_>) -> bool {
        let ready = self.coats.of(a);
        if self.private.armed && a.costume_crc != 0 {
            self.private.coat = ready.as_ref().map(|c| (Arc::downgrade(a.class), c.clone()));
        }
        ready.is_some()
    }

    pub(super) fn ensure_rows(&mut self, rows: &mut Rows) {
        // Signed actors may already have written the prefix in this view.
        if rows.len() < self.private.rows.len() {
            self.private.rows[..rows.len()].copy_from_slice(rows);
            swap(rows, &mut self.private.rows);
            self.private.rows.clear();
        }
    }

    pub(super) fn invalidate_image(&self, key: u32) {
        if let Some(p) = self.private.images.get(&key) {
            p.painted.store(true, Ordering::Release);
        }
    }
}

#[derive(Clone)]
struct Occupant {
    bytes: usize,
    slot: usize,
    mesh: Weak<MobyClass>,
    stamp: u64,
    start: u32,
    end: u32,
    first: usize,
    len: usize,
}
impl Occupant {
    fn same(&self, e: &Entry) -> bool {
        self.mesh.ptr_eq(&e.mesh)
            && (self.stamp, self.start, self.end, self.first, self.len)
                == (e.stamp, e.start, e.end, e.first, e.len)
    }
}

struct State {
    ticket: Arc<Ticket>,
    skin: wgpu::Buffer,
    pages: wgpu::Buffer,
    bank: wgpu::Texture,
    joints: wgpu::Buffer,
    occupants: Vec<Occupant>,
    layers: HashMap<u32, u32>,
    fx: HashMap<usize, u32>,
    descriptors: HashMap<(u32, u32), u32>,
    extra: u32,
    stamps: u64,
    ceiling: u32,
    high: u32,
    free: Vec<u32>,
    vacant: Vec<u32>,
    coat: Option<Coat>,
    length: u32,
    images: HashMap<u32, Arc<Proof>>,
    shadow: Crowd,
    _charge: Charge,
}

pub(in crate::viewer) struct CastLease(Option<State>);
pub(in crate::viewer) struct CastSwap(Option<Ready>);

fn active(g: &Gpu) -> Option<(&Crowd, &backend::Renderer)> {
    let stage = g.metalenv.studio.winner.as_ref()?;
    Some((stage.actors.as_ref()?.crowd.as_ref()?, &stage.renderer))
}

impl CastLease {
    pub(in crate::viewer) fn open(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|s| s.ticket.state.load(Ordering::Acquire) == PLANNING)
    }
    pub(in crate::viewer) fn capture(g: &Gpu) -> Option<Self> {
        let Some((c, r)) = active(g) else {
            return Some(Self(None));
        };
        if !c.private.armed || c.ticket().is_some() || c.private.skipped.is_some() {
            return trace::none("winner_capture");
        }
        let coat_bytes = c.private.coat.as_ref().and_then(|(_, k)| k.get()).map_or(0, |v| {
            std::mem::size_of_val(v.blades.as_slice()) + std::mem::size_of_val(v.combed.as_slice())
        });
        let bytes = 8192
            + coat_bytes
            + c.slots.len() * 256
            + (c.source_pages.len() + c.pages.len() + c.layers.len() + c.fx.len()) * 256;
        let memory = HOST.reserve(bytes).or_else(|| trace::none("winner_lease_host"))?;
        let ticket = Arc::new(Ticket::default());
        let shadow = Crowd {
            has_ice: c.has_ice,
            room: c.room,
            surface: c.surface.clone(),
            general: c.general,
            base_v: c.base_v,
            base_i: c.base_i,
            base_j: c.base_j,
            first_page: c.first_page,
            first_layer: c.first_layer,
            max_tex: c.max_tex,
            source_pages: c.source_pages.clone(),
            page_slots: c.page_slots,
            equipment_end: c.equipment_end,
            layers: c.layers.clone(),
            pages: c.pages.clone(),
            extra_descriptors: c.extra_descriptors,
            ..Default::default()
        };
        let state = State {
            ticket: ticket.clone(),
            skin: r.skin.clone().or_else(|| trace::none("winner_skin"))?,
            pages: r.pages.clone(),
            bank: r.bank1.clone(),
            joints: r.joints.clone().or_else(|| trace::none("winner_rows"))?,
            occupants: c
                .slots
                .iter()
                .map(|(&slot, e)| Occupant {
                    bytes: e.bind.capacity() * 64
                        + (e.indices.capacity() + e.hair.capacity() + e.used.capacity()) * 4
                        + e.patches.capacity() * 8
                        + e.pages.0.capacity() * 8
                        + e.len * 256,
                    slot,
                    mesh: e.mesh.clone(),
                    stamp: e.stamp,
                    start: e.start,
                    end: e.end,
                    first: e.first,
                    len: e.len,
                })
                .collect(),
            layers: c.layers.clone(),
            fx: c.fx.clone(),
            descriptors: c.pages.clone(),
            extra: c.extra_descriptors,
            stamps: c.stamps,
            ceiling: c.private.ceiling.unwrap_or(c.max_tex),
            high: c.shelf.high,
            free: c.shelf.layers.clone(),
            vacant: c.shelf.pages.clone(),
            coat: c.private.coat.clone(),
            length: coat::length().to_bits(),
            images: c.private.images.clone(),
            shadow,
            _charge: memory,
        };
        c.private.ticket.replace(Arc::downgrade(&ticket));
        Some(Self(Some(state)))
    }

    pub(in crate::viewer) fn cook(self, src: &Source, rec: &mut Recorder<'_>) -> Result<CastSwap, Stale> {
        Ok(CastSwap(match self.0 {
            Some(s) => Some(Ready::build(s, src, rec)?),
            None => None,
        }))
    }
}

#[track_caller]
fn declined(reason: &'static str) -> bool {
    trace::stale(reason);
    false
}

impl State {
    fn valid(&self, c: &Crowd, r: &backend::Renderer) -> bool {
        let ready = c.ticket().is_some_and(|t| Arc::ptr_eq(&t, &self.ticket))
            && self.ticket.state.load(Ordering::Acquire) == SEALED
            && c.private.skipped.is_none();
        let coat = match (&self.coat, &c.private.coat) {
            (None, _) => true,
            (Some((a, b)), Some((x, y))) => a.ptr_eq(x) && Arc::ptr_eq(b, y) && b.get().is_some(),
            _ => false,
        };
        if !ready {
            return declined("winner_ticket");
        }
        if !coat || self.length != coat::length().to_bits() {
            return declined("winner_coat");
        }
        if !self.skin_is_current(r) || !Arc::ptr_eq(&c.surface, &self.shadow.surface) {
            return declined("winner_buffers");
        }
        if c.new_page.get() && self.shadow.slots.values().any(|e| e.wants) {
            return declined("winner_new_page");
        }
        if c.shelf.high != self.high
            || c.shelf.layers != self.free
            || c.shelf.pages != self.vacant
            || c.private.ceiling.unwrap_or(c.max_tex) != self.ceiling
            || c.layers != self.layers
            || c.pages != self.descriptors
            || c.extra_descriptors != self.extra
            || c.fx != self.fx
        {
            return declined("winner_shelf");
        }
        if c.stamps != self.stamps
            || c.slots.len() != self.occupants.len()
            || self
                .occupants
                .iter()
                .any(|o| !c.slots.get(&o.slot).is_some_and(|e| o.same(e)))
        {
            return declined("winner_occupants");
        }
        self.images.iter().all(|(k, p)| {
            !p.painted.load(Ordering::Acquire) && c.private.images.get(k).is_some_and(|q| Arc::ptr_eq(p, q))
        }) || declined("winner_paint")
    }
    fn skin_is_current(&self, r: &backend::Renderer) -> bool {
        r.skin.as_ref() == Some(&self.skin)
            && r.pages == self.pages
            && r.bank1 == self.bank
            && r.joints.as_ref() == Some(&self.joints)
            && r.recorded_frame_bytes().len() / 4 >= 72 + (self.pages.size() / 32) as usize
    }
}

struct Ready {
    state: State,
    changed: HashSet<usize>,
    retired: Vec<Entry>,
    flags: Vec<(u32, u32)>,
    rows: Rows,
    row_charge: Option<Charge>,
    images: HashMap<u32, Arc<Proof>>,
    ceiling: u32,
}

impl CastSwap {
    pub(in crate::viewer) fn valid(&self, g: &Gpu) -> bool {
        match (&self.0, active(g)) {
            (None, None) => true,
            (Some(p), Some((c, r))) => {
                if !p.state.valid(c, r) {
                    return false;
                }
                p.state
                    .shadow
                    .slots
                    .values()
                    .all(|e| e.mesh.strong_count() > 0 && e.first + e.len <= p.rows.len())
                    && p.flags
                        .iter()
                        .all(|&(i, _)| i < PAGE_LIMIT && (i as u64 + 1) * 32 <= r.pages.size())
                    || declined("winner_ranges")
            }
            _ => declined("winner_active"),
        }
    }

    pub(in crate::viewer) fn install(&mut self, g: &mut Gpu) {
        let Some(p) = &mut self.0 else {
            return;
        };
        let stage = g.metalenv.studio.winner.as_mut().unwrap();
        let c = stage.actors.as_mut().unwrap().crowd.as_mut().unwrap();
        let next = &mut p.state.shadow;
        for &(page, bits) in &p.flags {
            stage.renderer.set_page_flags(page, bits);
        }
        for e in next.slots.values_mut() {
            e.seen = c.shelf.round;
        }
        for (i, e) in c.slots.drain() {
            if p.changed.contains(&i) {
                p.retired.push(e);
            } else {
                next.slots.insert(i, e);
            }
        }
        c.live.retain(|i| !p.changed.contains(i));
        swap(&mut c.slots, &mut next.slots);
        swap(&mut c.pages, &mut next.pages);
        swap(&mut c.shelf.layers, &mut next.shelf.layers);
        swap(&mut c.shelf.pages, &mut next.shelf.pages);
        c.extra_descriptors = next.extra_descriptors;
        swap(&mut c.layers, &mut next.layers);
        swap(&mut c.private.images, &mut p.images);
        swap(&mut c.private.rows, &mut p.rows);
        swap(&mut c.private.row_charge, &mut p.row_charge);
        c.private.ceiling = Some(p.ceiling);
        c.stamps = next.stamps;
        c.dirty = true;
        c.private.ticket.get_mut().clone_from(&Weak::new());
    }
}

fn layer_start(ceiling: u32, high: u32, count: u32) -> Option<u32> {
    ceiling.checked_sub(count).filter(|&floor| floor >= high)
}

fn page_number(first: u32, slots: u32, used: u32) -> Option<u32> {
    // The pivot and up to eight caster boxes are written on every draw.
    (used.checked_add(9)? < slots).then(|| first + used)
}

struct Pages<'a, 'b> {
    rec: &'a mut Recorder<'b>,
    bank: &'a wgpu::Texture,
    descriptors: &'a wgpu::Buffer,
    high: u32,
    sources: &'a crate::viewer::gpu::plan64::Images,
    claimed: HashSet<u32>,
    ceiling: u32,
    images: HashMap<u32, Arc<Proof>>,
    flags: Vec<(u32, u32)>,
}
impl Pages<'_, '_> {
    fn rim(&mut self, c: &Crowd, a: &Live<'_>, w: &liquid::Window) -> Result<(), Stale> {
        let layer = *c.layers.get(&w.data).ok_or_else(|| trace::stale("winner_rim"))?;
        if !self.claimed.contains(&layer) {
            return Ok(());
        }
        let key = w.data & !paged::DATA;
        let t = a.textures.get(&key).ok_or_else(|| trace::stale("winner_rim"))?;
        let m = &a.class.mesh;
        let _scratch = HOST
            .reserve(4096 + t.rgba.len() * 4 + m.faces.len() * 768)
            .ok_or_else(|| trace::stale("winner_rim"))?;
        let fill =
            crate::viewer::liquid::Fill::find((a.class_id, a.id), &m.positions, &m.uvs, &m.faces, a.textures)
                .ok_or_else(|| trace::stale("winner_rim"))?;
        let [_, mut low] = halves(t).ok_or_else(|| trace::stale("winner_rim"))?;
        fill.rim(
            &m.positions,
            &m.uvs,
            &m.faces,
            t,
            key,
            &mut low.rgba,
            low.w,
            low.w / 512,
        );
        // The modified companion can no longer prove equality with a raw page.
        self.images.remove(&key);
        self.upload(layer, &low, None)
    }

    fn blend(&mut self, c: &mut Crowd, k: &Key, class: &MobyClass, src: &Source) -> Result<(), Stale> {
        if k.additive || k.alpha >= 96 || k.costume_crc != 0 || crate::devtune::f32("winner_ordered", 0.) < 0.5
        {
            return Ok(());
        }
        let m = &class.mesh;
        if m.faces.len() > 8192
            || !m.colours.is_empty()
            || !class.flat.is_empty()
            || !class.metal.is_empty()
            || paged::has(m)
            || chart(&m.uvs).is_none()
        {
            return Ok(());
        }
        for &(material, _) in &m.faces {
            let key = material & rac_formats::mobies::KEY_MASK;
            if !c.pages.contains_key(&(key, 0)) {
                self.assign(
                    c,
                    key,
                    src.textures
                        .get(&key)
                        .ok_or_else(|| trace::stale("winner_blend"))?,
                    None,
                    0,
                    false,
                )?;
            }
        }
        Ok(())
    }

    fn upload(&mut self, layer: u32, t: &Texture, plane: Option<bool>) -> Result<(), Stale> {
        let width = self.bank.width();
        if width == 0 || width > 512 || width != self.bank.height() || !width.is_power_of_two() {
            return Err(trace::stale("winner_upload"));
        }
        let skip = (512 / width).ilog2();
        if skip >= 8 || self.bank.mip_level_count() < 8 - skip {
            return Err(trace::stale("winner_upload"));
        }
        self.rec.check()?;
        let _scratch = HOST.reserve(2 << 20).ok_or_else(|| trace::stale("winner_host"))?;
        let levels = super::super::pages::early::private_levels(t, plane);
        if levels.len() != 8 {
            return Err(trace::stale("winner_upload"));
        }
        for (m, level) in levels.iter().enumerate().skip(skip as usize) {
            self.rec.image(self.bank, layer, m as u32 - skip, level)?;
        }
        Ok(())
    }

    fn take(&mut self, c: &mut Crowd) -> Result<u32, Stale> {
        let layer = if let Some(v) = c.shelf.layers.pop() {
            v
        } else {
            self.ceiling =
                layer_start(self.ceiling, self.high, 1).ok_or_else(|| trace::stale("winner_layers"))?;
            c.first_layer + self.ceiling
        };
        self.claimed.insert(layer);
        Ok(layer)
    }

    fn layers(&mut self, c: &mut Crowd, key: u32, t: &Texture, paired: bool) -> Result<u32, Stale> {
        if let Some(&v) = c.layers.get(&key) {
            if paired && !c.layers.contains_key(&(key | paged::DATA)) {
                return Err(trace::stale("winner_layers"));
            }
            return Ok(v);
        }
        let at = self.take(c)?;
        if paired {
            if t.w == 0 || t.h != t.w * 2 || t.rgba.len() != t.w * t.h {
                return Err(trace::stale("winner_layers"));
            }
            let data = self.take(c)?;
            self.upload(at, t, Some(false))?;
            self.upload(data, t, Some(true))?;
            c.layers.insert(key | paged::DATA, data);
        } else {
            self.upload(at, t, None)?;
        }
        let image = self
            .sources
            .handle(&key)
            .ok_or_else(|| trace::stale("winner_layers"))?;
        self.images.insert(
            key,
            Arc::new(Proof {
                painted: AtomicBool::new(false),
                image: Arc::downgrade(&image),
            }),
        );
        c.layers.insert(key, at);
        Ok(at)
    }

    fn assign(
        &mut self,
        c: &mut Crowd,
        key: u32,
        t: &Texture,
        style: Option<u32>,
        role: i32,
        holes: bool,
    ) -> Result<u32, Stale> {
        let pair = style.filter(|&s| crate::viewer::studio::body_page::tagged(s));
        let variant = pair.map_or_else(
            || style.map_or(0, |s| s + 1) | (role.unsigned_abs() << 8) | (u32::from(holes) << 24),
            |tag| tag + 1,
        );
        let layer = self.layers(c, key, t, pair.is_some())?;
        if let Some(&page) = c.pages.get(&(key, variant)) {
            return Ok(page);
        }
        let used = c.pages.len() as u32 + c.extra_descriptors;
        let page = if let Some(i) = c
            .shelf
            .pages
            .iter()
            .position(|&p| p < c.first_page + c.page_slots)
        {
            c.extra_descriptors = c
                .extra_descriptors
                .checked_sub(1)
                .ok_or_else(|| trace::stale("winner_assign"))?;
            c.shelf.pages.swap_remove(i)
        } else {
            page_number(c.first_page, c.page_slots, used).ok_or_else(|| trace::stale("winner_descriptors"))?
        };
        let (flags, descriptor) = if let Some(tag) = pair {
            let other = *c
                .layers
                .get(&(key | paged::DATA))
                .ok_or_else(|| trace::stale("winner_assign"))?;
            (
                0x1080 | tag << 16,
                [1f32, layer as f32, 3., -(8192. + other as f32), 1., 1., 1., 0.],
            )
        } else {
            (
                Crowd::page_flags(t, style, role, holes).ok_or_else(|| trace::stale("winner_assign"))?,
                c.descriptor(page, layer, key, t, style, role),
            )
        };
        if page >= PAGE_LIMIT {
            return Err(trace::stale("winner_assign"));
        }
        self.rec.patch(
            self.descriptors,
            page as usize * 32,
            bytemuck::cast_slice(&descriptor),
        )?;
        self.flags.push((page, flags));
        c.pages.insert((key, variant), page);
        Ok(page)
    }
}

// Packing reads only palette presence and length. world_rows always uses the live pose.
fn shape<'a>(slot: usize, k: &Key, class: &'a Arc<MobyClass>, src: &'a Source) -> Result<Live<'a>, Stale> {
    static SHAPE: [[f32; 12]; 256] = [[0.; 12]; 256];
    let pose = match k.palette {
        None => None,
        Some(n @ 1..=256) => Some(&SHAPE[..n]),
        _ => return Err(trace::stale("winner_shape")),
    };
    Ok(Live {
        class_id: k.class_id,
        class,
        textures: &src.textures,
        alpha: k.alpha,
        additive: k.additive,
        detailed: k.detailed,
        raw_tint: None,
        slot,
        record: 0,
        part: k.part,
        id: k.id,
        costume_crc: k.costume_crc,
        stretched: k.stretched,
        warp: None,
        tint: k.tint,
        axes: [[0.; 3]; 3],
        origin: [0.; 3],
        scale: 1.,
        pose,
    })
}

fn stream(
    c: &mut Crowd,
    a: &Live<'_>,
    pages: &mut Pages<'_, '_>,
    coat: Option<&Arc<OnceLock<coat::Coat>>>,
) -> Result<known::Bind, Stale> {
    let class = a.class;
    let mesh = &class.mesh;
    let n = mesh.positions.len();
    let count = a.pose.map_or(1, |p| p.len());
    let suit = a.costume_crc != 0;
    if n < 3
        || mesh.faces.is_empty()
        || mesh.faces.len() > EXTRA_I / 3
        || mesh.uvs.len() != n
        || mesh.normals.len() != n
        || !mesh.colours.is_empty()
        || !class.flat.is_empty()
        || (!class.skin.is_empty() && class.skin.len() != n)
        || (suit && a.pose.is_none())
        || picture_key(a.id).is_some()
    {
        return Err(trace::stale("winner_stream"));
    }
    if crate::devtune::f32("cast_known", 1.) <= 0.5 {
        return Err(trace::stale("winner_stream"));
    }
    let chart = c
        .known
        .chart(a, c.general, true)
        .map_err(|reason| trace::stale(reason))?;
    let known::Chart {
        equipment,
        figure,
        on_page,
        ..
    } = chart;
    if !c.general && (suit || (!class.metal.is_empty() && (!equipment || a.part == 0))) {
        return Err(trace::stale("winner_stream"));
    }
    let wet = liquid::Window::find(a, on_page);
    let fixture = super::super::policy::mixed_fixture(a.id);
    let mut inputs = known::Inputs::default();
    inputs.private = true;
    let mut open = Vec::new();
    let eligible = veil::eligible_with(a, || on_page);
    let holes = eligible && crate::devtune::f32("cast_holes", 1.) > 0.5;
    let (split, asked) = if fixture {
        (
            Some(mixed::Materials::classify(a).ok_or_else(|| trace::stale("winner_stream"))?),
            Default::default(),
        )
    } else if eligible {
        let (keys, kind, pages) = veil::keys_by(a, |key, t| {
            let (kind, gap) = inputs.cover(&mut c.known, key, t);
            open.push((key, if holes { gap } else { 0. }));
            kind
        });
        if pages.missing().is_some() {
            return Err(trace::stale("winner_stream"));
        }
        (
            (kind == veil::Veil::Part).then(|| mixed::Materials::veiled(a, keys)),
            pages,
        )
    } else {
        Default::default()
    };
    let apron = count == 1 && !suit && !figure && !equipment && !fixture;
    let plan = known::Plan {
        enabled: true,
        eligible,
        holes,
        apron,
        fixture,
        wet,
        open,
        split,
        asked,
    };
    c.pack(
        a,
        |c, k, t, s, r, h| pages.assign(c, k, t, s, r, h).map_err(|_| "private page"),
        chart,
        None,
        coat,
        &mut inputs,
        plan,
    )
    .map_err(|reason| {
        if reason == "private page" {
            Stale
        } else {
            trace::stale(reason)
        }
    })
}

fn gap(spans: &mut Vec<(usize, usize)>, start: usize, limit: usize, n: usize) -> Option<usize> {
    let mut at = start;
    let mut pos = 0;
    for &(lo, hi) in spans.iter() {
        if at.checked_add(n)? <= lo {
            break;
        }
        at = at.max(hi);
        pos += 1;
    }
    let end = at.checked_add(n)?;
    if end > limit {
        return None;
    }
    spans.insert(pos, (at, end));
    Some(at)
}

type Spans = Vec<(usize, usize)>;

fn start_ranges(
    state: &mut State,
    src: &Source,
    rec: &mut Recorder<'_>,
    changed: &HashSet<usize>,
) -> Result<(Spans, Spans), Stale> {
    let meshes: HashMap<_, _> = src
        .changes
        .iter()
        .filter_map(|s| s.body.as_ref())
        .map(|(k, class)| (k.class_id, Arc::as_ptr(class)))
        .collect();
    for o in state.occupants.iter().filter(|o| !changed.contains(&o.slot)) {
        let id = src
            .classes
            .get(o.slot)
            .ok_or_else(|| trace::stale("winner_build"))?;
        if meshes.get(id).is_some_and(|&ptr| ptr != o.mesh.as_ptr()) {
            return Err(trace::stale("winner_build"));
        }
    }
    let retired = state
        .occupants
        .iter()
        .filter(|o| changed.contains(&o.slot))
        .map(|o| o.bytes)
        .sum::<usize>();
    if retired != 0 {
        rec.memory.host(retired)?;
    }
    let c = &mut state.shadow;
    c.slots.reserve(state.occupants.len() + src.changes.len());
    c.stamps = state.stamps;
    c.shelf.layers = state.free.clone();
    c.shelf.pages = state.vacant.clone();
    let mut joints: Vec<_> = state
        .occupants
        .iter()
        .filter(|o| !changed.contains(&o.slot))
        .map(|o| (o.first, o.first + o.len))
        .collect();
    joints.sort_unstable();
    let mut occupied: Vec<_> = state
        .occupants
        .iter()
        .map(|o| (o.start as usize, o.end as usize))
        .collect();
    occupied.sort_unstable();
    Ok((joints, occupied))
}

impl Ready {
    fn build(mut state: State, src: &Source, rec: &mut Recorder<'_>) -> Result<Self, Stale> {
        rec.memory
            .host(4096 + (state.occupants.len() + src.changes.len()) * 1536)?;
        let changed: HashSet<_> = src.changes.iter().map(|s| s.index).collect();
        let (mut joints, mut occupied) = start_ranges(&mut state, src, rec, &changed)?;
        let c = &mut state.shadow;
        let mut limit = c.room;
        let mut used_coat = false;
        let mut row_end = joints.iter().map(|r| r.1).max().unwrap_or(c.base_j);
        let mut pages = Pages {
            rec,
            bank: &state.bank,
            descriptors: &state.pages,
            high: state.high,
            sources: &src.textures,
            claimed: HashSet::new(),
            ceiling: state.ceiling,
            images: state.images.clone(),
            flags: Vec::new(),
        };
        let mut checked = HashSet::new();
        for s in &src.changes {
            pages.rec.check()?;
            let Some((key, class)) = &s.body else {
                continue;
            };
            trace::unit(key.unit);
            for &(m, _) in &class.mesh.faces {
                let k = m & rac_formats::mobies::KEY_MASK;
                if !checked.insert(k) {
                    continue;
                }
                let t = src.textures.get(&k).ok_or_else(|| trace::stale("winner_build"))?;
                if state.layers.contains_key(&k)
                    && !src.textures.resident(&k)
                    && !state.images.get(&k).is_some_and(|p| {
                        !p.painted.load(Ordering::Acquire) && std::ptr::eq(p.image.as_ptr(), t)
                    })
                {
                    return Err(trace::stale("winner_build"));
                }
                pages.rec.memory.host(512)?;
            }
            if key.stretched || key.additive || !matches!(key.alpha, 127 | 128) {
                pages.blend(c, key, class, src)?;
                continue;
            }
            let m = &class.mesh;
            if !m.colours.is_empty()
                || !class.flat.is_empty()
                || picture_key(key.id).is_some()
                || m.normals.len() != m.positions.len()
                || m.faces.len() > EXTRA_I / 3
                || !matches!(key.palette, None | Some(1..=256))
                || (key.costume_crc != 0 && key.palette.is_none())
            {
                continue;
            }
            let a = shape(s.index, key, class, src)?;
            if c.known.chart(&a, c.general, true).is_err() {
                continue;
            }
            let coat = if c.room > EXTRA_V
                && key.costume_crc != 0
                && coat::length() > 0.
                && crate::looks::get().fur.is_some()
            {
                let coat = state
                    .coat
                    .as_ref()
                    .filter(|(owner, ready)| owner.as_ptr() == Arc::as_ptr(class) && ready.get().is_some())
                    .map(|(_, r)| r);
                used_coat |= coat.is_some();
                coat
            } else {
                None
            };
            let count = key.palette.unwrap_or(1);
            let row = gap(&mut joints, c.base_j, c.base_j + joint_room(), count)
                .ok_or_else(|| trace::stale("winner_joints"))?;
            let entry = prepare_entry(c, &a, &mut pages, coat, row, &mut occupied)?;
            row_end = row_end.max(row + count);
            limit = limit.min(entry.start as usize - c.base_v as usize);
            pages.rec.patch(
                &state.skin,
                entry.start as usize * 64,
                bytemuck::cast_slice(&entry.bind),
            )?;
            c.slots.insert(s.index, entry);
        }
        state.images.retain(|k, _| checked.contains(k));
        if row_end * 80 > state.joints.size() as usize {
            return Err(trace::stale("winner_build"));
        }
        let row_charge = HOST
            .reserve(128 + row_end * 80)
            .ok_or_else(|| trace::stale("winner_host"))?;
        let rows = vec![[0.; 20]; row_end];
        if !used_coat {
            state.coat = None;
        }
        let layers = pages
            .claimed
            .iter()
            .map(|l| l - c.first_layer)
            .min()
            .unwrap_or(pages.ceiling);
        let holes = pages.flags.iter().map(|&(p, _)| p).collect();
        state
            .ticket
            .holes
            .set((std::mem::take(&mut pages.claimed), holes))
            .map_err(|_| trace::stale("winner_build"))?;
        let claim = Claim {
            vertices: limit,
            layers,
            pages: c.first_page + c.pages.len() as u32 + c.extra_descriptors,
        };
        let Pages {
            flags,
            images,
            ceiling,
            ..
        } = pages;
        state.ticket.seal(claim)?;
        Ok(Self {
            state,
            changed,
            retired: Vec::with_capacity(src.changes.len()),
            flags,
            rows,
            row_charge: Some(row_charge),
            images,
            ceiling,
        })
    }
}

fn contour_room(a: &Live<'_>, len: usize) -> usize {
    let m = &a.class.mesh;
    if len != 1
        || a.costume_crc != 0
        || a.tint.is_some()
        || a.part != 0
        || a.alpha != 128
        || !(12..=8192).contains(&m.faces.len())
    {
        return 0;
    }
    let mut groups = [(0u32, 0usize); 16];
    let mut count = 0;
    for &(k, _) in &m.faces {
        if k & rac_formats::mobies::KEY_MASK != k {
            return 0;
        }
        if let Some((_, n)) = groups[..count].iter_mut().find(|g| g.0 == k) {
            *n += 1;
        } else if count == groups.len() {
            return 0;
        } else {
            groups[count] = (k, 1);
            count += 1;
        }
    }
    if count < 2 {
        return 0;
    }
    // At most the nodes and edges of one 32 by 32 triangular grid per selected face.
    groups[..count]
        .iter()
        .map(|&(_, n)| n)
        .filter(|&n| matches!(n, 2 | 4 | 6 | 8) && n * 4 < m.faces.len())
        .sum::<usize>()
        * 2304
}

fn prepare_entry(
    c: &mut Crowd,
    a: &Live<'_>,
    pages: &mut Pages<'_, '_>,
    coat: Option<&Arc<OnceLock<coat::Coat>>>,
    first: usize,
    occupied: &mut Vec<(usize, usize)>,
) -> Result<Entry, Stale> {
    let mesh = &a.class.mesh;
    let (verts, faces) = (mesh.positions.len(), mesh.faces.len());
    let coat_points = coat.and_then(|k| k.get()).map_or(0, |v| v.blades.len() * 5);
    let mut ceiling = verts
        .checked_add(coat_points)
        .ok_or_else(|| trace::stale("winner_prepare_entry"))?;
    let len = a.pose.map_or(1, |p| p.len());
    ceiling += contour_room(a, len);
    let _scratch = HOST
        .reserve(65536 + ceiling * 144 + faces * 40 + coat_points * 128)
        .ok_or_else(|| trace::stale("winner_prepare_entry"))?;
    let known::Bind {
        mut vertices,
        mut indices,
        patches,
        hair,
        used,
        worn,
        wet,
        split,
        asked,
    } = stream(c, a, pages, coat)?;
    let wet = wet.filter(|w| w.page != 0);
    if let Some(window) = &wet {
        pages.rim(c, a, window)?;
    }
    let start = gap(
        occupied,
        c.base_v as usize,
        c.base_v as usize + c.room,
        vertices.len(),
    )
    .ok_or_else(|| trace::stale("winner_vertices"))?;
    let end = start
        .checked_add(vertices.len())
        .filter(|&n| n <= c.base_v as usize + c.room && n <= u32::MAX as usize)
        .ok_or_else(|| trace::stale("winner_prepare_entry"))?;
    if vertices.is_empty() || indices.is_empty() || indices.len() > EXTRA_I {
        return Err(trace::stale("winner_prepare_entry"));
    }
    drop(_scratch);
    pages.rec.memory.host(
        512 + vertices.capacity() * 64
            + (indices.capacity() + used.capacity() + hair.capacity()) * 4
            + patches.capacity() * 8
            + asked.0.capacity() * 8
            + len * 256,
    )?;
    for v in &mut indices {
        *v += start as u32;
    }
    residency::rebase(&mut vertices, 0, first);
    let stamp = c
        .stamps
        .checked_add(1)
        .ok_or_else(|| trace::stale("winner_prepare_entry"))?;
    c.stamps = stamp;
    Ok(Entry {
        used,
        seen: 0,
        worn,
        furry: coat.is_some(),
        split,
        pages: asked,
        liquid: wet,
        wants: paged::has(mesh) && crate::viewer::liquid::worn(a.class_id, a.id),
        start: start as u32,
        bind: vertices.into(),
        fresh: true,
        stamp,
        picture: None,
        tint: a.tint,
        patches,
        mesh: Arc::downgrade(a.class),
        signature: signature(a),
        indices,
        first,
        len,
        end: end as u32,
        hair,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_skin_preserves_the_serial_lanes_and_local_indices() {
        use crate::viewer::gpu::plan64::{Epoch, Layout};
        let mut mesh = rac_formats::mesh::Mesh::new(String::new());
        mesh.positions = vec![[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        mesh.normals = vec![[0., 0., 1.]; 3];
        mesh.uvs = vec![[0.25, 0.5]; 3];
        mesh.faces = vec![(5, [0, 1, 2]), (5, [2, 1, 0])];
        let class = Arc::new(MobyClass {
            mesh,
            scale: 1.,
            skin: vec![],
            normals: vec![],
            flat: vec![],
            bsphere: [0.; 4],
            colour_start: 3,
            joints: 0,
            second_last_start: 0,
            last_start: 0,
            glow: 0,
            collision: None,
            metal: vec![],
            kind: 5,
            shadow_prims: vec![],
        });
        let src = Source {
            base: Layout::new(Epoch::new(1, 2, 3)),
            classes: vec![4],
            changes: vec![],
            chains: HashMap::new(),
            textures: {
                let mut t = crate::viewer::gpu::plan64::Images::default();
                t.insert(
                    5,
                    Texture {
                        w: 1,
                        h: 1,
                        rgba: vec![[128; 4]],
                    },
                );
                t
            },
        };
        let k = Key {
            unit: 1,
            model: 1,
            rev: 1,
            class_id: 4,
            id: 1,
            costume_crc: 0,
            part: 0,
            palette: None,
            tint: None,
            detailed: false,
            alpha: 128,
            additive: false,
            stretched: false,
            materials: 1,
        };
        let a = shape(0, &k, &class, &src).unwrap();
        let chart = known::Chart {
            base: 0,
            figure: false,
            bias: 0.,
            equipment: false,
            on_page: false,
        };
        let plan = known::Plan {
            enabled: true,
            eligible: false,
            holes: false,
            apron: true,
            fixture: false,
            wet: None,
            open: vec![],
            split: None,
            asked: Default::default(),
        };
        let mut b = Crowd::default()
            .pack(
                &a,
                |_, key, _, _, _, _| {
                    assert_eq!(key, 5);
                    Ok(19)
                },
                chart,
                None,
                None,
                &mut known::Inputs::default(),
                plan,
            )
            .unwrap();
        residency::rebase(&mut b.vertices, 0, 7);
        let serial: Vec<[f32; 16]> = class
            .mesh
            .positions
            .iter()
            .map(|&[x, y, z]| [x, y, z, 19., 0., 0., 1., 0., 0.25, 0.5, 1., 0., 0., 7., 0., 0.])
            .collect();
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&b.vertices),
            bytemuck::cast_slice::<_, u8>(&serial)
        );
        assert_eq!(b.indices, [0, 1, 2, 2, 1, 0]);
        assert_eq!(b.used, [19]);
        assert_eq!(
            Crowd::page_flags(&src.textures[&5], Some(1), 0, true),
            Some(0x04411080)
        );
        assert_eq!(Crowd::page_flags(&src.textures[&5], Some(48), 0, false), None);
    }
    #[test]
    fn legacy_growth_before_sealing_invalidates_the_batch() {
        let ticket = Ticket::default();
        assert!(ticket.prevent().is_none());
        assert_eq!(
            ticket.seal(Claim {
                vertices: 50,
                layers: 7,
                pages: 14
            }),
            Err(Stale)
        );
    }
    #[test]
    fn pending_copies_keep_their_ranges_even_over_a_reset() {
        let mut c = Crowd {
            room: 100,
            max_tex: 13,
            first_page: 10,
            ..Default::default()
        };
        let ticket = Arc::new(Ticket::default());
        c.private.ticket.replace(Arc::downgrade(&ticket));
        ticket
            .seal(Claim {
                vertices: 50,
                layers: 7,
                pages: 14,
            })
            .unwrap();
        assert_eq!(c.vertex_limit(), 50);
        let limit = c.guard_layers();
        assert_eq!((c.max_tex, c.extra_descriptors), (7, 4));
        c.max_tex = limit;
        c.reset_keys(&mut Vec::new());
        assert_eq!(c.vertex_limit(), 50);
        assert_eq!(c.extra_descriptors, 4);
        drop(ticket);
        c.return_reservations();
        assert_eq!(c.vertex_limit(), 100);
    }
    #[test]
    fn shelf_holes_stay_private_until_the_last_copy() {
        let mut c = Crowd {
            first_layer: 5,
            max_tex: 2,
            first_page: 10,
            page_slots: 40,
            ..Default::default()
        };
        c.private.armed = true;
        c.shelf.layers = vec![5, 6];
        c.shelf.high = 2;
        c.give_page(11);
        c.give_page(12);
        let t = Arc::new(Ticket::default());
        c.private.ticket.replace(Arc::downgrade(&t));
        t.holes.set((HashSet::from([6]), HashSet::from([11]))).unwrap();
        t.seal(Claim {
            vertices: 0,
            layers: 2,
            pages: 10,
        })
        .unwrap();
        assert_eq!(c.take_layer(), Some(5));
        assert_eq!(c.old_page(false), Some(12));
        drop(t);
        assert_eq!(c.take_layer(), Some(6));
        assert_eq!(c.old_page(false), Some(11));
    }
    #[test]
    fn full_banks_decline_before_publication() {
        assert_eq!(layer_start(12, 11, 2), None);
        assert_eq!(layer_start(12, 10, 2), Some(10));
        assert_eq!(page_number(10, 32, 23), None);
        assert_eq!(page_number(10, 32, 22), Some(32));
        let mut joints = vec![(0, 2), (4, 7)];
        assert_eq!(gap(&mut joints, 0, 7, 2), Some(2));
        assert_eq!(gap(&mut joints, 0, 7, 1), None);
        assert_eq!(gap(&mut joints, 0, 7, usize::MAX), None);
    }
}
