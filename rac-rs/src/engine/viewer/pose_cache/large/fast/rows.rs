//! One work list for independent row ranges across the current poses.
//! Each destination is exclusively owned. Only complete results are
//! published, in job order, after the last row and metal packet finish.
use super::{batch, enabled, fits, len, packed};
use crate::viewer::pose_cache::{Done, Form, Job, MobyClass, Posed, lean, schedule};
use crate::viewer::profile;
use rayon::prelude::*;
use std::sync::Arc;

type Point = [f32; 3];
type Palette = Vec<packed::Columns>;
// Keep the existing batch boundaries, including scalar remainders.
const STEP: usize = 4096;

enum Output {
    Ordinary(Option<Done>),
    Full { cols: Palette, body: Posed, metal: Option<Posed> },
    Lean { cols: Palette, body: Posed, pts: Vec<Point>, far: Vec<f32> },
}

enum Task<'a> {
    Ordinary(&'a Job, &'a Form, &'a mut Option<Posed>, &'a mut Option<Done>),
    Full(&'a MobyClass, &'a [packed::Columns], f32, usize, &'a mut [Point], &'a mut [Point]),
    Metal(&'a Job, &'a mut Option<Posed>),
    Corners(&'a [lean::Row], &'a mut [Point], &'a [packed::Columns], f32, &'a mut f32),
}

impl Task<'_> {
    fn run(self) {
        match self {
            Self::Ordinary(job, form, spare, done) => *done = Some(schedule::pose(job, form, spare, false)),
            Self::Full(class, cols, unit, first, p, n) => batch::write_rows(class, cols, unit, first, p, n),
            Self::Metal((_, class, mats), out) => *out = Some(rac_formats::anim::skin_metal(class, mats)),
            Self::Corners(src, dst, cols, unit, far) => *far = batch::corners(src, dst, cols, unit),
        }
    }
}

impl Output {
    fn stage((_, class, mats): &Job, form: &Form, spare: &mut Option<Posed>,
        shell: &mut Option<Vec<Point>>) -> Self {
        let n = len(class);
        let Some(old) = spare.as_ref() else { return Self::Ordinary(None) };
        if n < STEP || old.0.len() < n || old.1.len() < n || !enabled(class, form) {
            return Self::Ordinary(None);
        }
        let palette = || packed::palette(&mats[..mats.len().min(256)]);
        if let Some(f) = form {
            // Only a matching spare can leave untouched rows in place.
            // Special vertex consumers still use the ordinary scatter.
            let count = f.corners.rows.len();
            if !fits(old, n) || count < 256 || !f.extra.at.is_empty() || !class.metal.is_empty() {
                return Self::Ordinary(None);
            }
            let pts = shell.take().filter(|v| v.len() == count).unwrap_or_else(|| vec![[0.; 3]; count]);
            return Self::Lean { cols: palette(), body: spare.take().unwrap(), pts, far: vec![0.; count.div_ceil(STEP)] };
        }
        let mut body = spare.take().unwrap();
        body.0.truncate(n);
        body.1.truncate(n);
        Self::Full { cols: palette(), body, metal: None }
    }

    fn tasks<'a>(&'a mut self, job: &'a Job, form: &'a Form, spare: &'a mut Option<Posed>,
        work: &mut Vec<Task<'a>>) {
        let unit = job.1.scale / 1024.;
        match self {
            Self::Ordinary(done) => work.push(Task::Ordinary(job, form, spare, done)),
            Self::Full { cols, body, metal } => {
                let cols = cols.as_slice();
                for (i, (p, n)) in body.0.chunks_mut(STEP).zip(body.1.chunks_mut(STEP)).enumerate() {
                    work.push(Task::Full(&job.1, cols, unit, i * STEP, p, n));
                }
                if !job.1.metal.is_empty() { work.push(Task::Metal(job, metal)); }
            }
            Self::Lean { cols, pts, far, .. } => {
                let rows = &form.as_ref().unwrap().corners.rows;
                let cols = cols.as_slice();
                for ((src, dst), out) in rows.chunks(STEP).zip(pts.chunks_mut(STEP)).zip(far) {
                    work.push(Task::Corners(src, dst, cols, unit, out));
                }
            }
        }
    }

    fn finish(self, form: &Form) -> Done {
        match self {
            Self::Ordinary(done) => done.unwrap(),
            Self::Full { mut body, metal, .. } => {
                if let Some((pos, normals)) = metal {
                    body.0.extend(pos);
                    body.1.extend(normals);
                }
                (Arc::new(body), None)
            }
            Self::Lean { body, pts, far, .. } => {
                let reach = far.into_iter().fold(0f32, f32::max).sqrt();
                let shell = Arc::new(lean::Shell { pts, reach });
                (Arc::new(body), Some((form.as_ref().unwrap().clone(), shell)))
            }
        }
    }
}

pub(in crate::viewer::pose_cache) fn eval(jobs: &[Job], forms: &[Form], spares: &mut [Option<Posed>],
    shells: &mut [Option<Vec<Point>>]) -> Vec<Done> {
    let _span = profile::span("pose_rows");
    let mut output: Vec<_> = jobs.iter().zip(forms).zip(&mut *spares).zip(shells)
        .map(|(((job, form), spare), shell)| Output::stage(job, form, spare, shell)).collect();
    let mut work = Vec::with_capacity(jobs.len());
    for (((out, job), form), spare) in output.iter_mut().zip(jobs).zip(forms).zip(spares) {
        out.tasks(job, form, spare, &mut work);
    }
    if profile::on() {
        profile::span_add("pose_n_parts", work.len() as f32 * 1e-3);
        let rows: usize = work.iter().map(|task| match task {
            Task::Full(_, _, _, _, p, _) => p.len(),
            Task::Corners(src, ..) => src.len(),
            _ => 0,
        }).sum();
        profile::span_add("pose_n_rows", rows as f32 * 1e-3);
    }
    work.into_par_iter().with_max_len(1).for_each(Task::run);
    output.into_iter().zip(forms).map(|(out, f)| out.finish(f)).collect()
}
