//! Local skinned cosmetic. The game continues to own the class, skeleton, timing and equipped item.
//! The sparse auxiliary joints let ordinary CPU skinning and all shadow and mirror draws agree.
use super::spring::{Flex, Rig};
use rac_formats::{
	level::Texture,
	mesh::Mesh,
	mobies::{MobyClass, Skin},
};
use std::{
	io::{self, Read},
	sync::Arc,
};
type R<T> = io::Result<T>;
fn require(ok: bool) -> R<()> {
	if ok {
		Ok(())
	} else {
		Err(io::Error::new(io::ErrorKind::InvalidData, "invalid skinned cosmetic"))
	}
}
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
	fn bytes<const N: usize>(&mut self) -> R<[u8; N]> {
		let mut b = [0; N];
		self.0.read_exact(&mut b)?;
		Ok(b)
	}
	fn int(&mut self) -> R<usize> {
		Ok(u32::from_le_bytes(self.bytes()?) as usize)
	}
	fn floats<const N: usize>(&mut self) -> R<[f32; N]> {
		let mut a = [0.; N];
		for x in &mut a {
			*x = f32::from_le_bytes(self.bytes()?);
			require(x.is_finite())?;
		}
		Ok(a)
	}
	fn texture(&mut self) -> R<Texture> {
		let (w, h) = (self.int()?, self.int()?);
		require(w > 0 && h > 0 && w <= 4096 && h <= 4096 && 4 * w * h <= self.0.len())?;
		let mut rgba = vec![[0u8; 4]; w * h];
		self.0.read_exact(rgba.as_flattened_mut())?;
		Ok(Texture { w, h, rgba })
	}
}

struct Asset {
	extra: usize,
	rig: Rig,
	mesh: Mesh,
	skin: Vec<Skin>,
	maps: Vec<Texture>,
}
impl Asset {
	fn read(bytes: &[u8], slot: u32, base: &MobyClass) -> R<Self> {
		let mut r = Reader(bytes);
		require(&r.bytes::<8>()? == b"SKIN0002")?;
		let (joints, head, n, faces, tex, extra) = (r.int()?, r.int()?, r.int()?, r.int()?, r.int()?, r.int()?);
		require(joints == base.joints && joints < 256 && head < joints && extra <= 256 - joints)?;
		require((1..=450_000).contains(&n) && (1..=850_000).contains(&faces) && (1..=64).contains(&tex))?;
		let inv = r.floats::<12>()?;
		let mut flex = Vec::with_capacity(extra);
		for _ in 0..extra {
			let bone = r.int()?;
			let [side, weight] = r.floats()?;
			require(bone < joints && side.abs() == 1. && (0.0..=1.0).contains(&weight))?;
			flex.push(Flex { bone, side, weight });
		}
		let mut mesh = Mesh {
			name: format!("studio/{slot:x}"),
			positions: Vec::with_capacity(n),
			normals: Vec::with_capacity(n),
			uvs: Vec::with_capacity(n),
			faces: Vec::with_capacity(faces),
			strip_phase: Vec::new(),
			colours: Vec::new(),
			lit: None,
		};
		let mut skin = Vec::with_capacity(n);
		for _ in 0..n {
			let pos = r.floats::<3>()?;
			let normal = r.floats::<3>()?;
			let [u, v] = r.floats::<2>()?;
			let [a, b, c, material] = r.bytes()?;
			let weights = r.floats::<3>()?;
			require([a, b, c].iter().all(|&x| (x as usize) < joints + extra) && (weights.iter().sum::<f32>() - 1.).abs() < 0.001)?;
			require(pos.iter().all(|x| x.abs() < 50.) && (1..=31).contains(&material) && u.abs() < 3.9)?;
			// Only the studio vertex shader decodes the integer tag. The fractional UV stays on its island.
			mesh.positions.push(pos);
			mesh.normals.push(normal);
			mesh.uvs.push([u + 256. + 8. * f32::from(material), v]);
			skin.push(Skin {
				joints: [a, b, c],
				weights,
			});
		}
		for _ in 0..faces {
			let [k, a, b, c] = [r.int()?, r.int()?, r.int()?, r.int()?];
			require(k < tex && a < n && b < n && c < n)?;
			mesh.faces.push((slot + k as u32, [a as u32, b as u32, c as u32]));
		}
		let maps = (0..tex).map(|_| r.texture()).collect::<R<Vec<_>>>()?;
		require(r.0.is_empty())?;
		Ok(Self {
			extra,
			rig: Rig::new(joints, head, inv, flex),
			mesh,
			skin,
			maps,
		})
	}
}

