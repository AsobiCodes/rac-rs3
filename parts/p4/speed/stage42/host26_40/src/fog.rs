//! [link27 R4] Host input: the level's retail (PS2) camera fog, for the aerial pass (light.wgsl `aerial`).
//! Stored in the frame uniform's last metal vec4 (`cam.mk[3]`, unused by the metal port): near, far, maximum fog
//! amount = (255 - min) / 255, and the fog colour as packed 8-bit RGB. Default all zero = not set: the aerial pass keeps
//! the link26 haze (density / near-far veil from the packet), so the picture is unchanged until the host calls this.
//! When set, the distance veil follows the retail rule (engine viewer/water_gain.wgsl, the GS fog the old renderer draws):
//! amount = max * clamp((view depth - near) / (far - near), 0, 1), colour = the retail fog colour (sRGB, linearised);
//! sky pixels (no depth) take no fog; the lamp scattering term of the aerial pass is kept.
//! [link28 R6] Fog distance = eye distance (the old renderer's `distance(world, eye)`), not view depth. Optional host volume
//! (`set_retail_fog_volume`): the old renderer fades the retail fog by the host volume plan's GS scale (volfog `fade_retail_fog`,
//! `retail_fog_scale`, devtune fog_gs 0.35) and lets its PC volume fog supply the camera-to-surface scattering; with the scale given,
//! the aerial pass does the same: amount x scale, no lamp / sky in-scatter (flag bit 25 of the packed colour).
use crate::Renderer;

const AT: usize = crate::frame_words::RETAIL_FOG.at();

impl Renderer {
    /// Retail fog as the engine logs it (`rac3: level N: terrain chunk 0: ... fog [r,g,b] [near, far, 255, min]`):
    /// `rgb` = GS FOGCOL, `near` / `far` in world units (the logged values, already / 1024), `min` = the fog value at far
    /// (0..255; 255 = no fog). `None` clears it (back to the link26 haze). Invalid values leave the last setting unchanged.
    pub fn set_retail_fog(&mut self, fog: Option<([u8; 3], f32, f32, f32)>) -> bool {
        self.set_retail_fog_volume(fog, None)
    }
    /// [link28] As `set_retail_fog`, plus `volume` = the host volume plan's retail fog scale when that plan draws this frame
    /// (`volfog::retail_fog_scale(plan)`, i.e. `Some(gs_scale)` only when the plan is Some; `None` = no host volume = link27).
    /// With a scale the retail amount is multiplied by it and the aerial pass adds no in-scatter (the host volume does).
    pub fn set_retail_fog_volume(&mut self, fog: Option<([u8; 3], f32, f32, f32)>, volume: Option<f32>) -> bool {
        self.put_fog(fog, volume, false)
    }
    /// The fog of a film: the game's own, and nothing of the scene's air beside it. The light the air takes from the sky and the lamps
    /// is made for the distances of play; over the long views of a film it covers a dark ship with a pale film.
    pub fn set_film_fog(&mut self, fog: Option<([u8; 3], f32, f32, f32)>) -> bool {
        self.put_fog(fog, None, true)
    }
    fn put_fog(&mut self, fog: Option<([u8; 3], f32, f32, f32)>, volume: Option<f32>, film: bool) -> bool {
        if volume.is_some_and(|s| !(s.is_finite() && (0.0..=1.0).contains(&s))) {
            return false;
        }
        let v = match fog {
            None => [0f32; 4],
            Some((rgb, near, far, min)) => {
                if !(near.is_finite() && far.is_finite() && min.is_finite() && 0.0 <= near && near < far && (0.0..=255.0).contains(&min)) {
                    return false;
                }
                let amount = (255.0 - min) / 255.0 * volume.unwrap_or(1.0);
                let packed = rgb[0] as u32 | (rgb[1] as u32) << 8 | (rgb[2] as u32) << 16 | 1 << 24 | (volume.is_some() as u32) << 25 | (film as u32) << 26;
                // amount 0 (min 255) = retail draws no fog: keep a tiny positive amount so the retail branch still runs.
                [near, far, amount.max(1e-6), f32::from_bits(packed)]
            }
        };
        if self.params[AT..AT + 4] != v {
            // A film may fade its fog a little every frame: only another kind of air, or a jump, starts the picture's history anew.
            let old: [f32; 4] = self.params[AT..AT + 4].try_into().unwrap();
            let jump = (old[3].to_bits() ^ v[3].to_bits()) >> 24 != 0 || (old[2] - v[2]).abs() > 0.1 || (0..2).any(|i| (old[i] - v[i]).abs() > 0.1 * v[1].max(1.));
            self.params[AT..AT + 4].copy_from_slice(&v);
            if jump {
                self.reset_history();
            }
        }
        true
    }
}
