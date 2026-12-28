//! The opaque actor and world recipes both reject a live light below
//! .00012 incident peak before fxBlocked (fx_visibility::surface). Pool
//! masks never use Grid. Aerial lights still read the original flash rows.
use super::DynamicLight;

pub(super) fn enabled() -> bool {
    crate::programs::geology::tuned("flash_reach", 0.) > 0.5
        // Custom shaders and the early diagnostic ray need the full reach.
        && ["RAC_WGSL_DIR", "RAC_E28_TAP", "RAC_R10_TAP", "RAC_R10_FLASH_Z",
            "RAC_LAMP_QUEUE", "RAC_LIGHT_CACHE"]
            .iter().all(|key| std::env::var_os(key).is_none())
}

pub(super) fn radius(s: &DynamicLight) -> f32 {
    // Negative width denotes a fixture fill, negative intensity a strip.
    // Avoid tiny squared widths and extreme intermediates on the GPU.
    let original = s.radius;
    if !(1e-4..8192.).contains(&original)
        || !(1e-4..=8192.).contains(&s.soft_radius)
        || !(1e-8..=1e6).contains(&s.intensity)
        || !s.rgb.iter().all(|v| (0.0..=1e6).contains(v))
    {
        return original;
    }
    let peak = s.rgb[0].max(s.rgb[1]).max(s.rgb[2]);
    if peak < 1e-8 { return original; }
    let power = f64::from(peak) * f64::from(s.intensity);
    let r = f64::from(original);
    let width = f64::from(s.soft_radius);

    // At the shader's clamped segment point, x = d² / R². Over [0,1],
    // P (1-x)² / (R² x + S²) decreases. Solve (1-x)² = a x + b
    // using the smaller root without subtracting nearly equal numbers.
    // The projected segment box contains every possible sample point.
    let threshold = 0.00011;
    let a = threshold * r * r / power;
    let b = threshold * width * width / power;
    if b >= 1.0 { return 0.; }
    let x = 2.0 * (1.0 - b) / (2.0 + a + (a * a + 4.0 * (a + b)).sqrt());

    // Leave absolute slack for f32 cutoff subtraction near x=1 as well
    // as the lower threshold for relative incident error. Grid::sphere
    // still adds the full transform and world-coordinate margin.
    (r * (x + 0.00001).min(1.0).sqrt()) as f32
}
