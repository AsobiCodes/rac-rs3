//! An owned GPU snapshot of the caller's current posed, Z-up mesh. No asset paths or item ids.
use super::Stage;
use crate::{fmv::present::QueueWrites, level::Texture, mesh::Mesh};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use wgpu::util::DeviceExt;
#[path = "reshape.rs"]
mod reshape;
#[path = "shape.rs"]
mod shape;
use rayon::prelude::*;

pub struct Subject {
	pub(crate) half_height: f32,
	/// [P86 UI] How far it can grow to fill the frame; its middle and size; its vertices, for a subject that moves (reshape.rs).
	pub(crate) fill: f32,
	portrait_step: Option<crate::ui::orbit::live::Step>,
	centre: [f32; 3],
	radius: f32,
	verts: Vec<[f32; 12]>,
	vertices: wgpu::Buffer,
	indices: wgpu::Buffer,
	groups: Vec<(Range<u32>, Option<wgpu::BindGroup>)>,
}

impl Subject {
	/// Upload once per model or pose change. Supply a texture per face key, or baked
	/// colours for untextured models. Reject broken meshes before allocating on the GPU.
	pub fn upload(stage: &Stage, device: &wgpu::Device, q: &dyn QueueWrites, mesh: &Mesh, pages: &HashMap<u32, Texture>) -> Option<Self> {
		let _span = crate::viewer::profile::span("ui_subject");
		let quick = mesh.faces.len() >= 512 && crate::devtune::f32("orbit_mesh", 0.) > 0.5;
		let (groups, lo, hi, normals, used) = if quick {
			let shape::Shape { groups, lo, hi, fallback, used } = shape::prepare(mesh)?;
			(groups, lo, hi, fallback, Some(used))
		} else {
			let mut groups = BTreeMap::<u32, Vec<u32>>::new();
			let mut lo = [f32::INFINITY; 3];
			let mut hi = [f32::NEG_INFINITY; 3];
			let mut normals = vec![[0_f32; 3]; mesh.positions.len()];
			for &(id, face) in &mesh.faces {
				let [i, j, k] = face.map(|v| v as usize);
				let p = mesh.positions.get(i)?;
				let a = mesh.positions.get(j)?;
				let b = mesh.positions.get(k)?;
				let u = [0, 1, 2].map(|n| a[n] - p[n]);
				let v = [0, 1, 2].map(|n| b[n] - p[n]);
				for index in [i, j, k] {
					for n in 0..3 {
						let x = mesh.positions[index][n];
						if !x.is_finite() {
							return None;
						}
						lo[n] = lo[n].min(x);
						hi[n] = hi[n].max(x);
						let (s, t) = ((n + 1) % 3, (n + 2) % 3);
						normals[index][n] += u[s] * v[t] - u[t] * v[s];
					}
				}
				groups.entry(id).or_default().extend(face);
			}
			(groups, lo, hi, normals, None)
		};
		let centre = [0, 1, 2].map(|n| (hi[n] + lo[n]) * 0.5);
		let offset = |i: usize| [0, 1, 2].map(|n| mesh.positions[i][n] - centre[n]);
		let distance = |&i: &u32| offset(i as usize).iter().map(|x| x * x).sum::<f32>();
		let radius = if let Some(used) = &used {
			used.iter().map(distance).fold(0., f32::max)
		} else {
			groups.values().flatten().map(distance).fold(0., f32::max)
		}.sqrt();
		if !radius.is_finite() || radius <= f32::EPSILON {
			return None;
		}
		let source = if normals.is_empty() { &mesh.normals[..mesh.positions.len()] } else { &normals[..] };
		let assemble = |(i, fallback): (usize, &[f32; 3])| {
				let [x, y, z] = offset(i).map(|p| p / radius);
				let [nx, ny, nz] = *mesh.normals.get(i).unwrap_or(fallback);
				let [u, v] = mesh.uvs.get(i).copied().unwrap_or_default();
				// A corner of a window with a liquid behind it (viewer/liquid.rs `mark`): the place in it, its look above 8.
				if let Some(&[r, g, b, look]) = mesh.colours.get(i).filter(|c| c[3] > crate::viewer::liquid::MARK) {
					return [x, z, -y, nx, nz, -ny, u, v, r, g, b, 8. + look - crate::viewer::liquid::MARK];
				}
				let [r, g, b, a] = mesh.colours.get(i).copied().unwrap_or([128.; 4]).map(|v| (v / 128.).clamp(0., 2.));
				// The studio stores a material index above the ordinary UV range.
				// Plated surfaces use the texture as curvature/AO data, not albedo.
				if (260.0..509.0).contains(&u) {
					let k = ((u - 256.) / 8.).round() as usize;
					let local = u - 256. - k as f32 * 8.;
					if let Some(rgb) = k.checked_sub(19).and_then(|i| super::style::PLATED.get(i)) {
						let [r, g, b] = rgb.map(|c| c as f32 / 255.);
						return [x, z, -y, nx, nz, -ny, local, v, r, g, b, -1.];
					}
					return [x, z, -y, nx, nz, -ny, local, v, r, g, b, a];
				}
				// [P86 UI] A fixed finish of detailed equipment: its colour from the material library, the stage's own metal.
				if let Some(([r, g, b], material)) = super::finish::of([u, v]) {
					return [x, z, -y, nx, nz, -ny, -4096., material, r, g, b, 1.];
				}
				[x, z, -y, nx, nz, -ny, u, v, r, g, b, a]
		};
		let verts: Vec<[f32; 12]> = if quick && source.len() >= 8192 && crate::viewer::bgpool::local_frame_threads() >= 2 {
			source.par_iter().enumerate().with_min_len(4096).map(assemble).collect()
		} else { source.iter().enumerate().map(assemble).collect() };
		let mut indices = Vec::with_capacity(if quick { mesh.faces.len() * 3 } else { 0 });
		let mut batches = Vec::new();
		for (id, faces) in groups {
			let start = indices.len() as u32;
			indices.extend(faces);
			let texture = if let Some(t) = pages.get(&id) {
				Some(stage.upload_page(device, q, t)?)
			} else {
				None
			};
			batches.push((start..u32::try_from(indices.len()).ok()?, texture));
		}
		let buffer = |contents, usage| {
			device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
				label: Some("stage mesh"),
				contents,
				usage,
			})
		};
		Some(Self {
			half_height: (hi[2] - lo[2]) * 0.5 / radius,
			fill: reshape::fill(&verts, used.as_deref().unwrap_or(&indices)),
			portrait_step: None,
			centre,
			radius,
			vertices: buffer(bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST),
			indices: buffer(bytemuck::cast_slice(&indices), wgpu::BufferUsages::INDEX),
			groups: batches,
			verts,
		})
	}

	pub(super) fn portrait(&self) -> Option<(&crate::ui::orbit::live::Step, [f32; 4])> {
		let step = self.portrait_step.as_ref()?;
		let [x, y, z] = [0, 1, 2].map(|i| (step.0.shift[i] - self.centre[i]) / self.radius);
		Some((step, [x, y, z, step.0.scale / self.radius]))
	}

	pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, white: &wgpu::BindGroup) {
		pass.set_vertex_buffer(0, self.vertices.slice(..));
		pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
		// The filtered reflection is derived from the resolved color layer.
		let instance = 1;
		{
			for (range, material) in &self.groups {
				pass.set_bind_group(1, material.as_ref().unwrap_or(white), &[]);
				pass.draw_indexed(range.clone(), 0, instance..instance + 1);
			}
		}
	}
}
