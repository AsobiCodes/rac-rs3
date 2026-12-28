//! Specialize the loaded material library without changing the shipped art files.
//! Only known source patterns are rewritten. Keep every visibility query, light,
//! blend weight, sample position, and summation order. A different library passes through.
#[path = "forward_budget.rs"]
pub(super) mod forward_budget;

fn section(s: &mut String, start: &str, end: &str, edits: &[(&str, &str)]) {
	let Some(a) = s.find(start) else { return };
	let Some(n) = s[a..].find(end) else { return };
	let mut body = s[a..a + n].to_owned();
	for (old, new) in edits {
		if body.matches(*old).count() != 1 { return; }
		body = body.replacen(*old, new, 1);
	}
	s.replace_range(a..a + n, &body);
}

pub(super) fn scene(mut s: String, quality: u32) -> String {
	// A generic module always uses the live family from the uniform.
	s.push_str("\noverride ST_FIXED_FAMILY: u32 = 3u;\n");
	s = s.replace("fn at_family()->u32 {return u32(max(.0,round(u.metal[13].w)))&3u;}",
		"fn at_family()->u32 {if(ST_FIXED_FAMILY<3u){return ST_FIXED_FAMILY;} return u32(max(.0,round(u.metal[13].w)))&3u;}");
	// studio::light packs the immutable profile quality above the two family bits.
	// Constant budgets let the driver fold away unused quality branches, including
	// the highest-quality-only ray loops. The family still varies with the scene.
	s = s.replace("fn at_quality()->u32 {return min(3u,u32(max(.0,round(u.metal[13].w)))>>2u);}",
		&format!("fn at_quality()->u32 {{return {}u;}}", quality.min(3)));
	// select evaluates both operands. Only the matching material uses this atlas texel.
	s = s.replace("let col=select(c.rgb,st_map(123,i.uv,st_lod(st_du,st_dv)).rgb,i.metal==4u);",
		"var col=c.rgb; if(i.metal==4u){col=st_map(123,i.uv,st_lod(st_du,st_dv)).rgb;}");
	incident(&mut s);
    // The opaque entry already uses pixel-frequency interpolation. Keep
    // coverage and edge depth at the render target's native sample count.
    // Reuse the film-space bound for placed, opaque surfaces only. Leave
    // contact, reflection and translucent coat budgets independent.
    if crate::devtune::f32("studio_actor_bound",1.)>0.5 &&
        s.contains("fn coat_codes(") && s.matches("st_incident(").count()==2 &&
        s.contains("exposure:f32,subject:bool)->StLight") &&
        s.contains("weight,slope,exposure,subject);") {
        s=s.replace("exposure:f32,subject:bool)->StLight","exposure:f32,subject:bool,opaque:bool)->StLight")
            .replace("weight,slope,exposure,subject);","weight,slope,exposure,subject,placed && coat_alpha<.0 && moby_alpha(i)==128.);")
            .replace("let controlled=coat_alpha>=.0 && !aux","let controlled=(opaque || coat_alpha>=.0) && !aux")
            .replace("if(budgeted && coat_alpha>=.0 && i.style==0u){",
                     "if(budgeted && ((coat_alpha>=.0 && i.style==0u) || (coat_alpha<.0 && moby_alpha(i)==128. && m.actor>.0))){");
    }
    if crate::devtune::f32("studio_bounds",1.)>0.5 {
        // cosSource <= 1, all remaining terms in the denominator are positive.
        // Leave a margin at the original 0.001 rejection threshold.
        s=s.replace("let face=at_head(st_data[id+3u],source.xyz);",
            "if(energy.w*gate*gate<.000999*(dd+strip.w*strip.w*2.+vv*.32+.35)){continue;} let face=at_head(st_data[id+3u],source.xyz);");
    }
	reflection(&mut s);
	s
}

fn incident(s: &mut String) {
	// Light IDs are packed four per vector. Fetch each vector only on its first
	// iteration. Test the strip's range before fetching cone and energy records.
	section(s, "fn st_incident(", "return total;", &[
		("let id=st_key(cell,j);", "if((j&3u)==0u){ids=st_data[cell.x+(j>>2u)];} let id=u32(ids[j&3u]);"),
		("let energy=st_data[id+1u];", ""),
		("let face=at_head(st_data[id+3u],source.xyz);", ""),
		("if(gate<=0. || dd<.0001){continue;}", r#"if(gate<=0. || dd<.0001){continue;}
        let energy=st_data[id+1u];
        let face=at_head(st_data[id+3u],source.xyz);"#),
		("let slow=0.5+0.5*cos(at_time()*2.79);", ""),
		("let pulse=select(1.,.43+.85*slow*slow,at_family()==1u && st_data[1038].x==6. && energy.r>.75 && energy.g<.21);",
		 "let pulse=select(1.,pulseGain,energy.r>.75 && energy.g<.21);"),
		("for(var j=0u;j<count;j++) {", r#"if(count==0u){return total;}
    var ids=vec4f(.0);
    var pulseGain=1.;
    if(at_family()==1u && st_data[1038].x==6.){
        let slow=0.5+0.5*cos(at_time()*2.79);
        pulseGain=.43+.85*slow*slow;
    }
    for(var j=0u;j<count;j++) {"#),
	]);
}

fn reflection(s: &mut String) {
	// The zero-radius centre ray is always first. Keep a single st_ray call
	// site so the driver does not inline a second copy of the large hit shader.
	section(s, "fn st_reflection(", "illum=gather/f32(count)+flash;", &[
		("let seed=fract(52.982*fract(dot(floor(st_pixel),vec2f(.00583715,.06711056))));", ""),
		("let t=st_axis(cross(d,select(vec3f(.0,.0,1.),vec3f(.0,1.,.0),abs(d.z)>.87)));", ""),
		("let b=cross(d,t);", r#"var seed=0.;
        var t=vec3f(0.);
        var b=vec3f(0.);
        if(count>1u){
            seed=fract(52.982*fract(dot(floor(st_pixel),vec2f(.00583715,.06711056))));
            t=st_axis(cross(d,select(vec3f(.0,.0,1.),vec3f(.0,1.,.0),abs(d.z)>.87)));
            b=cross(d,t);
        }"#),
		("let a=seed*6.283185+f32(j)*2.3999632;", "var axis=d; if(j!=0u){let a=seed*6.283185+f32(j)*2.3999632;"),
		("let l=st_axis(d+(cos(a)*t+sin(a)*b)*r);", "axis=d+(cos(a)*t+sin(a)*b)*r;} let l=st_axis(axis);"),
	]);
}
