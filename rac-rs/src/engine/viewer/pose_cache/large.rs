//! A large costume used to keep one worker busy after the other poses
//! finished. Split only the independent vertex dimension. Indexed unzip
//! preserves order and the terminal metal batch has its own evaluator.
// Large local poses use one transposed palette for both the positions and
// normals. Keep the original accumulation order, signed VU truncation and
// singular-normal fallback. The general evaluator remains available for A/B.
#[cfg(target_arch="x86_64")]
mod packed;
#[cfg(all(target_arch="x86_64", not(target_feature="avx")))]
pub(super) mod fast;
use super::{MobyClass, Posed};
use rac_formats::anim;
use rayon::prelude::*;

pub(super) const SPLIT_MIN: usize = 32768;

pub(super) fn len(c: &MobyClass) -> usize {
    c.skin.len().min(c.normals.len()).min(c.mesh.positions.len())
}

pub(super) fn fits(spare: &Posed, len: usize) -> bool {
    spare.0.len() == len && spare.1.len() == len
}

pub(super) fn skin(c: &MobyClass, mats: &[[f32; 12]], mut spare: Option<Posed>,
    form: Option<&super::lean::Form>, serial_parts: bool) -> Posed {
    let len = len(c);
    if let Some(f) = form && let Some((mut pos, mut normals)) = spare.take_if(|s| fits(s, len)) {
        let _span=crate::viewer::profile::span("pose_lean");
        for (&i, (p, n)) in f.extra.at.iter().zip(f.extra.bend(mats, c.scale / 1024., serial_parts)) {
            pos[i] = p;
            normals[i] = n;
        }
        return (pos,normals);
    }
    if len < SPLIT_MIN || crate::devtune::f32("pose_split",1.)<0.5 {
        return anim::skin_all(c,mats);
    }
    let _span=crate::viewer::profile::span("pose_large");
    let unit=c.scale/1024.;
    let (mut pos,mut normals)=spare.unwrap_or_else(||(Vec::with_capacity(len),Vec::with_capacity(len)));
    #[cfg(target_arch="x86_64")]
    let columns = (crate::devtune::f32("pose_columns",1.)>0.5).then(||packed::palette(mats));
    c.mesh.positions.par_iter().zip(c.normals.par_iter()).zip(c.skin.par_iter())
        .with_min_len(4096)
        .map(|((p,n),s)|{
            #[cfg(target_arch="x86_64")]
            if let Some(cols)=&columns {
                return packed::vertex(p,n,s,cols,unit);
            }
            anim::skin_vertex(p,n,s,mats,unit)
        })
        .unzip_into_vecs(&mut pos,&mut normals);
    if !c.metal.is_empty() {
        let (p,n)=anim::skin_metal(c,mats);
        pos.extend(p);
        normals.extend(n);
    }
    (pos,normals)
}
