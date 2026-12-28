//! A returning actor may own the very same geometry under a new texture
//! epoch. Cache only the pre-material stream. No descriptors, allocations,
//! poses, instance transforms or page visibility decisions survive here.
use super::{Chart, Face, Live, Plan, Run, TintRun, Vertex, Window};
use super::super::MobyClass;
use rac_formats::mobies::Skin;
use std::collections::VecDeque;
use std::sync::{Arc, Weak};

const LIMIT: usize = 40 << 20;
const EACH: usize = 12 << 20;

#[derive(Default)]
pub(in crate::viewer::studio::winner::crowd) struct Templates {
    items: VecDeque<Item>,
    bytes: usize,
}

#[derive(PartialEq)]
struct Key {
    id: u64,
    count: Option<usize>,
    tint: Option<u32>,
    chart: (u32, u32, bool, bool, bool),
    colour_start: usize,
}

struct Item {
    key: Key,
    class: Weak<MobyClass>,
    positions: Vec<[f32;3]>,
    normals: Vec<[f32;3]>,
    uvs: Vec<[f32;2]>,
    skin: Vec<Skin>,
    faces: Vec<Face>,
    plan: Plan,
    bytes: usize,
}

fn floats<const N: usize>(a:&[[f32;N]], b:&[[f32;N]]) -> bool {
    bytemuck::cast_slice::<f32,u8>(a.as_flattened()) == bytemuck::cast_slice::<f32,u8>(b.as_flattened())
}

impl Item {
    fn same(&self, class:&Arc<MobyClass>) -> bool {
        // A Weak keeps the allocation identity unique even after eviction.
        if self.class.as_ptr()==Arc::as_ptr(class) { return true; }
        let m=&class.mesh;
        m.faces==self.faces && floats(&self.positions,&m.positions)
            && floats(&self.normals,&m.normals) && floats(&self.uvs,&m.uvs)
            && self.skin.len()==class.skin.len()
            && self.skin.iter().zip(&class.skin).all(|(a,b)|a.joints==b.joints
                && a.weights.map(f32::to_bits)==b.weights.map(f32::to_bits))
    }
}

impl Templates {
    pub(in crate::viewer::studio::winner::crowd) fn plan(&mut self, a:&Live<'_>, chart:Chart,
        typed:bool, wet:Option<&Window>) -> Option<Plan> {
        let c=a.class;
        let m=&c.mesh;
        if !typed || a.costume_crc!=0 || wet.is_some() || m.positions.len()<8192
            || crate::devtune::f32("cast_layout",0.)<=0.5 {
            return Plan::build(a,chart,typed,wet);
        }
        let key=Key { id:a.id, count:a.pose.map(|p|p.len()), tint:a.tint,
            chart:(chart.base,chart.bias.to_bits(),chart.figure,chart.equipment,chart.on_page),
            colour_start:c.colour_start };
        let lookup=crate::viewer::profile::span("cast_layout_read");
        if let Some(i)=self.items.iter().rposition(|s|s.key==key && s.same(c)) {
            let item=self.items.remove(i).unwrap();
            let _span=crate::viewer::profile::span("cast_layout_hit");
            let plan=item.plan.clone();
            self.items.push_back(item);
            return Some(plan);
        }
        drop(lookup);
        let plan=Plan::build(a,chart,typed,wet)?;
        let bytes=m.positions.len()*32+c.skin.len()*size_of::<Skin>()+m.faces.len()*size_of::<Face>()
            +plan.runs.len()*size_of::<Run>()+plan.vertices.len()*size_of::<Vertex>()
            +plan.indices.len()*size_of::<u32>()+plan.patches.len()*size_of::<TintRun>();
        if bytes<=EACH {
            let _span=crate::viewer::profile::span("cast_layout_save");
            while self.bytes+bytes>LIMIT {
                self.bytes-=self.items.pop_front().unwrap().bytes;
            }
            self.items.push_back(Item {key, class:Arc::downgrade(c), positions:m.positions.clone(),
                normals:m.normals.clone(), uvs:m.uvs.clone(), skin:c.skin.clone(), faces:m.faces.clone(),
                plan:plan.clone(),bytes});
            self.bytes+=bytes;
        }
        Some(plan)
    }
}
