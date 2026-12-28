//! Cold packs: prepare pure per-corner data in the existing render pool.
//! Face order still determines pages, IDs, split materials and liquid state.
//! Cache hits: wait for a successful placement before producing the slot copy.
use super::{Arc, Crowd, EXTRA_V, Live, Picture, backend, colour, decode, known::{Bind, Chart}, liquid, residency};
use rayon::prelude::*;
use super::{known::{Cache, Stored}, resident::Resident};

pub(super) enum Source {
    Owned(Bind<Resident>),
    Cached(Arc<Stored>, Option<u32>, Vec<[f32; 16]>),
}

impl Source {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Owned(b) => b.vertices.len(),
            Self::Cached(b, _, _) => b.bind.vertices.len(),
        }
    }

    pub(super) fn place(self, start: u32, first: usize, tint: Option<u32>, spare: Option<&mut super::Entry>, cache: &mut Cache) -> Bind<Resident> {
        let (stream, old, mut vertices) = match self {
            Self::Owned(mut bind) => {
                for index in &mut bind.indices { *index += start; }
                if first != 0 { residency::rebase(&mut bind.vertices, 0, first); }
                return bind;
            }
            Self::Cached(bind, old, scratch) => (bind, old, scratch),
        };
        let share = stream.bind.vertices.len() >= 4096 && old == tint
            && crate::devtune::f32("cast_place", 0.) > 0.5;
        let stream = if share { cache.anchor(stream, first) } else { stream };
        let saved = &stream.bind;
        let base = stream.first;
        let shared = share && first == base && matches!(&saved.vertices, Resident::Shared(_));
        // Apply the original rebase while the copy is hot. No changes to
        // immutable cached vertices, including motion and coat weights.
        let copy = |v: &[f32; 16]| {
            let mut out = *v;
            residency::rebase(std::slice::from_mut(&mut out), base, first);
            out
        };
        // The entire placement has already succeeded. An old slot may
        // supply storage, never data. Keep allocation sizes tightly bounded.
        let fits = |cap: usize, n: usize| cap >= n && cap - n <= n / 8;
        let n = saved.vertices.len();
        if !fits(vertices.capacity(), n) { vertices = Vec::new(); }
        let mut indices = Vec::new();
        if let Some(e) = spare {
            if !shared && vertices.capacity() == 0 && fits(e.bind.capacity(), n)
                && let Some(storage) = e.bind.take_unique()
            {
                vertices = storage;
            }
            if fits(e.indices.capacity(), saved.indices.len()) {
                indices = std::mem::take(&mut e.indices);
            }
        }
        let vertices = if shared {
            saved.vertices.clone()
        } else {
            if parallel(n) {
                saved.vertices.par_iter().with_min_len(8192).map(copy).collect_into_vec(&mut vertices);
            } else {
                vertices.clear();
                vertices.extend(saved.vertices.iter().map(copy));
            }
            if old != tint {
                let value = colour(tint);
                for run in &saved.patches {
                    for v in &mut vertices[run.offset as usize..(run.offset + run.len) as usize] {
                        v[7] = value;
                    }
                }
            }
            Resident::Owned(vertices)
        };
        indices.clear();
        indices.extend(saved.indices.iter().map(|&i| i + start));
        Bind {
            vertices, indices, patches: saved.patches.clone(), hair: saved.hair.clone(),
            used: saved.used.clone(), worn: saved.worn.clone(), wet: saved.wet.clone(),
            split: saved.split.clone(), asked: saved.asked.clone(),
        }
    }
}

fn parallel(n: usize) -> bool {
    n >= 16384 && crate::viewer::bgpool::local_frame_threads() >= 2
}

