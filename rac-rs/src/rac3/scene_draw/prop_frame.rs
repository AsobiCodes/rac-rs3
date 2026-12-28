//! Render-thread scratch for R&C3. Allocate a slot once per visible record and use it
//! consistently for the model, per-instance materials, split view and late shadow pass.
use super::*;
use rac_engine::viewer::pose_cache::{Job, PoseSkins, SlotTokens};
use rac_engine::viewer::studio::trace::Trace;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Frame {
    pub props: Vec<Prop>,
    pub centres: Vec<[f32; 3]>,
    pub radii: Vec<Option<f32>>,
    pub fx_posed: HashMap<usize, Arc<Posed>>,
    pub tokens: SlotTokens,
    used: HashMap<u32, usize>,
    placed: Vec<(u32, usize)>,
    jobs: Vec<Job>,
    stretches: Vec<(usize, Arc<Posed>)>,
    /// Shells of the tram door with their glass moved (door_pane.rs): the ribs stay in the solid packet, so not in `stretches`.
    panes: Vec<(usize, Arc<Posed>)>,
    late: Vec<usize>,
    bent: crate::prop_stretch::Kept,
}

// Keep the window's Rc-backed Props and Frame out of the worker closure.
// The slot and scale are resolved before any append, in the same order
// that controls the live ray admission budget.
pub(super) struct TraceRows<'a> {
    order: Vec<(usize, &'a MobyRec, f32)>,
    decoded: &'a HashMap<u32, Arc<MobyClass>>,
    skins: &'a PoseSkins,
    cast: &'a rac_engine::viewer::studio::Casting,
    posed: &'a HashMap<usize, Arc<Posed>>,
}

// Props contain Rc and belong to the window thread. Only Send data goes in PROPS.
thread_local! {
    static SPARE: RefCell<Frame> = RefCell::new(Frame::default());
}

pub(super) fn clear() {
    SPARE.with_borrow_mut(|f| *f = Frame::default());
    crate::smooth::invalidate_plan();
}

impl Frame {
    pub fn take(pool: &mut Props, list: &[MobyRec], clock:f64) -> Self {
        let mut f = SPARE.with_borrow_mut(std::mem::take);
        let n = pool.slots.len();
        let cap = rac_engine::devtune::f32("portrait_cap", 0.) > 0.5;
        f.props.clear();
        f.props.extend(pool.slots.iter().copied().map(hidden));
        f.centres.clear();
        f.centres.resize(n, [0.0; 3]);
        f.radii.clear();
        f.radii.resize(n, None);
        f.placed.clear();
        f.used.clear();
        // Keep the thread-local vectors in the engine, where the split draw reads them again.
        rac_engine::viewer::PROP_TINT_ENDS.with_borrow_mut(|v| {
            v.clear();
            v.resize(n, u32::MAX);
        });
        rac_engine::viewer::PROP_TINTS.with_borrow_mut(|tints| {
            tints.clear();
            tints.resize(n, None);
            rac_engine::viewer::PROP_METAL.with_borrow_mut(|metals| {
                metals.clear();
                metals.resize(n, None);
                for m in list {
                    let (Some(slots), Some(c)) = (pool.by_class.get(&m.class), pool.decoded.get(&m.class)) else { continue };
                    let k = f.used.entry(m.class).or_default();
                    let Some(&si) = slots.get(*k) else { continue };
                    *k += 1;
                    // [P88 HELMET] The slot stays hidden.
                    if cap && crate::visor::is(m.class) { continue }
                    if (cap || pool.wardrobe.look() == Some(4)) && pool.p9_identity.get(&m.class) == Some(&crate::studio::HELMET) { continue }
                    f.placed.push((m.addr, si));
                    f.props[si] = placed(m, c);
                    tints[si] = class_tint(m.tint, c);
                    metals[si] = m.metal;
                    let stretch = if c.joints == 0 && m.pose.is_none() { crate::prop_stretch::factors(m.rows) } else { None };
                    (f.centres[si], f.radii[si]) = sphere(m, c, stretch);
                    if let Some(p) = m.pose.as_ref().filter(|_| !c.skin.is_empty()) {
                        let pose = pool.wardrobe.pose(m.class, clock, m.pos, m.rows, p);
                        f.jobs.push((si, c.clone(), pose));
                    } else if let Some(s) = stretch {
                        f.stretches.push((si, f.bent.pose(m.addr, c, s)));
                    } else if let Some(p) = crate::door_pane::pose(m, c, f.props[si].scale) {
                        f.panes.push((si, Arc::new(p)));
                    }
                }
            });
        });
        f.bent.tell();
        f
    }

