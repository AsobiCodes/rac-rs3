//! Only the non-writing alpha round can move its tests ahead of discard.
//! Do this after shader composition. Probes and tap shaders keep normal order.
pub(super) fn ordered(device: &wgpu::Device, mut s: String) -> String {
    if crate::devtune::f32("s09_texel", 0.) > 0.5 {
        opaque_texel(&mut s);
    }
    if crate::devtune::f32("s09_ordered", 0.) <= 0.5
        || !device
            .features()
            .contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST)
        || std::env::var_os("RAC_SAMPLE_FIELD").is_some()
        || super::super::tap28::enabled()
    {
        return s;
    }
    for entry in ["fs_moby_b", "fs_optic_b"] {
        let token = format!("fn {entry}(");
        if s.matches(&token).count() == 1 {
            s = s.replacen(&token, &format!("@early_depth_test(force) {token}"), 1);
        }
    }
    s
}

// Keep the tie and bindless rewrites intact. Both callers unconditionally
// overwrite the first sample on the explicit GS mip path. Compute derivatives
// before branching and keep all other reads, including the world-Z shader.
fn opaque_texel(s: &mut String) {
    let Some(start) = s.find("fn world_texel(i: VOut)") else {
        return;
    };
    let Some(len) = s[start..].find("\n}") else {
        return;
    };
    let body = &s[start..start + len + 2];
    let dy = "let dy = dpdy(i.uv);";
    if !body.contains(dy) || !body.contains("return textureSampleGrad(") {
        return;
    }
    let helper = body
        .replacen("fn world_texel(", "fn s09_world_texel(", 1)
        .replacen(
            dy,
            "let dy = dpdy(i.uv);\n\tif (i.c.a >= 0.0 && i.kmx.y >= 0.0) { return vec4f(0.0); }",
            1,
        );
    let load = "var c = world_texel(i);";
    let replace = "if (i.c.a >= 0.0 && i.kmx.y >= 0.0) { c = textureSampleLevel(tex, samp, i.uv, gs_level(i)); }";
    for entry in [
        "@fragment fn fs(i: VOut)",
        "@fragment fn fs_actor_depth(i: VOut)",
    ] {
        let Some(at) = s.find(entry) else {
            continue;
        };
        let Some((head, _)) = s[at..].split_once("\n}") else {
            continue;
        };
        let Some((_, tail)) = head.split_once(load) else {
            continue;
        };
        let Some((before, _)) = tail.split_once(replace) else {
            continue;
        };
        if !before.trim().is_empty()
            && before.trim()
                != "if (i.metal == 0x80000000u) { c = vec4f(c.rgb*(1.0+0.38*i.l.x), c.a*i.l.y); }"
        {
            continue;
        }
        let first = at + head.len() - tail.len() - load.len();
        s.replace_range(first..first + load.len(), "var c = s09_world_texel(i);");
    }
    s.push('\n');
    s.push_str(&helper);
    s.push('\n');
    // The panel preparation path already has full-size gradients.
    *s=s.replace("var c=textureSampleGrad(tex, samp, i.uv,st_du,st_dv);\n    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv,gs_level(j));}",
        "var c:vec4f;\n    if(i.c.a>=0. && i.kmx.y>=0.){c=textureSampleLevel(tex, samp, i.uv,gs_level(j));}else{c=textureSampleGrad(tex, samp, i.uv,st_du,st_dv);}");
}
