//! [PC] The date on the saves: a player's game reads the PC's real date and time, a test the fixed zero clock.
//!
//! Every save stores what sceCdReadClock says. Without a real clock that is zeros, and the save list shows "95.00.00". The oracle can
//! give the real one (`ee_oracle::clock`: Japan time with the PC's time zone and summer time, as a PS2 does it); R&C1 and R&C2 switch
//! it on the same way (rac1/retail/console_clock.rs, rac2/real_clock.rs). Scripted runs keep the zero clock, so their memory never
//! depends on the day. `RAC_REAL_CLOCK=1` / `0` forces either.

/// One of these set = a scripted run (as is every `RAC_TEST_..`).
const SCRIPTED: [&str; 10] = ["RAC3_STATE", "RAC3_PAD", "RAC3_CAPTURE_FIELDS", "RAC3_TEST_ARGS", "RAC3_QLOAD_AT", "RAC3_QSAVE_AT", "RAC3_TRAVEL", "RAC3_RAMHASH", "RAC3_EMU_FIELDS", "RAC_SHOT_FRAMES"];

/// `child`: the game a quick load starts goes on with the player's session, its RAC3_STATE is their own save.
fn wanted(force: Option<&str>, names: &[String], scripted: bool, child: bool) -> bool {
	match force {
		Some("1") => true,
		Some("0") => false,
		_ => !scripted && !names.iter().any(|k| (SCRIPTED.contains(&k.as_str()) && !(child && k == "RAC3_STATE")) || k.starts_with("RAC_TEST_")),
	}
}

/// Before the machine is made. `scripted`: the command line or the test server drives the run.
pub(crate) fn init(scripted: bool, child: bool) {
	let names: Vec<String> = std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
	let real = wanted(std::env::var("RAC_REAL_CLOCK").ok().as_deref(), &names, scripted, child);
	ee_oracle::clock::set_real(real);
	eprintln!("rac3: date of the saves: {}", if real { "real" } else { "fixed (test run or RAC_REAL_CLOCK=0)" });
}

#[cfg(test)]
mod tests {
	use super::wanted;

	#[test]
	fn a_player_gets_the_real_date_and_a_test_does_not() {
		let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
		assert!(wanted(None, &n(&["PATH", "RAC3_DEBUG", "RAC_FPS_METER", "RAC_OWN_PLACES"]), false, false));
		assert!(wanted(None, &n(&["RAC3_STATE"]), false, true), "a quick load goes on with the session");
		assert!(!wanted(None, &n(&["RAC3_STATE"]), false, false));
		assert!(!wanted(None, &n(&["RAC_TEST_WINDOW"]), false, true));
		assert!(!wanted(None, &n(&[]), true, false));
		assert!(wanted(Some("1"), &n(&["RAC_TEST_WINDOW"]), true, false) && !wanted(Some("0"), &n(&[]), false, false));
	}
}
