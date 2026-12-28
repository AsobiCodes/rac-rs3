use super::{Renderer, SceneInputs, flashes, metal};

mod burst;

/// After lighting specialization, for a frame allocated with the emitter suffix.
pub(super) fn burst_shader(text: &mut String, shapes: bool) {
    burst::shader(text, shapes);
}

pub const MAX_EMISSIVE_SHAPES: usize = 64;
const BASE: usize = flashes::WORDS + metal::WORDS;
const GROUP: usize = 8;
const FIRST: usize = BASE + 4 + 4 * (MAX_EMISSIVE_SHAPES / GROUP);
pub(super) const WORDS: usize = FIRST - BASE + 12 * MAX_EMISSIVE_SHAPES;

/// World-space swept sphere. Equal endpoints give a burst. RGB is scene linear.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmissiveShape {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub radius: f32,
    pub rgb: [f32; 3],
    pub strength: f32,
}
impl EmissiveShape {
    pub fn sphere(center: [f32; 3], radius: f32, rgb: [f32; 3], strength: f32) -> Self {
        Self { a: center, b: center, radius, rgb, strength }
    }

    fn valid(&self) -> bool {
        self.a.iter().chain(&self.b).all(|x| x.is_finite() && x.abs() <= 1.0e6)
            && self.radius > 0. && self.radius <= 1.0e4
            && self.strength.is_finite() && self.strength > 0.
            && self.rgb.iter().all(|&x| x >= 0. && x * self.strength <= 65504.)
    }
}
impl SceneInputs {
    /// Enable before renderer construction. No external bindings or TLAS update.
    pub fn enable_emissive_shapes(&mut self) {
        self.geometry.insert("emissive_shapes".into(), Vec::new());
    }
}
impl Renderer {
    /// Adapter for the host's ReflectionCore stream. Radiance already includes
    /// strength. b_kind.w and radiance.w carry no geometric information.
    /// This and set_emissive_shapes REPLACE each other, so merge before upload.
    pub fn set_wfx_cores(&mut self, data: &[[f32; 12]]) {
        if self.params.len() < BASE + WORDS { return; }
        self.emitters.clear();
        self.emitters.extend(data.iter().map(|x| EmissiveShape {
            a: [x[0],x[1],x[2]], radius: x[3], b: [x[4],x[5],x[6]],
            strength: 1., rgb: [x[8],x[9],x[10]],
        }).filter(EmissiveShape::valid).take(MAX_EMISSIVE_SHAPES));
    }

    /// Replaces the pending list. Consumed on record, independent of dynamic lights.
    pub fn set_emissive_shapes(&mut self, shapes: &[EmissiveShape]) -> usize {
        if self.params.len() < BASE + WORDS { return 0; }
        self.emitters.clear();
        self.emitters.extend(shapes.iter().copied().filter(EmissiveShape::valid).take(MAX_EMISSIVE_SHAPES));
        self.emitters.len()
    }
}

pub(super) fn write(dst: &mut [f32], shapes: &mut Vec<EmissiveShape>) {
    if dst.len() < BASE + WORDS { return; }
    dst[BASE] = shapes.len() as f32;
    burst::write(dst, shapes);
    // A connected run is one swept emitter. Its representative point is
    // selected geometrically, independent of colour, even across bound groups.
    let mut run = 0u32;
    for (group, chunk) in shapes.chunks(GROUP).enumerate() {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for (i, s) in chunk.iter().enumerate() {
            let at = FIRST + (group * GROUP + i) * 12;
            for k in 0..3 {
                lo[k] = lo[k].min(s.a[k].min(s.b[k]) - s.radius);
                hi[k] = hi[k].max(s.a[k].max(s.b[k]) + s.radius);
                dst[at+k] = s.a[k];
                dst[at+4+k] = s.b[k];
                dst[at+8+k] = s.rgb[k] * s.strength;
            }
            dst[at+3] = s.radius;
            let index = group * GROUP + i;
            if index != 0 {
                let prev = &shapes[index - 1];
                if prev.b != s.a || prev.a == prev.b || s.a == s.b { run += 1; }
            }
            dst[at+7] = run as f32;
        }
        let at = BASE + 4 + group * 4;
        let mut sq = 0.;
        for k in 0..3 {
            let mid = (lo[k] + hi[k]) * 0.5;
            dst[at+k] = mid;
            sq += (mid-lo[k]).max(hi[k]-mid).powi(2);
        }
        dst[at+3] = sq.sqrt() + 0.002;
    }
    shapes.clear();
}

// Keep the original shader and frame layout on hosts that have not opted in.
pub(super) fn shader(source: &str) -> String {
    let mut out = source.to_owned();
    for (key, replacement) in [
        ("mk:array<vec4f,4>}", "mk:array<vec4f,4>,fxCount:vec4f,fxBounds:array<vec4f,8>,fxShape:array<vec4f,192>}"),
        ("textureStore(radiance,p,vec4f(result,select", "result+=fxSpec(pos,normal(g,d),v,f);textureStore(radiance,p,vec4f(result,select"),
        ("textureStore(radiance,p,vec4f(color,select", "color+=fxSpec(pos,normal(g,d),v,m);textureStore(radiance,p,vec4f(color,select"),
    ] {
        assert_eq!(out.matches(key).count(), 1);
        out = out.replacen(key, replacement, 1);
    }
    out.push_str(include_str!("../emitter.wgsl"));
    out
}
