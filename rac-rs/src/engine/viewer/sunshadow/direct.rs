//! A complete posed slot never uses its rest position or normal. Its
//! indexed vertices are already stored as slot.start + local index.
//! Give the existing sh_place exactly the same (slot, local index) pair
//! through draw arguments and avoid fetching either vertex stream.
use super::{Scene, Draw, Src};
use crate::viewer::bindless;

pub(super) fn available(d: &wgpu::Device) -> bool {
    crate::devtune::f32("shadow_pose",0.) > 0.5
        && std::env::var_os("RAC_WGSL_DIR").is_none()
        && d.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE)
}

pub(super) const VERTEX: &str = r#"
@vertex fn vs_sh_posed(@builtin(instance_index) slot:u32, @builtin(vertex_index) local:u32) -> @builtin(position) vec4f {
    return sh_place(vec3f(0.), vec3f(0.), vec2u(slot,local));
}
"#;

#[derive(Default)]
pub(super) struct Direct {
    pub active: bool,
    pub fetch: Option<super::fetch::Limits>,
    pub grid: Option<super::casters::Limits>,
    pub layer: usize,
    pub plans: [super::casters::Plan; 2],
    actors: Vec<[u32; 5]>,
    rows: Vec<[u32; 5]>,
}

impl Direct {
    pub(super) fn slot(&mut self, scene:&Scene, slot:usize, runs:&[(u32,u32,u32)],
        solid:&dyn Fn(&Draw)->bool, remaining:&mut Vec<(u32,u32,u32)>) -> bool {
        let Some(range)=scene.props_ranges.get(slot) else {return false;};
        let Some(inst)=scene.props_inst.get(slot) else {return false;};
        let Ok(start)=i32::try_from(range.start) else {return false;};
        if range.is_empty() || range.len()>inst.k[3] as usize
            || range.end>i32::MAX as usize || slot>u32::MAX as usize
            || scene.clip_masked.iter().any(|&(s,_)| s as usize==slot) {return false;}
        let (rows, base) = if let Some(limits) = self.fetch {
            let Some((actor, base)) = limits.draw(inst, slot, start, range.len()) else { return false; };
            (if actor { &mut self.actors } else { &mut self.rows }, base)
        } else {
            (&mut self.rows, -start)
        };
        for &(i,first,count) in runs {
            if count==0 {continue;}
            let Some(d)=scene.props.draws.get(i as usize) else {continue;};
            if !solid(d) {continue;}
            let ti=(bindless::first_instance(d)&0xffff) as usize;
            if ti!=d.texture || ti>=bindless::TEX_CAP as usize || count%3!=0 ||
                first<d.start || first.saturating_add(count)>d.start.saturating_add(d.count)
                || super::opaque::minimum(scene, d, ti)!=Some(255) {
                remaining.push((i,first,count));
                continue;
            }
            if let Some(limits) = self.grid {
                if !limits.accepts(slot,inst,range.len(),first,count)
                    || !self.plans[self.layer-2].add(slot as u32,start as u32,range.len() as u32,first,count) {
                    remaining.push((i,first,count));
                }
            } else {
                rows.push([count,1,first,base as u32,slot as u32]);
            }
        }
        true
    }

    pub(super) fn drain(&mut self, k:usize, args:&mut Vec<[u32;5]>, runs:&mut Vec<(usize,Src,u64,u32)>) {
        let kind = if self.fetch.is_some() { Src::PropStream } else { Src::Posed };
        Self::emit(&mut self.actors, Src::ActorStream, k, args, runs);
        Self::emit(&mut self.rows, kind, k, args, runs);
    }

    fn emit(rows:&mut Vec<[u32;5]>, kind:Src, k:usize, args:&mut Vec<[u32;5]>, runs:&mut Vec<(usize,Src,u64,u32)>) {
        if rows.is_empty() {return;}
        let first = args.len();
        // Stream draws arrive grouped by slot. Keep placement local and
        // merge adjacent runs there. Different slots cannot merge.
        if kind == Src::Posed { rows.sort_unstable_by_key(|row| row[2]); }
        for row in rows.drain(..) {
            if args.len() > first && let Some(a) = args.last_mut()
                && a[3..] == row[3..] && a[2].checked_add(a[0]) == Some(row[2])
                && let Some(n) = a[0].checked_add(row[0]) {
                a[0] = n;
            } else {
                args.push(row);
            }
        }
        runs.push((k,kind,first as u64*20,(args.len()-first) as u32));
    }
}
