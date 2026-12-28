//! Which lamps of a pixel get a shadow ray. The program sent its few rays to the first lamps of the list and let every further lamp shine
//! through walls: pale patches with hard borders wherever a wall stands between a floor and many lamps, and another set of lamps with every
//! turn of the surface. Now the rays go to the lamps that would give the pixel the most, and what is left without a ray gives only the share
//! of its light that the tested ones have here. All steps between the two are gradual, and a pixel with no more lamps than rays stays as it
//! was. The switch is `space[5].x` (frame_words.rs).
//!
//! A ray ends one lamp radius before the lamp, so that the lamp's own body does not hide it; a wall inside that radius was missed. `space[5].y`:
//! 1 = the ray goes on to the lamp for whoever stands behind a lamp that has a direction (its back lies on that wall), 2 = for everybody.
use crate::Renderer;

const AT: usize = crate::frame_words::LAMP_RAYS.at();

impl Renderer {
	/// Every frame. False = the rays go to the first lamps of the list, all others shine through walls.
	pub fn set_lamp_order(&mut self, on: bool, through: f32) {
		self.params[AT] = f32::from(on as u8);
		self.params[AT + 1] = through;
	}
}

const LOOP: &str = " for(var j=0u;j<q.y;j++){\n";
const RATE: &str = "  let rating=power*(factor+min(2.5,lobe*max(fresnel.x,max(fresnel.y,fresnel.z))));\n";
const BLOCKED: &str = "if(!openLamps && rayQueryGetCommittedIntersection(&rq).kind!=0u){";
const GLOSS: &str = "\n  result.specular+=light*";

/// After every step that writes `fn lamps`. A program of another shape is left alone, with a line in the log.
pub(super) fn surface(s: &mut String) {
	if s.contains("fn e28row(") { return; }
	let Some(at) = s.find("fn lamps(") else { return };
	let end = at + s[at..].find("\n}").expect("end of the lamps");
	match body(&s[at..end]) {
		Some(mut new) => {
			if crate::lamp_cells::rank::enabled() {
				crate::lamp_cells::rank::shader(s, &mut new);
			}
			s.replace_range(at..end, &new);
		}
		None => eprintln!("lamp rays: a light program has another shape, its lamps stay in the order of the list"),
	}
}

// Keep the first rating without a ray in straight-line registers. This
// is the same stable insertion order. It never changes the order in which
// lamp colours are accumulated, even when two contributions tie.
fn fixed_rank(old: &str) -> Option<String> {
	use crate::tier::{self, Tier};
	let last = match tier::current() { Tier::High => 5, Tier::Medium => 3, Tier::Low => 1 };
	let mut vars = String::new();
	let mut insert = String::new();
	for i in 0..=last {
		vars += &format!(" var rank{i}=0.;\n");
		insert += &format!("  let prev{i}=rank{i};if(s>prev{i}){{rank{i}=s;s=prev{i};}}\n");
	}
	let (head, rest) = old.split_once(" var top=array<f32,6>(0.,0.,0.,0.,0.,0.);")?;
	let (score, end) = rest.split_once("  if(rating<=top[most])")?;
	if !end.contains("return top[most];") { return None; }
	// The second loop only consults the threshold for lamps inside 88m.
	// Power is nonnegative here. The rating is bounded by the saturated
	// incidence (<=1) plus a capped highlight (<=2.5). Leave roundoff slack.
	let score = score.replace("  let vr=dot(b.xyz,mirrorDir);",
		&format!("  if(power*3.51<rank{last}){{continue;}}\n  let vr=dot(b.xyz,mirrorDir);"));
	Some(format!("{head} if(!(distance(pos,eye())<88.)){{return 0.;}}\n{vars}{score}  if(!(rating>rank{last})){{continue;}}\n  var s=rating;\n{insert} }}\n return rank{last};\n}}\n"))
}

fn body(old: &str) -> Option<String> {
	let mut s = old.to_owned();
	let mut one = |from: &str, to: &str| (s.matches(from).count() == 1).then(|| s = s.replacen(from, to, 1));
	one("if(rays<i32(budget(5.,3.,1.)) && rating>.025 && distance(pos,eye())<88.){", include_str!("../lamp_budget_test.wgsl").trim_end())?;
	one("length(wRay)-max(.11,b.w)", "length(wRay)-select(max(.11,b.w),.11,cam.space[5].y>1.5||(cam.space[5].y>.5&&face.w!=0.&&aim<.1))")?;
	one(BLOCKED, &format!("{BLOCKED}open=0.;"))?;
	one("  let light=power*e.rgb*attenuation;\n", include_str!("../lamp_budget_light.wgsl"))?;
	one("  result.diffuse+=light*factor;\n", "  result.diffuse+=light*factor;rest.diffuse+=blind*factor;\n")?;
	one("\n return result;", "\n if(asked>0.){let share=mix(.055,1.,seen/asked);result.diffuse+=rest.diffuse*share;result.specular+=rest.specular*share;}\n else{result.diffuse+=rest.diffuse;result.specular+=rest.specular;}\n return result;")?;
	let at = s.find(GLOSS)? + GLOSS.len();
	let gloss = s[at..].split_once(";\n")?.0.to_owned();
	s.insert_str(at + gloss.len() + 1, &format!("rest.specular+=blind*{gloss};"));
	// The strength of the first lamp that gets no ray, by the very text that rates them.
	let from = s.find(LOOP)?;
	let rate = s[from..].split_once(RATE)?.0.to_owned() + RATE;
	let mut bar = include_str!("../lamp_budget_bar.wgsl").replace("RATE\n", &rate);
	if std::env::var("RAC_STATIC_TIER").as_deref() == Ok("1")
		&& std::env::var("RAC_LAMP_RANK").as_deref() == Ok("1")
	{
		bar = fixed_rank(&bar).unwrap_or(bar);
	}
	let head = " var rays=0;\n";
	(s.matches(head).count() == 1).then(|| s = s.replacen(head, include_str!("../lamp_budget_head.wgsl"), 1))?;
	Some(bar + &s)
}
