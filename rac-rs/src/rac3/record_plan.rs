use rac_engine::viewer::pair_plan::{Plan, Prepared};

struct RecordPlan {
	old: Arc<Vec<MobyRec>>,
	new: Arc<Vec<MobyRec>>,
	steps: Plan<Prepared<Entry>>,
}
impl RecordPlan {
	fn new(old: Arc<Vec<MobyRec>>, new: Arc<Vec<MobyRec>>, ca: &mut Cache, cb: &mut Cache) -> Self {
		let steps = Plan::build(
			&old,
			&new,
			key,
			|_| true,
			true,
			|a, b| {
				let turned = (0..3).any(|r| dot(a.rows[r], b.rows[r]) < SNAP_TURN * len(a.rows[r]) * len(b.rows[r]));
				near(a.pos, b.pos) && !turned
			},
		)
		.prepare(|i, j| {
			let (x, y) = (&old[i], &new[j]);
			Prepared::new(ca.of(x), cb.of(y), &x.pose, &y.pose)
		});
		Self { old, new, steps }
	}
	fn draw(&self, t: f32) -> Arc<Vec<MobyRec>> {
		Arc::new(self.steps.draw(&self.old, &self.new, |x, y, p| prepared_moby(x, y, t, p)))
	}
}
#[cfg(test)]
fn blend_list(a: &[MobyRec], b: &[MobyRec], t: f32, ca: &mut Cache, cb: &mut Cache) -> Vec<MobyRec> {
	Arc::unwrap_or_clone(RecordPlan::new(Arc::new(a.to_vec()), Arc::new(b.to_vec()), ca, cb).draw(t))
}

#[cfg(test)]
fn moby(a:&MobyRec,b:&MobyRec,t:f32,ca:&mut Cache,cb:&mut Cache)->MobyRec {
    blend_list(std::slice::from_ref(a),std::slice::from_ref(b),t,ca,cb).remove(0)
}
