//! Schedule four independent geometry reads ahead of the diffuse bounce
//! calculations. Keep all valid taps and sum them in the original order.
//! Splice the math from C7 itself, so tuning the kernel changes both paths.

pub(super) fn batch(mut text: String) -> String {
	if crate::devtune::turned_off("serialgi") {
		return text;
	}
	if let Some((range, group)) = interleave(&text) {
		text.replace_range(range, &group);
	}
	text
}

fn interleave(src: &str) -> Option<(std::ops::Range<usize>, String)> {
	let shader = src.find("@fragment fn fs_gi_p(v: VO)")?;
	let start = shader + src[shader..].find("\tfor (var i = 0; i < N; i++) {")?;
	let end = start + src[start..].find("\n\treturn vec4<f32>(acc * (2.0 / f32(N)), 1.0);")?;
	let (_, body) = src[start..end].split_once("{\n")?;
	let (offset, rest) = body.split_once("\t\tlet qs = q + o;\n")?;
	let rest = rest.strip_prefix(concat!(
		"\t\tif (all(o == vec2<i32>(0)) || any(qs < vec2<i32>(0)) || any(qs >= gd)) { continue; }\n",
		"\t\tlet ns = textureLoad(ao_in, qs, 0);\n",
		"\t\tif (ns.x < 0.0) { continue; }\n"))?;
	let (range, rest) = rest.split_once("\t\tif (fall <= 0.0) { continue; }\n")?;
	let (weight, add) = rest.split_once("\t\tif (wt <= 0.0) { continue; }\n")?;
	let add = add.strip_suffix("\n\t}")?;
	if [offset, range, weight, add].iter().any(|s| s.contains("continue;") || s.contains("break;")) {
		return None;
	}

	// Bound *reads*, never the sample position. Invalid neighbours and an
	// incomplete last group cannot contribute to acc. No subgroup ops.
	let mut group = String::from("\tfor (var start = 0; start < N; start += 4) {\n");
	for k in 0..4 {
		group.push_str(&format!(r#"
		var qs{k}: vec2<i32>;
		{{
		let i = start + {k};
{offset}		qs{k} = q + o;
		}}
		let ns{k} = textureLoad(ao_in, clamp(qs{k}, vec2<i32>(0), gd - vec2<i32>(1)), 0);
"#));
	}
	for k in 0..4 {
		group.push_str(&format!(r#"
		if (start + {k} < N && any(qs{k} != q) && all(qs{k} >= vec2<i32>(0)) && all(qs{k} < gd) && ns{k}.x >= 0.0) {{
			let qs = qs{k};
			let ns = ns{k};
{range}			if (fall > 0.0) {{
{weight}				if (wt > 0.0) {{
{add}
				}}
			}}
		}}
"#));
	}
	group.push_str("\t}");
	Some((start..end, group))
}
