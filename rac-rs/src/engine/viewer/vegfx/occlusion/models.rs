//! Only the single-sub, untextured models follow the two position formulas.
use super::super::{ModelCpu, VegVertex, KIND_LEAF, KIND_BLADE};

pub(in crate::viewer::vegfx) struct Models(pub(super) Vec<Option<Shape>>);
pub(super) struct Shape {
    pub index: [u32;2],
    pub coeff: [[u32;4];2],
}

impl Models {
    pub(in crate::viewer::vegfx) fn new(verts:&[VegVertex], ids:&[u32], models:&[ModelCpu]) -> Option<Self> {
        let shapes: Vec<_> = models.iter().map(|m| shape(verts,ids,m)).collect();
        shapes.iter().any(Option::is_some).then_some(Self(shapes))
    }
}

fn shape(v:&[VegVertex], ids:&[u32], model:&ModelCpu) -> Option<Shape> {
    let &[(None, start, count)] = model.subs.as_slice() else { return None };
    let leaf = model.kind == KIND_LEAF;
    if !(leaf || model.kind == KIND_BLADE) || count == 0 || count%3 != 0 { return None; }
    let mut a = [0f32;4];
    let mut b = [0f32;4];
    for &id in ids.get(start as usize..start.checked_add(count)? as usize)? {
        let p = v.get(id as usize)?;
        if !bytemuck::cast_slice::<VegVertex,f32>(std::slice::from_ref(p)).iter().all(|c| c.abs() <= 32.) { return None; }
        let [x,y,z] = p.pos;
        let xy = (x*x+y*y).sqrt();
        if leaf {
            b[1] = b[1].max((xy*xy+z*z).sqrt());
            b[2] = b[2].max(p.col[3].abs());
            b[3] = 1.;
        } else {
            if !(0. ..=2.).contains(&z) { return None; }
            a[0] = a[0].max((p.root[0].powi(2)+p.root[1].powi(2)).sqrt());
            a[1] = a[1].max(xy);
            a[2] = a[2].max((p.side[0].powi(2)+p.side[1].powi(2)).sqrt()*p.uv[0].abs());
            a[3] = a[3].max(z);
            b[0] = b[0].max(p.uv[1].powi(2));
        }
    }
    Some(Shape {index:[start,count],coeff:[a.map(f32::to_bits),b.map(f32::to_bits)]})
}
