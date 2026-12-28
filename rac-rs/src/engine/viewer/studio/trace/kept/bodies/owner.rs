//! A weak handle keeps the allocation unique without keeping the mesh
//! alive. Arc::make_mut must dissociate it before changing the topology.
use crate::viewer::{pose_cache::{lean::Form, rays::Rays}, studio::casting::Hull};
use rac_formats::mobies::MobyClass;
use std::sync::Weak;

#[derive(Clone)]
pub(in crate::viewer::studio::trace) enum Owner {
    Borrowed,
    Class(Weak<MobyClass>),
    Shell(Weak<Form>),
    Sampled(Weak<Rays>, usize),
    Hull(Weak<Hull>, usize),
}

impl Owner {
    // Distinct classes have always forced a miss. Different shell handles
    // can still carry identical triangles, so compare those as before.
    pub(super) fn topology(&self, next: &Self) -> Option<bool> {
        match (self, next) {
            (Self::Class(a), Self::Class(b)) => Some(a.ptr_eq(b)),
            (Self::Shell(a), Self::Shell(b)) if a.ptr_eq(b) => Some(true),
            (Self::Sampled(a, _), Self::Sampled(b, _)) if a.ptr_eq(b) => Some(true),
            (Self::Hull(a, _), Self::Hull(b, _)) if a.ptr_eq(b) => Some(true),
            _ => None,
        }
    }

    // Only a completed row certifies that all sample indices were valid.
    // The sample list belongs to the pinned owner, the pose never does.
    pub(super) fn samples_valid(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Sampled(a, n), Self::Sampled(b, m)) => n <= m && a.ptr_eq(b),
            (Self::Hull(a, n), Self::Hull(b, m)) => n <= m && a.ptr_eq(b),
            _ => false,
        }
    }
}

impl super::Bodies {
    // When the camera changes the order, a full row hit is impossible.
    // The previous submission can still certify a shell's local indices.
    // Search only a short neighbourhood and never reuse a pose or a base.
    pub(in crate::viewer::studio::trace) fn validated(
        &self, previous: &Self, owner: &Owner, points: usize,
    ) -> (bool, bool) {
        if !self.arrive || matches!(owner, Owner::Borrowed | Owner::Class(_)) {
            return (false, false);
        }
        let start = self.used.saturating_sub(4).min(previous.used);
        let end = (self.used + 5).min(previous.used);
        let rows = self.rows.get(self.used).into_iter().chain(&previous.rows[start..end]);
        for row in rows {
            if row.owner.topology(owner) == Some(true) {
                return (row.owner.samples_valid(owner), row.points.len() <= points);
            }
        }
        (false, false)
    }
}
