//! [PC] [b76 SY] R&C3's update check: the engine's (`engine/update_check.rs`) with R&C3's facts. OFF until R&C3 has a public release:
//! `ENABLED` is false, so a player's start never asks anything; only RAC_TEST_UPDATE_BASE (a local fake release answer) switches it on.
use rac_engine::update_check::Spec;

/// Not confirmed by the player: the repository name is a placeholder until R&C3 has a release.
pub(crate) const REPO: &str = "AsobiCodes/rac-rs3";
/// Flip to true with the first release (setup.ps1 `-Game rac3` and a VERSION file must exist then).
pub(crate) const ENABLED: bool = false;

pub(crate) const SPEC: Spec = Spec { repo: REPO, state_env: "RAC3_STATE", enabled: ENABLED, linux_notice: crate::update_notice_linux::start };

/// Called by `main` before anything else starts. True = leave at once (the update window took over).
pub(crate) fn at_start() -> bool {
	rac_engine::update_check::at_start(&SPEC)
}