    pub fn send_pose(&self,g:&mut Gpu,pool:&Props,list:&[MobyRec],eye:Option<[f32;3]>,new_bodies:bool){
        // The largest solid body gives a film its light (a ship in space).
        g.film_body = self.placed.iter().filter(|_| g.fog_film).filter_map(|&(record, slot)| {
            let m = list.iter().find(|m| m.addr == record).filter(|m| m.alpha == 128 && !m.additive)?;
            Some((self.radii[slot]?, m.light))
        }).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, light)| light);
        if !g.begin_winner_cast(){return;}
        if new_bodies {
            g.prepare_cast_pages(self.placed.iter().filter_map(|&(_, slot)| {
                let id = self.props[slot].class_id;
                let class = pool.decoded.get(&id)?;
                if pool.jobs.installed(slot, class) { return None }
                Some((slot, class, *pool.p9_identity.get(&id)?))
            }), &pool.tex);
        }
        // Preserve the record order within each group. Prioritise the
        // local wardrobe and detailed equipment before scenery can fill
        // the live page bank. Blended entries stay in their original order.
        // RAC_TUNE view_cull: bodies out of the picture come last. The new draw has a fixed number of joint rows: they must not take the
        // place of one that is seen (save 0047: up to 278 bodies found none).
        let aside:Vec<bool>=if rac_engine::view_cull::on() {
            self.placed.iter().map(|&(_,s)|rac_engine::view_cull::aside(self.centres[s].map(|x|x/1024.),self.radii[s].unwrap_or(0.)/1024.)).collect()
        } else {Vec::new()};
        // What stands right before the eye comes first as well: with a full pool the bodies that came in last (the figures of a film) lost their
        // place and were drawn by the old draw. In a film a long lens brings them nearer.
        let eye=eye.filter(|_|rac_engine::devtune::f32("cast_near",1.)>0.5);
        let lens=if g.fog_film {rac_engine::view_cull::zoom()} else {1.};
        let close=|slot:usize|eye.is_some_and(|e|{
            let c=self.centres[slot];
            let d=(0..3).map(|k|(c[k]/1024.-e[k]).powi(2)).sum::<f32>().sqrt()-self.radii[slot].unwrap_or(0.)/1024.;
            d<8.*lens
        });
        for (priority,out) in [(true,false),(false,false),(true,true),(false,true)] {
        if out && !aside.contains(&true) {break;}
        let mut records=list.iter();
        for (at,&(record,slot)) in self.placed.iter().enumerate() {
            let prop=&self.props[slot];
            let Some(m)=records.find(|m|m.addr==record && m.class==prop.class_id) else {break};
            if m.alpha==0 || aside.get(at).copied().unwrap_or(false)!=out {continue;}
            let Some(class)=pool.decoded.get(&m.class) else{continue};
            let costume_crc=pool.wardrobe.fingerprint(m.class);
            let principal=m.alpha==128 && !m.additive && (costume_crc!=0 || close(slot) || pool.p9_identity.get(&m.class)==Some(&crate::studio::HELMET) ||
                class.mesh.uvs.first().is_some_and(|uv|(1034.0..1069.0).contains(&uv[0]) && (-45.0.. -9.0).contains(&uv[1])
                    || uv[0]<1100. && rac_engine::viewer::studio::body_page::on_page(*uv))); // [P85 BODY-MAT] a weapon with a companion page goes first as well
            if priority!=principal {continue;}
            let Some(&id)=pool.p9_identity.get(&m.class) else {continue};
            let stretched=self.stretches.iter().any(|(s,_)|*s==slot);
            let warp=if stretched && crate::prop_stretch::live() {crate::prop_stretch::factors(m.rows)}else{None};
            let pose=self.jobs.iter().find(|j|j.0==slot).map(|j|j.2.as_slice()).or_else(||m.pose.as_deref().map(Vec::as_slice));
            g.winner_pose(rac_engine::viewer::studio::snapshot::Live{
                detailed:crate::studio::alias(m.class)==m.class, // [P88 HELMET]
                class,class_id:m.class,textures:&pool.tex,alpha:m.alpha,additive:m.additive,
                slot,record,id,raw_tint:m.tint,
                // Wardrobe::wear replaces the whole mesh and sets colour_start to n.
                // Match class_tint, including its empty-tail test, before packing skin word 7.
                tint:class_tint(m.tint,class).and(m.tint).map(|x|x&0xffffff),stretched:stretched && warp.is_none(),warp,part:crate::moby_parts::split(m.class).1.map_or(0,|part|part+1),
                costume_crc,origin:m.pos,axes:m.rows,scale:prop.scale,pose,
            });
        }
        }
    }

    pub fn capture_palettes(&self,shot:&rac_engine::viewer::studio::snapshot::Snapshot)->std::io::Result<()> {
        for (slot,_,pose) in &self.jobs {shot.palette(*slot,pose)?;}
        Ok(())
    }
    pub fn capture(&self,mut shot:rac_engine::viewer::studio::snapshot::Snapshot,
        g:&Gpu,pool:&Props,list:&[MobyRec])->std::io::Result<()> {
        let mut records=list.iter();
        for &(addr,slot) in &self.placed {
            let prop=&self.props[slot];
            let Some(m)=records.find(|m|m.addr==addr && m.class==prop.class_id) else {break};
            let Some(mesh)=pool.meshes.get(&m.class) else {continue};
            shot.instance(rac_engine::viewer::studio::snapshot::Instance{
                slot,record:addr,class:m.class,source:pool.p9_identity.get(&m.class).copied().unwrap_or(0),part:crate::moby_parts::split(m.class).1,mesh,
                posed:self.fx_posed.get(&slot).map(Arc::as_ref),axes:m.rows,origin:m.pos,
                scale:prop.scale,alpha:m.alpha,additive:m.additive,tint:m.tint,
            })?;
        }
        shot.finish(g)
    }

    pub fn skin_scene(&mut self, cache: &mut PoseSkins, trace: Option<&mut Trace>) -> bool {
        let cleared = cache.fill_for_scene(self.jobs.drain(..), &mut self.fx_posed, &mut self.tokens, trace);
        for (i, pose) in self.stretches.drain(..).chain(self.panes.drain(..)) {
            self.tokens.invalidate(i);
            self.fx_posed.insert(i, pose);
        }
        cleared
    }

    pub fn trace_rows<'a>(&'a self, g: &mut Gpu, pool: &'a Props, list: &'a [MobyRec],
        eye: Option<[f32; 3]>, cleared: bool) -> Option<TraceRows<'a>> {
        if !rac_engine::viewer::studio::active(g.level) {return None}
        let anchor = g.studio_anchor;
        let eye = eye.filter(|_| rac_engine::view_cull::on());
        let trace=g.studio_dynamic()?;
        if !cleared {let _s=rac_engine::viewer::profile::span("tr_clear"); trace.clear();}
        let roles=trace.profile_roles();
        let body=roles.then(||list.iter().filter(|m|m.class==m.hdr && m.pose.as_ref().is_some_and(|p|p.len()==111))
            .map(|m|m.addr).min()).flatten();
        let mut order=Vec::with_capacity(self.placed.len());
        let mut more=Vec::new();
        let mut rows=list.iter();
        for &(addr,si) in &self.placed {
            let prop=&self.props[si];
            let Some(m)=rows.find(|m|m.addr==addr && m.class==prop.class_id) else {break};
            if roles {
                let role=if body==Some(addr){1}else if m.hdr==0x19_1ed0 {2}else{0};
                trace.classify_slot(si,role);
            }
            if m.additive || m.alpha<96 || crate::visor::is(m.class) {continue}
            let d2=(0..3).map(|k|(m.pos[k]-anchor[k]).powi(2)).sum::<f32>();
            // RAC_TUNE view_cull: round our own eye too, and what is large in the picture further out.
            if d2<=64.*64. {order.push((d2,si,m));continue}
            let Some(e)=eye else {continue};
            let d=(0..3).map(|k|(m.pos[k]-e[k]).powi(2)).sum::<f32>().sqrt();
            let size=2.*self.radii[si].unwrap_or(0.)/1024.*rac_engine::viewer::fardraw::FOCAL/d.max(0.1);
            if (d<=64. && size>=24.) || (d<=300. && size>=120.) {more.push((size,si,m));}
        }
        order.sort_unstable_by(|a,b|a.0.total_cmp(&b.0));
        // The largest in the picture first, until their corners are used up: they are handed over anew in every picture.
        more.sort_unstable_by(|a,b|b.0.total_cmp(&a.0));
        let mut room=if more.is_empty() {0.} else {rac_engine::devtune::f32("view_cull_rays",8_000.)};
        order.extend(more.into_iter().filter(|(_,_,m)|{
            let n=pool.cast.corners(m.class).or_else(||pool.decoded.get(&m.class).map(|c|c.mesh.positions.len())).unwrap_or(0) as f32;
            let fits=n<=room;
            if fits {room-=n;}
            fits
        }));
        if order.is_empty() { return None; }
        let order = order.into_iter().map(|(_, si, m)| (si, m, self.props[si].scale)).collect();
        Some(TraceRows { order, decoded: &pool.decoded, skins: &pool.skins,
            cast: &pool.cast, posed: &self.fx_posed })
    }
}