// Store the decoded tag in the page word until the first face asks for
// that corner. A bad or even unused outlier falls back to original ordered
// validation. No rejection, page request or cache update happens here.
pub(super) fn prepare(a: &Live<'_>, chart: Chart) -> Option<Vec<[f32; 16]>> {
    let mesh = &a.class.mesh;
    let n = mesh.positions.len();
    if !parallel(n) || n > EXTRA_V || n > mesh.faces.len().saturating_mul(3) { return None; }
    let count = a.pose.map_or(1, |p| p.len());
    let suit = a.costume_crc != 0;
    let _span = crate::viewer::profile::span("cast_prepare");
    let invalid = std::sync::atomic::AtomicBool::new(false);
    let mut out = Vec::with_capacity(n);
    (0..n).into_par_iter().with_min_len(4096).map(|i| {
        let mut v = [0f32; 16];
        v[..3].copy_from_slice(&mesh.positions[i]);
        v[4..7].copy_from_slice(&mesh.normals[i]);
        v[8..10].copy_from_slice(&mesh.uvs[i]);
        if suit || chart.figure {
            let Ok((tag, u)) = decode(mesh.uvs[i], suit) else {
                invalid.store(true, std::sync::atomic::Ordering::Relaxed);
                return v;
            };
            v[3] = tag as f32;
            v[8] = u;
        } else {
            v[8] -= chart.bias;
        }
        if !v[..10].iter().all(|n| n.is_finite()) || (!chart.figure && v[8].abs() > 45.)
            || !(v[9] * 2.).is_finite() || Crowd::weights(a, i, count, &mut v).is_err()
        {
            invalid.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        v
    }).collect_into_vec(&mut out);
    if invalid.into_inner() { return None; }
    Some(out)
}

// Original ordered path, including picture UVs, rigid ice and all unusual inputs.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn vertex(
    a: &Live<'_>, chart: Chart, picture: Option<Picture>, floe: bool,
    wet: &mut Option<liquid::Window>, tail: bool, i: usize, page: u32, key: u32, style: u32,
) -> Result<[f32; 16], &'static str> {
    let Chart { figure, bias, .. } = chart;
    let suit = a.costume_crc != 0;
    let mesh = &a.class.mesh;
    let count = a.pose.map_or(1, |p| p.len());
    let mut v=[0f32;16];
    v[..3].copy_from_slice(&mesh.positions[i]);v[3]=page as f32;
    v[4..7].copy_from_slice(&mesh.normals[i]);v[8..10].copy_from_slice(&mesh.uvs[i]);
    if style==48 {
        v[7]=picture.and_then(|p|p.pack(mesh.uvs[i])).ok_or("picture UV")?;
    }else if floe {
        // Rigid models need a chart that moves with their pose. Keep
        // these packed coordinates away from the legacy gear code.
        let [x,y,z]=mesh.positions[i];
        if x.abs()>=12. || y.abs()>=12. || z.abs()>=6. {return Err("ice outside chart");}
        v[8]=x/24.+0.5;
        v[9]=y/24.+0.5;
        let [lo,hi]=(((z/12.+0.5)*65535.).round() as u16).to_le_bytes();
        v[7]=backend::actor_tint([lo,hi,128]);
    }else if let Some(w)=wet.as_mut().filter(|_|style==crate::viewer::studio::body_page::LIQUID) {v[7]=w.corner(a,i,page,key);}
    else if tail {v[7]=colour(a.tint);}
    if suit || figure {
        let (tag,u)=decode(mesh.uvs[i],suit)?;
        if tag!=style && !crate::viewer::studio::body_page::tagged(style) {return Err("mixed costume triangle");}
        v[8]=u;
    }else{v[8]-=bias;}
    if crate::viewer::studio::body_page::tagged(style) {v[9]*=2.;} // [P85 BODY-MAT] a layer of its own holds the whole page
    // Figure coordinates were checked by decode against the material atlas.
    if !v[..10].iter().all(|n|n.is_finite()) || (!figure && v[8].abs()>45.){return Err("nonfinite vertex or UV");}
    Crowd::weights(a,i,count,&mut v)?;
    Ok(v)
}
