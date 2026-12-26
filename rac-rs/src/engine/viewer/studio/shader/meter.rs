//! Source instrumentation is limited to the studio library. Preserve the
//! original sample expression so the bindless rewriter can still find it.
pub(super) fn instrument(s: &mut String) {
	let Some(start) = s.find("fn st_active()") else { return };
	let mut lib = s.split_off(start);
	let mut positions = Vec::new();
	for prefix in ["textureSampleLevel(", "textureSampleGrad(", "textureLoad("] {
		for (p, _) in lib.match_indices(prefix) {
			let mut depth = 1;
			for (i, c) in lib[p + prefix.len()..].bytes().enumerate() {
				match c { b'(' => depth += 1, b')' => depth -= 1, _ => {} }
				if depth == 0 {
					positions.push((p, "sm_sample("));
					positions.push((p + prefix.len() + i + 1, ")"));
					break;
				}
			}
		}
	}
	positions.sort_unstable_by_key(|v| v.0);
	for (i, word) in positions.into_iter().rev() { lib.insert_str(i, word); }
	for (name, index) in [("st_clear", 4), ("st_close", 5), ("st_ray", 6), ("gd_mountain", 7), ("dc_sunspot", 7)] {
		let Some(p) = lib.find(&format!("fn {name}(")) else { continue };
		let end = lib[p..].find("\n}").unwrap_or(lib.len()-p);
		if let Some(q) = lib[p..p+end].find("rayQueryInitialize(") {
			lib.insert_str(p+q, &format!("sm_count[{index}]+=1u; "));
		}
	}
	lib = lib.replace("let id=u32(ids[j&3u]);", "sm_count[1]+=1u; let id=u32(ids[j&3u]);")
		.replace("total.visibility+=score*visible;", "sm_count[2]+=1u; total.visibility+=score*visible;")
		.replace("let at=first+3u*k;", "sm_count[1]+=1u; let at=first+3u*k;")
		.replace("let film=gloss*mix(.91,1.235,m.metallic)", "sm_count[2]+=1u; let film=gloss*mix(.91,1.235,m.metallic)")
		.replace("fn at_resolve(", "fn sm_resolve(");
	s.push_str(&lib);
	s.push_str(r#"
@group(0) @binding(18) var<storage,read_write> sm_bins:array<atomic<u32>>;
var<private> sm_count:array<u32,8>;
fn sm_sample(x:vec4f)->vec4f {sm_count[3]+=1u; return x;}
fn at_resolve(vertex:VOut,c:vec4f,gn:vec3f,placed:bool)->vec3f {
    sm_count=array<u32,8>(1u,0u,0u,0u,0u,0u,0u,0u);
    let col=sm_resolve(vertex,c,gn,placed);
    if(u.keep_tail.x<=0.){
        let xy=vec2u(vertex.pos.xy);
        let base=((xy.x&63u)+64u*(xy.y&63u))*8u;
        for(var j=0u;j<8u;j++){if(sm_count[j]>0u){atomicAdd(&sm_bins[base+j],sm_count[j]);}}
    }
    return col;
}
"#);
}
