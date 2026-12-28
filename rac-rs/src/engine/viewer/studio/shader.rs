//! Inject after backend specialisation and before the bindless rewrite. Only the optional profile
//! supplies the material functions. The game's alternate passes retain their own discard and depth tests.
mod specialize;
mod dome;
mod anchor;
mod meter;
mod ordered_depth;
mod gas;
mod embers;
fn source(file: &str) -> Option<String> {
	let dir = &super::profile()?.dir;
	// [P83 INSTALL] `RAC_STUDIO_SKY=low`: the general sky (`sky_low.wgsl`, `film_low.wgsl`) of the lower cloud rows, in the same folder.
	let low = matches!(file, "sky.wgsl" | "film.wgsl") && std::env::var("RAC_STUDIO_SKY").is_ok_and(|v| v == "low");
	let other = low.then(|| dir.join(file.replace(".wgsl", "_low.wgsl"))).filter(|p| p.is_file());
	let data = std::fs::read_to_string(other.unwrap_or_else(|| dir.join(file))).ok()?;
	(!data.is_empty()).then_some(data)
}
fn insert(s: &mut String, start: &str, needle: &str, before: &str) {
	let p = s.find(start).expect("studio entry");
	let offset = p + s[p..].find(needle).expect("studio target");
	s.insert_str(offset, before);
}
pub(in crate::viewer) fn level_source(device: &wgpu::Device, mut s: String) -> String {
	s.push_str("\noverride ST_FIXED_COAT: bool = false;\n");
	let Some(code) = source("scene.wgsl") else { return s };
	s = s.replacen(
		"@location(7) @interpolate(flat) kmx:",
		"@location(12) @interpolate(flat) style: u32, @location(13) @interpolate(flat) surface_row: u32, @location(7) @interpolate(flat) kmx:",
		1,
	);
	// Per-draw paths use 11 spare bits. The bindless rewrite uses the texture slot instead.
	s = s.replace("o.metal = (inst >> 16u) & 15u;", "o.metal = (inst >> 16u) & 15u; o.surface_row = (inst >> 20u) & 2047u;");
	insert(
		&mut s,
		"fn vs_main(",
		"\to.n = n;",
		r#"
	if (uv.x>=1105.0 && uv.x<1775.0 && l.w> -15.0 && c.a>=0.0) {
		let k = round((uv.x-1152.0)/96.0);
		o.style = 32u+u32(k);
		o.uv.x = uv.x-(1152.0+96.0*k);
	} else if (abs(uv.x-1024.0)<48.0 && l.w> -3.5 && c.a>=0.0) {
		o.style = 31u;
		o.uv.x = uv.x-1024.0;
	} else if (uv.x>=260.0 && uv.x<509.0 && c.a>=0.0) {
		let k = round((uv.x-256.0)*0.125);
		o.style = u32(k);
		o.uv.x = uv.x-(256.0+8.0*k);
	}
"#,
	);
	let prep = s.find("fn dfx_prep(").unwrap();
	let begin = prep + s[prep..].find('{').unwrap() + 1;
	s.insert_str(begin, "\n\tst_prepare(i);\n\tif (st_active()) { dfx_f = 1.0; return; }\n");
	// The five shrub entry points otherwise reach the surface shader without a derivative frame.
	s = s.replace(
		"let gn = cross(dpdx(i.w), dpdy(i.w)); // [b103 K]",
		"let gn = cross(dpdx(i.w), dpdy(i.w)); st_prepare(i); // [b103 K]",
	);
    // Only the water sky map discards its colour target. Both call sites
    // are after st_prepare, alpha test and crater cuts. Never skip a styled
    // actor, a tinted tail, or the coverage tests in the material shader.
    let world = "\n\tif (st_active()) { if(u.sun.w== -8192. && i.style==0u && i.c.a< -1.5 && !moby_tail(i)){return vec3f(0.);} return st_world(i,c,gn); }\n";
	for entry in ["fn tfrag_rgb(", "fn tie_rgb(", "fn shrub_rgb("] {
		insert(&mut s, entry, "let d = distance", world);
	}
	insert(
		&mut s,
		"@fragment fn fs(i: VOut)",
		"let d = distance",
		"if (st_active()) { if(u.sun.w== -8192. && i.style==0u && !moby_tail(i)){return vec4f(0.);} var rgb5=st_world(i,c,gn); if(i.metal==0x80000000u && any(abs(i.amb-vec3f(1.))>vec3f(0.00001))){rgb5=min(vec3f(1.),rgb5*i.amb);} return vec4f(rgb5,1.0); }\n\t\t",
	);
	insert(
		&mut s,
		"@fragment fn fs(i: VOut)",
		"var rgb = flit_add_obj(",
		"if (st_active()) { return vec4f(st_actor(i,c,gn),select(1.0,0.0,i.c.a>=0.0)); }\n\t",
	);
	insert(
		&mut s,
		"fn moby_shade(",
		"var rgb = c.rgb",
		"if (st_active() && lit_by_fire && i.c.a >= 0.0) {return st_actor(i,c,gn);}\n\t",
	);
	if let Some(sky) = source("sky.wgsl") {
		let sky=dome::adapt(sky,&code);
		// Use the original sky direction for atmospheric scattering. A separate HUD
		// entry draws sprites in clip coordinates and must never get the sky grade.
		insert(&mut s,"@vertex fn vs_sky(","o.pos =", "o.w = p;\n\t");
		let expr = "return textureSample(tex, samp, i.uv) * i.c;";
		if let Some(base)=s.find("@fragment fn fs_sky(") {
			if let Some(i)=s[base..].find(expr) {
				s.replace_range(base+i..base+i+expr.len(),"let sky = textureSample(tex, samp, i.uv) * i.c; return st_sky(i,sky);");
			}
		}
		s.push('\n');
		s.push_str(&sky);
	}
	if let Some(effect) = source("particles.wgsl").map(embers::adapt).map(gas::own_picture) {
		// Native additive glows keep the game's motion, depth and blend. Their falloff
		// can be art directed separately from the opaque material and from the HUD.
		let target = "var c = textureSample(tex, samp, i.uv) * i.c;";
		if super::action::enabled() && effect.contains("fn ap_mix(") {
			// Preserve the regular blend order, smoke light and depth fade. Additive
			// energy is resolved in the HDR plate before the display transform.
			for (kind,entry) in ["fn fs_part_soft(","fn fs_part_soft_add(","fn fs_part_over(","fn fs_part_over_add("].into_iter().enumerate() {
				let Some(start)=s.find(entry) else {continue};
				let Some(body)=s[start..].find("var o: SoftOut;") else {continue};
				s.insert_str(start+body,&format!("if (st_active() && at_family()!=2u) {{ return ap_mix(i,c,{kind}u); }}\n\t"));
			}
		} else if let Some(index)=s.find("fn fs_part_soft_add(") {
			if let Some(start)=s[index..].find(target) {
				s.insert_str(index+start+target.len(), "\n\tif (st_active()) { c=st_sprite(i,c); }");
			}
		}
		s.push('\n');
		s.push_str(&effect);
		if let Some(layer) = source("current.wgsl").filter(|src|src.contains("fn ap_thread(")) {
			let old = "return vec4<f32>(mix(u.fog_colour.rgb, c.rgb, f), c.a);";
			if let Some(start)=s.find("fn fs_part_fog(") {
				if let Some(pos)=s[start..].find(old) {
					s.replace_range(start+pos..start+pos+old.len(),"return ap_thread(i,c,f);");
					s.push('\n');
					s.push_str(&layer);
				}
			}
		}
	}
    embers::entries(&mut s);
    finish_scene(device,s,code)
}
/// The captured layers that are surfaces of the scene take the scene's own air by their distance (part_soft.wgsl `layer_haze`).
fn layer_air(s:&mut String,code:&str) {
	let Some(start)=s.find("fn layer_haze(") else {return};
	let own="return gs_fog(i, rgb);";
	let has=|name:&str| code.contains(name) || s.contains(name);
	if !has("fn at_atmosphere(") || !has("fn st_highlights(") {return;}
	if let Some(at)=s[start..].find(own) {
		s.insert_str(start+at,"if (st_active() && i.l.z>.5) { let d=u.eye.xyz-i.w; let dist=length(d); return st_highlights(at_atmosphere(i.w,d/max(dist,1.e-4),dist,i.pos.xy,pow(max(rgb,vec3f(0.)),vec3f(2.2)))); }\n\t");
	}
}
/// The vegetation module (level shader + `vegfx/shader.rs`): its plants stand in the scene's own air like everything around them.
pub(in crate::viewer) fn veg_source(device:&wgpu::Device,plain:String)->String {
	if source("scene.wgsl").is_none() {return plain;}
	let mut s=level_source(device,plain.clone());
	let line="return mix(u.fog_colour.rgb, rgb, fog);";
	let Some(at)=s.find("fn veg_haze(").and_then(|a|s[a..].find(line).map(|b|a+b)) else {return plain};
	if !s.contains("fn at_atmosphere(") || !s.contains("fn st_highlights(") {return plain;}
	s.insert_str(at,"if (st_active()) { let d=u.eye.xyz-i.w; let dist=length(d); return st_highlights(at_atmosphere(i.w,d/max(dist,1.e-4),dist,i.pos.xy,pow(max(rgb,vec3f(0.)),vec3f(2.2)))); }\n\t");
	s
}
fn finish_scene(device:&wgpu::Device, mut s:String, code:String)->String{
	layer_air(&mut s,&code);
	s.push('\n');
	let quality=super::profile().unwrap().quality;
    #[cfg(feature="scene-winner")]
    let quality=if super::winner::requested(){scene_winner::tier::forward(quality)}else{quality};
    s.push_str(&super::body_page::source(specialize::scene(code,quality))); // [P85 BODY-MAT]
	// Keep unknown material packs on the original conservative prepass.
    let depth = include_str!("actor_depth.wgsl");
    if crate::devtune::f32("studio_chart_z",1.) > 0.5 &&
        ["fn equip_uv(", "fn atelier_encoded(", "const EQUIP_SWATCH", "const ARMORY_GRAIN", "const ATELIER_GRAIN"].iter().all(|key|s.contains(*key)) {
        s.push_str(include_str!("chart_depth.wgsl"));
        s.push_str(&depth.replace("i.style >= 31u", "(i.style >= 31u && !chart_depth(i.uv))"));
    } else { s.push_str(depth); }
    if std::env::var_os("RAC_SAMPLE_FIELD").is_some(){s.push_str(include_str!("sample_probe.wgsl"));}
    if crate::devtune::f32("test_no_strips",0.)>0.5 {
        s=s.replace("let strip=st_data[id+2u];","let strip=st_data[id+2u]; if(dot(strip.xyz,strip.xyz)>0.){continue;}");
    }
    if crate::devtune::f32("test_no_air",0.)>0.5 {
        s=s.replace("if(dist<.81 || fog.w<=.0)","if(dist>=0. || fog.w<=.0)");
    }
    #[cfg(feature="scene-winner")]
    if super::winner::requested() { super::visor::source(&mut s); }
    #[cfg(feature="scene-winner")]
    if super::winner::requested() && s.contains("fn sh_ocean(") {
        s.push_str(include_str!("winner/offshore.wgsl"));
    }
    #[cfg(feature="scene-winner")]
    if super::winner::requested() && crate::devtune::f32("winner_glass",1.)>0.5 {
        s.push_str(include_str!("winner/optic.wgsl"));
    }
	if super::trace::enabled(device) {
		s.insert_str(0, "enable wgpu_ray_query;\n");
		s.push_str(&source("rays.wgsl").unwrap_or_default());
		if super::trace::meter::on() { meter::instrument(&mut s); }
        else if super::subcells::on() {super::subcells::source(&mut s);}
		if super::receiver::on(device) {
			if super::deferred::on(device) { super::deferred::source(&mut s);
				if super::visibility::on(device){super::visibility::source(&mut s);} }
			else { super::receiver::source(&mut s); }
		}
	} else {
		s.push_str(&source("raster.wgsl").unwrap_or_default());
	}
    if s.contains("fn at_resolve(") {
        // For CPU-transformed chrome, interpolate the small eye-relative
        // position (the terrain normal varying is unused by this class).
        insert(&mut s,"@vertex fn vs(", "if (c.a >= 0.0) { o.kmx = moby_kmx(inst); }",
            "if (c.a >= 0.0 && l.w < -3.5) { o.sn = p - u.eye.xyz; }\n\t");
        s=s.replace("fn fs_moby_b(i: VOut) -> @location(0) vec4<f32> {",
            "fn fs_moby_b(i: VOut) -> @location(0) vec4<f32> {\n    coat_dx=dpdx(i.sn); coat_dy=dpdy(i.sn);");
        s=s.replace("{return st_actor(i,c,gn);}", r#"{
            var surface_gn=gn;
            if(ST_FIXED_COAT && i.l.w< -3.5){
                st_dx=coat_dx; st_dy=coat_dy;
                surface_gn=cross(st_dx,st_dy);
            }
            return st_actor(i,c,surface_gn);
        }"#);
        s.push_str("\nvar<private> coat_dx:vec3f;\nvar<private> coat_dy:vec3f;\n");
    }
	if s.contains("fn coat_class(") {
        let start=s.find("@fragment fn fs_moby_b(").unwrap();
        let loc=start+s[start..].find("return vec4<f32>(moby_rgb(i, c), ra);").unwrap();
        s.insert_str(loc,"coat_alpha=select(-1.,ra,i.metal==1u); ");
    }
    if super::tap28::enabled() && s.contains("fn at_shade(") {
        s.push_str(include_str!("tap28.wgsl"));
        s=s.replacen("outp*=st_data[1030u].w;",r#"if(!aux){
            let ratio28=dif*mix(vec3f(1.),tone,.326)*cavity;
            e28row(i.pos.xy,camera,f32(i.style),m.base,dif*((lift+studio)*tone+extra)*ao,dif*diffuseSky*balance.x*tone*ao,
                ratio28*key.diffuse,ratio28*strength*gel,spec+mirror,vec3f(key.visibility,lamps.visibility,ao),m.emit*select(balance.w,1.,subject),outp);
        }
        outp*=st_data[1030u].w;"#,1);
    }
    if crate::devtune::f32("studio_room",0.) > 0.5 {
		s=s.replace("st_data[1038].x","st_room_tag()");
		s.push_str("\noverride ST_FIXED_ROOM: u32 = 65535u;\nfn st_room_tag()->f32 {if(ST_FIXED_ROOM<65535u){return f32(ST_FIXED_ROOM);}return st_data[1038].x;}\n");
	}
    #[cfg(feature="scene-winner")]
    if crate::viewer::gpu::coverage::enabled() && crate::devtune::f32("studio_height",1.)>0.5 {
        s.push('\n');
        s.push_str(include_str!("height.wgsl"));
    }
    // A zero-alpha leaf contributes no colour. The caller still marks
    // fog, together with the original depth and blend state. Gradients
    // and coverage discards have already happened at the entry point.
    if crate::devtune::f32("studio_empty_leaf",1.)>0.5 {
        insert(&mut s,"fn shrub_rgb(","if (st_active())",
            "if(i.style==0u && i.c.a< -1.5 && shrub_alpha(i,c)==0.){return vec3f(0.);}\n");
    }
    if super::subject_z(device){s.push_str(include_str!("subject_z.wgsl"));}
    specialize::forward_budget::adapt(&mut s);
    ordered_depth::ordered(device,s)
}

