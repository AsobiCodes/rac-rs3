//! World meshes the game's CPU sends itself. The GS capture hands every depth-tested triangle over that no VU1 program drew
//! (`gsfull/zlayer.rs`), among them pieces of the level: fading ties and shrubs and the flat far pictures of shrubs. The scene pass
//! draws those instances itself at every distance, so the captured copy lay over its own instance, after the scene's light and haze
//! (dark leaves and stones among pale ones). Here such a triangle is known by its texels (a world texture of the level) and its
//! place (inside an instance that uses this texture), and leaves the layers when the scene pass has the whole instance.
use super::WorldTri;
use crate::gsfull::layer_tris::{original, picture};
use crate::level::Texture;
use crate::viewer::Gpu;
use std::collections::HashMap;

/// What a picture belongs to: a world texture (bare key) or the far picture of a shrub class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Owner {
	Texture(u32),
	Far(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece {
	Tie(usize),
	Shrub(usize),
}

/// The instances of an owner: the small ones by the cells their reach touches, the big ones in one list.
#[derive(Default)]
struct Users {
	cells: HashMap<(Owner, [i32; 3]), Vec<(Piece, [f32; 3], f32)>>,
	big: HashMap<Owner, Vec<(Piece, [f32; 3], f32)>>,
}
const CELL: f32 = 16.0;
/// The layers lie a little nearer to the eye than the mesh (`Projection::unproject`): 0.15 m and 0.2 %.
const SLACK: f32 = 0.75;

impl Users {
	fn add(&mut self, o: Owner, x: (Piece, [f32; 3], f32)) {
		let reach = x.2 + SLACK;
		if reach > 1.5 * CELL { self.big.entry(o).or_default().push(x); return; }
		let (a, b) = (x.1.map(|v| ((v - reach) / CELL).floor() as i32), x.1.map(|v| ((v + reach) / CELL).floor() as i32));
		for i in a[0]..=b[0] { for j in a[1]..=b[1] { for k in a[2]..=b[2] { self.cells.entry((o, [i, j, k])).or_default().push(x); } } }
	}
}

#[derive(Default)]
pub struct Boards {
	owners: HashMap<u64, Vec<Owner>>,
	/// Layer texture id -> its picture, if it is one of them (each texture is hashed once).
	seen: HashMap<u64, Option<u64>>,
	/// The instances that use a texture or own a far picture, with their centre and reach. Built at the first use.
	users: Option<Users>,
	/// The new meshes that stand in the place of ties and shrubs whose own faces the scene layers took out.
	#[cfg(feature = "scene-winner")]
	stands: Option<crate::viewer::gpu::p5::Stands>,
}

impl Boards {
	pub fn new(textures: &HashMap<u32, Texture>, chains: &HashMap<u32, Vec<Texture>>) -> Self {
		let mut owners: HashMap<u64, Vec<Owner>> = HashMap::new();
		let all = textures.iter().map(|(&k, t)| (Owner::Texture(crate::viewer::shrubs::bare_key(k)), t))
			.chain(chains.iter().flat_map(|(&c, l)| l.iter().map(move |t| (Owner::Far(c), t))));
		for (o, t) in all {
			let c = owners.entry(picture(t)).or_default();
			if !c.contains(&o) { c.push(o); }
		}
		Self { owners, ..Default::default() }
	}
}

impl Gpu {
	/// Per triangle: false = a piece of a tie or shrub that the scene pass draws whole.
	pub fn keep_layers(&mut self, field: u64, eye: [f32; 3], tris: &[WorldTri]) -> Vec<bool> {
		let mut keep = vec![true; tris.len()];
		#[cfg(feature = "scene-winner")]
		{
			let Some(stage) = self.metalenv.studio.winner.as_ref().filter(|s| s.active()) else { return keep };
			let Some(scene) = self.scene.as_mut() else { return keep };
			let mut boards = std::mem::take(&mut scene.boards);
			if boards.seen.len() > 512 { boards.seen.clear(); }
			let users = boards.users.get_or_insert_with(|| scene.board_users());
			let stands = boards.stands.get_or_insert_with(|| scene.p5.as_ref().map(|l| l.stands()).unwrap_or_default());
			let shown = |s: &(u32, u32)| scene.p5.as_ref().is_some_and(|l| l.stand_shown(s, eye));
			// An instance without draws: left out only if a new mesh made for it is drawn from here.
			let taken = |list: Option<&Vec<(u32, u32)>>| if list.is_some_and(|l| l.iter().any(shown)) { "" } else { "no mesh" };
			let log = std::env::var_os("RAC_BOARD_LOG").is_some() && field % 20 == 0;
			for (t, keep) in tris.iter().zip(&mut keep).filter(|(t, _)| !t.effect && !t.additive) {
				let id = *boards.seen.entry(t.id).or_insert_with(|| Some(original(t.id, &t.tex)).filter(|p| boards.owners.contains_key(p)));
				let mid: [f32; 3] = std::array::from_fn(|k| (t.pos[0][k] + t.pos[1][k] + t.pos[2][k]) / 3.0);
				let found = id.and_then(|p| nearest(users, &boards.owners[&p], mid));
				let why = match found {
					Some(Piece::Tie(i)) => {
						let r = scene.tie_ranges[i][0].clone();
						if r.is_empty() { taken(stands.ties.get(&i)) } else { r.map(|k| stage.coverage.tie(&scene.tie_draws[k as usize]).1).find(|w| !w.is_empty()).unwrap_or("") }
					}
					Some(Piece::Shrub(i)) => {
						let r = scene.shrub_ranges[i].0.clone();
						if r.is_empty() { taken(stands.shrubs.get(&i)) } else { r.map(|k| stage.coverage.shrubs.get(k).copied().unwrap_or("no record")).find(|w| !w.is_empty()).unwrap_or("") }
					}
					None => "no instance",
				};
				// No instance, or one the scene took out without a mesh of its own: is one of this size drawn at the very spot?
				let why = if id.is_some() && matches!(why, "no instance" | "no mesh") {
					let (c, size) = span(&t.pos);
					let far = (0..3).map(|k| (c[k] - eye[k]).powi(2)).sum::<f32>().sqrt();
					if !stands.near(c, size, 0.6 * size + SLACK + 0.004 * far).any(shown) { why }
					else if crate::devtune::f32("boards_spot", 1.0) > 0.5 { "" } else { "spot" }
				} else { why };
				if log {
					eprintln!("board: field {field} tex {:x} {}x{} owner {:?} piece {found:?} why '{why}' span {:.1?} mid {mid:.1?} col {:.2?}", t.id, t.tex.w, t.tex.h, id.map(|p| &boards.owners[&p]), span(&t.pos), t.col[0]);
				}
				*keep = !why.is_empty();
			}
			scene.boards = boards;
		}
		keep
	}
}

/// The instance of one of the owners that holds the place: the one whose centre is nearest for its size.
fn nearest(users: &Users, owners: &[Owner], p: [f32; 3]) -> Option<Piece> {
	let cell = p.map(|v| (v / CELL).floor() as i32);
	let all = owners.iter().flat_map(|o| [users.cells.get(&(*o, cell)), users.big.get(o)]).flatten().flatten();
	all.map(|(piece, c, r)| (piece, (0..3).map(|k| (p[k] - c[k]).powi(2)).sum::<f32>().sqrt() / (r + SLACK)))
		.filter(|x| x.1 <= 1.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| *x.0)
}

/// Centre and half length of the longest edge: the middle and size of the quad this triangle is a half of.
fn span(p: &[[f32; 3]; 3]) -> ([f32; 3], f32) {
	let all = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
		let half = (0..3).map(|k| (p[a][k] - p[b][k]).powi(2)).sum::<f32>().sqrt() * 0.5;
		(std::array::from_fn(|k| (p[a][k] + p[b][k]) * 0.5), half)
	});
	all.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or_default()
}

#[cfg(feature = "scene-winner")]
impl crate::viewer::Scene {
	fn board_users(&self) -> Users {
		let mut out = Users::default();
		let keys = |v: Option<&[u32]>| v.unwrap_or(&[]).iter().map(|&k| Owner::Texture(crate::viewer::shrubs::bare_key(k))).collect::<std::collections::HashSet<_>>();
		for (i, c) in self.tie_cull.iter().enumerate() {
			for o in self.tie_vranges[i].iter().flat_map(|r| keys(self.tie_vkey.get(r.clone()))).collect::<std::collections::HashSet<_>>() {
				out.add(o, (Piece::Tie(i), c.centre, c.radius));
			}
		}
		for (i, c) in self.shrub_cull.iter().enumerate() {
			let mut own = keys(self.shrub_vkey.get(self.shrub_ranges[i].1.clone()));
			own.extend(self.shrub_bb[i].as_ref().map(|b| Owner::Far(b.class_id)));
			for o in own { out.add(o, (Piece::Shrub(i), c.centre, c.radius)); }
		}
		out
	}
}