impl TraceRows<'_> {
    pub(super) fn append(self, trace: &mut Trace, beside: bool) {
        for (si, m, scale) in self.order {
            let Some(c)=self.decoded.get(&m.class) else {continue};
            let points=self.posed.get(&si).map_or(&c.mesh.positions, |pose|&pose.0);
            if let Some((form,corners))=self.skins.shell_owned(si) {
                let _s=(!beside).then(|| rac_engine::viewer::profile::span("tr_shell"));
                trace.add_shell_owned(corners,form,m.pos,m.rows,scale);
                continue;
            }
            let _s=(!beside).then(|| rac_engine::viewer::profile::span("tr_body"));
            // ray_shell can start a builder. Its entire path stays serial.
            if !beside && let Some(f)=rac_engine::viewer::pose_cache::rays::form(c,scale).filter(|f|f.corners<=points.len()) {
                trace.sampled_owned(points,&f,m.pos,m.rows,scale);
                continue;
            }
            if !self.cast.trace(trace,m.class,points,m.pos,m.rows,scale){
                trace.add_class(points,c,m.pos,m.rows,scale);
            }
        }
    }
}

impl Frame {
    pub fn late(&mut self, addrs: &[u32]) -> &[usize] {
        self.late.clear();
        if !addrs.is_empty() {
            self.late.extend(self.placed.iter().filter_map(|(a, i)| addrs.contains(a).then_some(*i)));
        }
        &self.late
    }

    pub fn recycle(mut self) {
        self.fx_posed.clear();
        self.props.clear();
        SPARE.with_borrow_mut(|s| *s = self);
    }
}