/// The screen look adds air of its own by depth: a tint, and banks of cloud in front of what stands behind them. Both are made for
/// play. In a film (`p.cam[1].w` = 1) they stay behind the scene, on the sky only; the game's own fog is the air before a ship or a hill.
/// 2 = the banks are left out: they lay a bright film over the game's dark sky and over its own painted clouds below.
fn film_air(mut code: String) -> String {
	for (line, film) in [
		("let haze=1.-exp(-.0055*max(min(z,86.)-6.,0.));", "let haze=(1.-exp(-.0055*max(min(z,86.)-6.,0.)))*(1.-min(p.cam[1].w,1.));"),
		("let haze=(1.-exp(-.009*max(min(z,76.)-8.,0.)))*select(.0,.45,g==20u);", "let haze=(1.-exp(-.009*max(min(z,76.)-8.,0.)))*select(.0,.45,g==20u)*(1.-min(p.cam[1].w,1.));"),
		("if(activity<.001 || z<3.7){return src;}", "if(activity<.001 || z<3.7 || (p.cam[1].w>.5 && !sky(z)) || p.cam[1].w>1.5){return src;}"),
	] {
		if code.matches(line).count() == 1 {
			code = code.replacen(line, film, 1);
		} else {
			eprintln!("studio: film air: not in this look: {line}");
		}
	}
	code
}

