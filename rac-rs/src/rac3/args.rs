//! The command line and the paths: `rac3-play [--fields N] [--shots DIR] [--every K] [ISO]`, env `RAC3_ISO`, `RAC3_NOSOUND=1`,
//! `RAC3_LOG=1`, `RAC_PLAYER_DIR` (the player folder; default `<rac-rs>/rac3/player`).

use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct Args {
	pub iso: String,
	/// Fields to run (0 = until the window closes).
	pub fields: u64,
	/// A directory for PNGs of the emulated picture.
	pub shots: Option<String>,
	/// A picture every K fields (default 50).
	pub every: u64,
}

/// Parses the arguments after the program name; `env_iso` is `RAC3_ISO`.
pub fn parse(args: &[String], env_iso: Option<String>) -> Result<Args, String> {
	let mut a = Args { iso: env_iso.unwrap_or_default(), every: 50, ..Default::default() };
	let mut i = 0;
	while i < args.len() {
		let val = |i: usize| args.get(i + 1).cloned().ok_or_else(|| format!("{} needs a value", args[i]));
		match args[i].as_str() {
			"--fields" => {
				a.fields = val(i)?.parse().map_err(|_| "--fields needs a number".to_string())?;
				i += 1;
			}
			"--every" => {
				a.every = val(i)?.parse::<u64>().map_err(|_| "--every needs a number".to_string())?.max(1);
				i += 1;
			}
			"--shots" => {
				a.shots = Some(val(i)?);
				i += 1;
			}
			s if s.starts_with("--") => return Err(format!("unknown option {s}")),
			s => a.iso = s.to_string(),
		}
		i += 1;
	}
	if a.iso.is_empty() {
		return Err("no disc image: pass the ISO as the argument or set RAC3_ISO".into());
	}
	Ok(a)
}

/// The memory card file of a player folder.
pub fn card_path(player: &Path) -> PathBuf {
	player.join("card.mcd")
}

#[cfg(test)]
mod tests {
	use super::*;

	fn v(a: &[&str]) -> Vec<String> {
		a.iter().map(|s| s.to_string()).collect()
	}

	#[test]
	fn iso_from_argument_or_env() {
		assert_eq!(parse(&v(&["x.iso"]), None).unwrap().iso, "x.iso");
		assert_eq!(parse(&[], Some("e.iso".into())).unwrap().iso, "e.iso");
		assert_eq!(parse(&v(&["a.iso"]), Some("e.iso".into())).unwrap().iso, "a.iso");
		assert!(parse(&[], None).is_err());
	}

	#[test]
	fn options() {
		let a = parse(&v(&["--fields", "40", "--shots", "d", "--every", "0", "g.bin"]), None).unwrap();
		assert_eq!((a.fields, a.shots.as_deref(), a.every, a.iso.as_str()), (40, Some("d"), 1, "g.bin"));
		assert!(parse(&v(&["--fields"]), Some("i".into())).is_err());
		assert!(parse(&v(&["--nope"]), Some("i".into())).is_err());
	}

	#[test]
	fn card_in_the_player_folder() {
		assert_eq!(card_path(Path::new("p")), Path::new("p").join("card.mcd"));
	}
}
