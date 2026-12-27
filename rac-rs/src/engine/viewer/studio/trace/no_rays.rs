//! Ray tracing Off (the player's switch) on a card that can trace: the same renderer with the same pages, light data and depth, only
//! without the rays. Until 0.6.2 Off took the ray query feature from the device, and with it everything built on it (the scenery's
//! pages, the receiver, the shared lighting pass): bare ground and fewer frames than with rays.
//! Every shader module passes `registry::shader`, so the rays end here, in one place: an instance mask of 0 hits nothing, the shader
//! goes on as after a miss (no reflection: the sky's own light; no corner shade). Rays from the eye stay: they find the surface of a
//! pixel, not light.
use std::borrow::Cow;
use std::sync::OnceLock;

/// The player switched ray tracing off. (`RAC_STUDIO_RT=0`, set by the options row.)
pub(in crate::viewer) fn off() -> bool {
	static OFF: OnceLock<bool> = OnceLock::new();
	*OFF.get_or_init(|| std::env::var("RAC_STUDIO_RT").is_ok_and(|v| v == "0"))
}

/// The arguments of a call from its opening bracket: (their texts, the end behind the closing bracket).
fn arguments(s: &str, open: usize) -> Option<(Vec<&str>, usize)> {
	let (mut depth, mut from, mut out) = (0, open + 1, Vec::new());
	for (i, c) in s[open..].char_indices().map(|(i, c)| (open + i, c)) {
		match c {
			'(' | '[' => depth += 1,
			')' | ']' => {
				depth -= 1;
				if depth == 0 {
					out.push(&s[from..i]);
					return Some((out, i + 1));
				}
			}
			',' if depth == 1 => {
				out.push(&s[from..i]);
				from = i + 1;
			}
			_ => {}
		}
	}
	None
}

/// `shadows`: the rays that only ask "is the lamp or the sun hidden" stay.
pub(in crate::viewer) fn without(src: &str, shadows: bool) -> Cow<'_, str> {
	const CALL: &str = "rayQueryInitialize(";
	if !src.contains(CALL) {
		return Cow::Borrowed(src);
	}
	let (mut out, mut at) = (String::with_capacity(src.len()), 0);
	while let Some(p) = src[at..].find(CALL).map(|p| at + p) {
		let open = p + CALL.len() - 1;
		let ray = arguments(src, open).and_then(|(a, end)| Some((a.get(2)?.trim().strip_prefix("RayDesc")?, end)));
		let desc = ray.and_then(|(r, end)| Some((arguments(r, 0)?.0, r, end)));
		let Some((d, r, end)) = desc.filter(|(d, _, _)| d.len() == 6) else {
			out.push_str(&src[at..=open]);
			at = open + 1;
			continue;
		};
		// 5 = opaque, end at the first hit: the question "hidden or not"
		// (1, mask = the same sun ray going on behind the rock's own near side, geology.rs)
		let shadow = matches!(d[0].trim(), "5u" | "modeRay") || d[0].trim() == "1u" && d[1].trim() == "mask";
		// `way`: scenery.wgsl `l03_walled` asks whether a place lies indoors, that is no light
		if d[4].contains("eye") || d[5].trim() == "way" || shadow && shadows {
			out.push_str(&src[at..end]);
		} else {
			let start = r.as_ptr() as usize - src.as_ptr() as usize;
			out.push_str(&src[at..start]);
			out.push_str(&format!("({},0u,{},{},{},{}))", d[0], d[2], d[3], d[4], d[5]));
		}
		at = end;
	}
	out.push_str(&src[at..]);
	Cow::Owned(out)
}

#[cfg(test)]
mod tests {
	use super::without;

	#[test]
	fn rays_end_and_the_eye_and_shadows_stay() {
		let s = "a;rayQueryInitialize(&rq,world,RayDesc(1u,3u,.002,rad,pos+gn*.008,d));b;rayQueryInitialize(&q,st_scene,RayDesc(5u,mask,.001,max(.002,d-bias),p,ab/d));c;rayQueryInitialize(&r,world,RayDesc(1u,1u,.027,limit,eye(),ray));d";
		let none = "a;rayQueryInitialize(&rq,world,RayDesc(1u,0u,.002,rad,pos+gn*.008,d));b;rayQueryInitialize(&q,st_scene,RayDesc(5u,0u,.001,max(.002,d-bias),p,ab/d));c;rayQueryInitialize(&r,world,RayDesc(1u,1u,.027,limit,eye(),ray));d";
		assert_eq!(without(s, false), none);
		assert_eq!(without(s, true), none.replace("RayDesc(5u,0u", "RayDesc(5u,mask"));
		let room = "rayQueryInitialize(&rq,world,RayDesc(1u,1u,begin,60.,p,way));";
		assert_eq!(without(room, false), room);
		let on = "rayQueryInitialize(&rq,world,RayDesc(1u,mask,h.t+.0007,reach,pos+n*.025,l));";
		assert_eq!(without(on, true), on);
		assert!(without(on, false).contains("RayDesc(1u,0u,"));
		assert_eq!(without("no rays", false), "no rays");
	}
}
