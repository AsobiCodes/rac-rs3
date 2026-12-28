//! Keep preloaded points in the arrays that the live mesh consumes.
//! Each vertex still owns one position, one normal, unlabelled UV and skin.
//! Never cache the current material, the class label or the second normal.
use super::{Arc, Face, MobyClass, Point, Skin, fast};
use rac_formats::mesh::Mesh;

pub(super) fn enabled() -> bool { crate::devtune::f32("form_prime", 0.) > 0.5 }
pub(super) fn parallel() -> bool { enabled() && crate::viewer::bgpool::local_frame_threads() >= 2 }

#[derive(Clone)]
pub(super) struct Buffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    skin: Vec<Skin>,
}

impl Buffers {
    pub(super) fn len(&self) -> usize { self.positions.len() }

    pub(super) fn bytes(&self) -> usize {
        // Retain the shelf's byte cap including the additional shared header.
        size_of::<Self>() + 2 * size_of::<usize>() + size_of::<Arc<Self>>()
            + (self.positions.capacity() + self.normals.capacity()) * size_of::<[f32; 3]>()
            + self.uvs.capacity() * size_of::<[f32; 2]>()
            + self.skin.capacity() * size_of::<Skin>()
    }

    pub(super) fn rigid(&self) -> bool {
        self.skin.iter().all(|s| s.joints == [0; 3] && s.weights == [1., 0., 0.])
    }

    // Only the existing background readers and small synchronous forms
    // use this serial loop. Large foreground misses keep parallel parsing.
    pub(super) fn parse(c: &MobyClass, data: &[u8], n: usize, bound: f32, figure: bool)
        -> Option<(Self, Vec<Face>, f32)>
    {
        let (verts, faces) = data.split_at(n * 48);
        let mut out = Self {
            positions: Vec::with_capacity(n),
            normals: Vec::with_capacity(n),
            uvs: Vec::with_capacity(n),
            skin: Vec::with_capacity(n),
        };
        let joints = c.joints.max(1);
        for bytes in verts.as_chunks::<48>().0 {
            let v = fast::point(bytes, bound, joints, figure)?;
            out.positions.push(v.p);
            out.normals.push(v.n);
            out.uvs.push(v.uv);
            out.skin.push(v.s);
        }
        let (tri, kept) = fast::triangles(c, faces, n, |v| out.uvs[v])?;
        Some((out, tri, kept))
    }

    pub(super) fn install(ready: Arc<Self>, c: &mut MobyClass, label: f32) {
        let _span = crate::viewer::profile::span("form_staged");
        // On repeated use the shelf retains an unlabelled copy.
        let mut data = Arc::unwrap_or_clone(ready);
        for uv in &mut data.uvs { uv[0] = label + uv[0]; }
        c.mesh.positions = data.positions;
        c.mesh.normals = data.normals;
        c.mesh.uvs = data.uvs;
        c.skin = data.skin;
    }
}

// Disjoint output arrays for a large miss on the render pool. No Rayon
// work inside the shelf lock or from a file-reader thread.
pub(super) fn install(c: &mut MobyClass, points: &[Point], label: f32) {
    let _span = crate::viewer::profile::span("form_split");
    let ((p, n), (uv, skin)) = rayon::join(
        || rayon::join(
            || points.iter().map(|v| v.p).collect::<Vec<_>>(),
            || points.iter().map(|v| v.n).collect::<Vec<_>>(),
        ),
        || rayon::join(
            || points.iter().map(|v| [label + v.uv[0], v.uv[1]]).collect::<Vec<_>>(),
            || points.iter().map(|v| v.s).collect::<Vec<_>>(),
        ),
    );
    c.mesh.positions = p;
    c.mesh.normals = n;
    c.mesh.uvs = uv;
    c.skin = skin;
}

// shape() always replaces all vertex arrays and face records. Copy the
// remaining current metadata, including shadows and collision, verbatim.
pub(super) fn shell(base: &MobyClass, remove_chrome: bool) -> MobyClass {
    MobyClass {
        mesh: Mesh {
            colours: base.mesh.colours.clone(),
            lit: base.mesh.lit.clone(),
            ..Mesh::new(base.mesh.name.clone())
        },
        scale: base.scale,
        skin: Vec::new(),
        normals: Vec::new(),
        flat: base.flat.clone(),
        bsphere: base.bsphere,
        colour_start: base.colour_start,
        joints: base.joints,
        second_last_start: base.second_last_start,
        last_start: base.last_start,
        glow: base.glow,
        collision: base.collision.clone(),
        metal: if remove_chrome { Vec::new() } else { base.metal.clone() },
        kind: base.kind,
        shadow_prims: base.shadow_prims.clone(),
    }
}
