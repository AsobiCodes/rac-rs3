//! Facts about the current position pass only. Ordinary water, spray,
//! falls and the GI copies still run when no geometric sea is present.
use super::{WaterDraw, WaterU, FLOWS};

pub(super) struct Coverage {
    enabled: bool,
    pub(super) no_sea_ao: bool,
}

impl Coverage {
    // Install before deriving the standard and optional liquid pipelines.
    // Never use the CPU shortcut with an externally supplied shader.
    pub(super) fn install(src: &mut String) -> Self {
        let enabled = crate::devtune::f32("water_empty", 0.) > 0.5 && FLOWS == 64
            && ["RAC_WGSL_DIR", "RAC_WATER_DBG", "RAC_E28_TAP", "RAC_R10_TAP"]
                .iter().all(|key| std::env::var_os(key).is_none())
            && specialize(src);
        Self { enabled, no_sea_ao: false }
    }

    pub(super) fn reset(&mut self) {
        self.no_sea_ao = false;
    }

    // The target clears to transparent, then fs_pos writes 1 + flow +
    // class (0, 64, 128 or 256) + optional MSAA edge (1024). Only fs_grid
    // writes 512. The 128 class belongs solely to effect-quad sea draws.
    pub(super) fn record(&mut self, u: &mut WaterU, draws: &[WaterDraw], planes: usize) {
        if !self.enabled || planes != 0 { return; }
        let mut sea = false;
        for d in draws {
            if d.flow >= FLOWS as u32 { return; }
            sea |= d.kind == "sea fx quads" && d.sea();
        }
        // The entire geo array is initialized afresh for each positions
        // call. Reserve w only on the unused first row of an empty array.
        // A stale seamask cannot supply geo_gap without a matching plane,
        // and geo_fill cannot borrow a crest without a 512 neighbour.
        u.geo[0][3] = 1.;
        self.no_sea_ao = !sea;
    }
}

fn specialize(src: &mut String) -> bool {
    const GAP: &str = "if (wp.a < 0.5) { wp = geo_fill(c); }";
    for anchor in [
        GAP,
        "const EDGE_BIT: u32 = 1024u;",
        "o.flow = k;",
        "1.0 + f32(v.flow) + edge_flag(",
        "if ((u32(wp.a - 0.5) & 128u) != 0u) { k +=",
        "if (k <= 0.0) { discard; }",
        "if (w.geo[k].y > 0.5 && abs(m - w.geo[k].x) <= GEO_MATCH)",
        "if (n.a > 0.5 && (u32(n.a - 0.5) & 512u) != 0u)",
    ] {
        if src.matches(anchor).count() != 1 { return false; }
    }
    let at = src.find(GAP).unwrap();
    src.insert_str(at, "let water_empty_guard = w.geo[0].y == 0.0 && w.geo[0].w == 1.0;\n\tif (water_empty_guard && wp.a < 0.5) { discard; }\n\t");
    true
}
