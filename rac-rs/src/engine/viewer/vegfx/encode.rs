//! Encoding a vegetation cell list in source order.
use super::*;

impl VegFx {
	/// In the level pass, after the shrubs.
	pub(in crate::viewer) fn encode(&self, pass: &mut wgpu::RenderPass, scene: &Scene) {
		let Some(plan) = self.plan.as_ref().filter(|_| !self.draws.is_empty()) else { return };
		pass.set_bind_group(3, &self.ubind, &[]);
		pass.set_vertex_buffer(0, plan.vbuf.slice(..));
		pass.set_vertex_buffer(1, plan.inst.slice(..));
		pass.set_index_buffer(plan.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		let mut cur: Option<u8> = None;
		// All variants share a bind group layout. Distinguish the white group
		// (Some(None)) from an unbound slot at the start of this encode.
		let trim = crate::devtune::f32("plant_trim", 0.) > 0.5;
		let mut last = None;
		let mut compacted = false;
		let (plain, packed, clumps) = self.pipes.fls();
		// The root stream and the transform stream use the same first_instance.
		// A partial dispatch, reserve overflow or missing kit uses the source path.
		let complete = self.motion.is_some() && plan.kit.as_ref()
			.is_some_and(|k| k.packed.len() == motion::Motion::count(plan) as usize && !k.packed.is_empty());
		let [blade, mesh, leaf] = if complete && let (Some(pipes), Some(m)) = (clumps, &self.motion) {
			pass.set_vertex_buffer(2, m.data.slice(16..));
			pipes
		} else { plain };
		let blade = if complete { packed.as_ref().unwrap_or(blade) } else { blade };
		for (j, &(m, first, n)) in self.draws.iter().enumerate() {
			let model = &plan.models[m as usize];
			if cur != Some(model.kind) {
				pass.set_pipeline(match model.kind {
					KIND_MESH => mesh,
					KIND_LEAF => leaf,
					_ => blade,
				});
				cur = Some(model.kind);
			}
			for &(bind, start, count) in &model.subs {
				let group = match bind {
					Some(i) => match scene.bind_groups.get(i) {
						Some(g) => g,
						None => continue,
					},
					None => &plan.white,
				};
				if !trim || last != Some(bind) {
					pass.set_bind_group(1, group, &[]);
					last = Some(bind);
				}
				if let Some(o) = &self.occlusion {
                    if o.draw(pass,j,first) {compacted=true;continue;}
                    if !trim || compacted {
                        pass.set_vertex_buffer(1, plan.inst.slice(..));
                        compacted=false;
                    }
                }
                pass.draw_indexed(start..start + count, 0, first..first + n);
			}
		}
	}
}