#[derive(Default)]
pub struct Wardrobe {
    crc:u32,
	extra: usize,
	active: Option<(u32, u32, Rig)>,
}
impl Wardrobe {
	/// The live rig keeps its spring state across an unchanged costume.
	pub fn binding(&self) -> Option<(u32, u32, u32, usize, usize)> {
		self.active.as_ref().map(|(unit, look, rig)| (*unit, *look, self.crc, rig.joints, self.extra))
	}

	pub fn asset_bytes(file: &str) -> Option<usize> {
		let path = super::profile()?.dir.join(file);
		match crate::slim::size(&path) {
			Ok(size) => usize::try_from(size).ok(),
			Err(e) if e.kind() == io::ErrorKind::NotFound => Some(0),
			Err(_) => None,
		}
	}

    /// [P88 HELMET] The suit he wears (0 to 4).
    pub fn look(&self)->Option<u32> {self.active.as_ref().map(|a|a.1)}
    pub fn fingerprint(&self,unit:u32)->u32 {
        if self.active.as_ref().is_some_and(|a|a.0==unit){self.crc}else{0}
    }
	/// `unit` shows a body of the game again (a skin of the Special page, a suit without a file): it is no suit of ours any more. With the old
	/// suit's mark on it the live renderer refused the body, and the older one takes bright green paint for lamps.
	pub fn off(&mut self, unit: u32) {
		if self.active.as_ref().is_some_and(|a| a.0 == unit) {
			self.active = None;
			self.crc = 0;
		}
	}
	/// The caller supplies the neutral look ID and reserves the pack's texture slots.
	pub fn wear(&mut self, unit: u32, look: u32, slot: u32, class: &mut MobyClass, textures: &mut impl crate::viewer::gpu::plan64::TextureSet) -> bool {
		let Some(profile) = super::profile() else { return false };
		let path = profile.dir.join(format!("{look}.rskin"));
		let Ok(a) = crate::slim::read(&path).and_then(|b| {
            let asset=Asset::read(&b,slot,class)?;
            self.crc=crc32fast::hash(&b);
            Ok(asset)
        }) else {
			eprintln!("studio: skipped incompatible costume {}", path.display());
			return false;
		};
		let (n, f) = (a.mesh.positions.len(), a.mesh.faces.len());
		if !matches!(self.active,Some((id,k,_)) if id==unit && k==look) {
			eprintln!(
				"studio: costume {look} on {unit:#x}, {n} vertices {f} triangles, {} local maps",
				a.maps.len()
			);
			self.extra = a.extra;
			self.active = Some((unit, look, a.rig));
		}
		for (i, t) in a.maps.into_iter().enumerate() {
			textures.ensure(slot + i as u32, t);
		}
		class.mesh = a.mesh;
		class.skin = a.skin;
		class.normals.clone_from(&class.mesh.normals);
		class.colour_start = n;
		class.second_last_start = n;
		class.last_start = n;
		class.glow = 0;
		class.metal.clear();
		class.flat.clear();
		true
	}
	pub fn pose(&mut self, id: u32, time: f64, xyz: [f32; 3], axes: [[f32; 3]; 3], mats: &Arc<Vec<[f32; 12]>>) -> Arc<Vec<[f32; 12]>> {
		if let Some((unit, _, rig)) = &mut self.active {
			if *unit == id && mats.len() == rig.joints {
				return rig.extend(time, xyz, axes, mats);
			}
		}
		mats.clone()
	}
}
