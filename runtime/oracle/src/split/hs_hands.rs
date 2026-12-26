//! Stand-in for the feature `split`: the speed hands are rewrites of R&C1 functions and stay out of the public R&C3 exe.
pub fn reloc_all() -> Vec<&'static crate::hs_reloc::RelocHand> {
    Vec::new()
}