pub(in crate::viewer) fn post_source(mut s: String) -> String {
	let Some(code) = source("film.wgsl") else { return s };
	// Draw the sky only behind real surfaces. The bed stays independent
	// because shallow foam is a function of bottom depth minus crest depth.
	let code = if crate::looks::get().advanced_liquids && code.contains("let z=select(linear_depth(rawDepth),p.proj.w,rawDepth>=1.);") {
		code.replacen("let z=select(linear_depth(rawDepth),p.proj.w,rawDepth>=1.);", r#"let bed=select(linear_depth(rawDepth),p.proj.w,rawDepth>=1.);
    var z=bed;
    // The pre-water target sees through transparent surfaces. Use the
    // foremost actual surface for fog, sky and distant water replacement.
    if(p.gi.w>.5){
        let liquid=textureLoad(wpos_in,c0,0);
        if(liquid.a>.5){
            let limit=dot(liquid.xyz-p.cam[0].xyz,p.cam[1].xyz);
            if(limit>0.){z=min(z,limit);}
        }
    }"#, 1)
			.replacen("at_tide(ray,scene,textureLoad(wpos_in,c0,0),z,v.uv)",
				"at_tide(ray,scene,textureLoad(wpos_in,c0,0),bed,v.uv)", 1)
	} else { code };
	let code = super::own_lake::film(film_air(code));
	// Keep every integration interval and its jitter. Zero mist or keep makes
	// tau exactly zero, so that interval cannot change colour or transmittance.
	let code = if crate::devtune::f32("r13_cloud", 0.) > 0.5
		&& code.contains("let mist=smoothstep(7.,32.,height)*smoothstep(5.18,13.07,t);")
		&& code.contains("let keep=(1.-.941*far)*(1.-smoothstep(105.,148.,t));")
		&& code.contains("let tau=air.gain*ds*bank.x*mist*keep*(1.432+.148*desert);")
		&& code.matches("let bank=cf_air(q,far);").count() == 1
	{
		code.replacen("let bank=cf_air(q,far);",
			"if(t<=5.18 || t>=148. || height<=7.){continue;}\n        let bank=cf_air(q,far);", 1)
	} else { code };
	s = s.replacen(
		"c *= k;\n\tlet z = textureLoad(lin,",
		"if (p.cam[0].w>0.5) { c=st_bright(c); } else { c*=k; }\n\tlet z = textureLoad(lin,",
		1,
	);
	if super::action::enabled() && code.contains("fn ap_resolve(") {
		s=s.replace(
			"c += to_linear(textureSampleLevel(glow_in, lsamp, v.uv, 0.0).rgb) * boost;",
			"let lamp=textureSampleLevel(glow_in,lsamp,v.uv,0.0).rgb; if (p.cam[0].w>0.5) {c+=ap_bloom(lamp)*boost;} else {c+=to_linear(lamp)*boost;}",
		);
		s=s.replace("l = tone(l);","if (p.cam[0].w>0.5 && p.extra.x>0.0) {l=ap_resolve(v,c0,l);}\n\tl = tone(l);");
	}
	s = s.replace("l = tone(l);", "if (p.cam[0].w>0.5) { l = st_film(v,c0,l); } else { l=tone(l); }");
	s.push('\n');
	s.push_str(&code);
	s
}
