//! The film shader paints waters of its own far off, where the ground lies under a plane (a lagoon, a canal, a salt lake). Where the
//! fast renderer draws the lake itself, the depth the film reads IS that lake, two pixels above its plane (`seal_source`,
//! host26_40/src/ordered.rs), but the painted water adds its waves to the depth before it asks whether ground lies under it: its wave
//! tops came up through our lake as pale patches, more or fewer with each picture's shift of the upscaler, so the lake flickered.
//! Here the painted water keeps away from every pixel that lies on our lake; everywhere else it stays as it was.
//! p.gi3.z = height of our lake, p.gi3.w = 1 while there is one, p.cam[2].w and p.cam[3].w = its corners in whole metres (post.rs): shallow
//! water of the shader beside it, whose ground lies near the same height, is not ours. `RAC_TUNE` own_lake=0: as before.

const TEXT: &str = r#"
// Does this pixel lie on the lake the fast renderer drew? up = how far over its plane, foot = size of a pixel there.
fn own_lake(uv:vec2f,z:f32)->bool {
    if(p.gi3.w<.5 || p.cam[0].z<=p.gi3.z+.01 || sky(z)){return false;}
    let beam=p.cam[1].xyz+(uv.x*2.-1.)*p.cam[2].xyz+(1.-2.*uv.y)*p.cam[3].xyz;
    let at=p.cam[0].xy+z*beam.xy;
    let low=vec2f(floor(p.cam[2].w/4096.),p.cam[2].w%4096.)-2048.;
    let high=vec2f(floor(p.cam[3].w/4096.),p.cam[3].w%4096.)-2048.;
    if(any(at<low-1.) || any(at>high+1.)){return false;}
    let up=p.cam[0].z+z*beam.z-p.gi3.z;
    let foot=p.proj.y*2.*p.size.w*z;
    return up>-.06-2.*foot && up<.06+10.*foot;
}
"#;

pub(super) fn film(mut code: String) -> String {
	let mut found = 0;
	for paint in ["ct_riverside(v.uv,z,scene)", "ht_lagoon(v.uv,z,scene)", "at_salt_pan(v.uv,z,scene)"] {
		let line = format!("{{scene={paint};}}");
		if code.matches(&line).count() != 1 {
			eprintln!("studio: own lake: not in this look: {paint}");
			continue;
		}
		code = code.replacen(&line, &format!("{{if(!own_lake(v.uv,z)){{scene={paint};}}}}"), 1);
		found += 1;
	}
	if found > 0 {
		code.push_str(TEXT);
	}
	code
}

/// p.gi3.zw, p.cam[2].w and p.cam[3].w of a picture whose own lake (`water_box`) stands there; the open sea has no such plane.
pub(in crate::viewer) fn row(lake: Option<[f32; 6]>) -> [f32; 4] {
	// Two whole numbers in one: twelve bits each, a float holds 24.
	let corner = |x: f32, y: f32| (x.clamp(-2048., 2047.) + 2048.) * 4096. + y.clamp(-2048., 2047.) + 2048.;
	match lake {
		Some(b) if b[0] > -1.0e5 && crate::devtune::f32("own_lake", 1.) > 0.5 => [b[2], 1., corner(b[0].floor(), b[1].floor()), corner(b[3].ceil(), b[4].ceil())],
		_ => [0.; 4],
	}
}
