//! Scripted pad for hidden test runs: `RAC3_PAD="from-to:buttons[:lx,ly[,rx,ry]];..."` (fields decimal and inclusive, counted
//! from the cold boot; buttons hex in the pad word of `Machine::set_pad`: Select 0x100, Start 0x800, Up 0x1000, Right 0x2000,
//! Down 0x4000, Left 0x8000, L2 1, R2 2, L1 4, R1 8, Triangle 0x10, Circle 0x20, Cross 0x40, Square 0x80). The buttons are
//! OR-ed onto the window's pad; the optional stick bytes (hex, 80 = centre, 00 = left / up, ff = right / down) replace the
//! window's sticks for those fields. R&C3 has no savestate bank: tests reach a scene by such a feed from the cold boot.

/// One entry: the buttons held from field `from` to field `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
	pub from: u64,
	pub to: u64,
	pub buttons: u16,
	/// Left x, left y, right x, right y.
	pub sticks: Option<[u8; 4]>,
}

pub struct Feed(Vec<Span>);

/// Parses the feed text; an entry that does not parse is an error (a test with a silently dropped press proves nothing).
pub fn parse(s: &str) -> Result<Feed, String> {
	let mut v = Vec::new();
	for e in s.split(';').map(str::trim).filter(|e| !e.is_empty()) {
		let bad = || format!("RAC3_PAD entry '{e}': want from-to:buttons[:lx,ly[,rx,ry]] (fields decimal, buttons and sticks hex)");
		let (range, b) = e.split_once(':').ok_or_else(bad)?;
		let (b, st) = match b.split_once(':') {
			Some((b, st)) => (b, Some(st)),
			None => (b, None),
		};
		let sticks = match st {
			None => None,
			Some(st) => {
				let v = st.split(',').map(|x| u8::from_str_radix(x.trim(), 16)).collect::<Result<Vec<u8>, _>>().map_err(|_| bad())?;
				match v[..] {
					[lx, ly] => Some([lx, ly, 0x80, 0x80]),
					[lx, ly, rx, ry] => Some([lx, ly, rx, ry]),
					_ => return Err(bad()),
				}
			}
		};
		let (from, to) = range.split_once('-').unwrap_or((range, range));
		let from = from.trim().parse::<u64>().map_err(|_| bad())?;
		let to = to.trim().parse::<u64>().map_err(|_| bad())?;
		let buttons = u16::from_str_radix(b.trim().trim_start_matches("0x"), 16).map_err(|_| bad())?;
		if to < from {
			return Err(bad());
		}
		v.push(Span { from, to, buttons, sticks });
	}
	Ok(Feed(v))
}

/// The feed of the environment (none: empty).
pub fn from_env() -> Result<Feed, String> {
	match std::env::var("RAC3_PAD") {
		Ok(s) => parse(&s),
		Err(_) => Ok(Feed(Vec::new())),
	}
}

impl Feed {
	/// The scripted buttons of field `field` (the field about to run, the first is 0).
	pub fn buttons(&self, field: u64) -> u16 {
		self.0.iter().filter(|s| (s.from..=s.to).contains(&field)).fold(0, |b, s| b | s.buttons)
	}

	/// The scripted sticks of field `field` in the pad's byte order (right x, right y, left x, left y); the last entry
	/// that names sticks wins. None: the window's sticks stay.
	pub fn sticks(&self, field: u64) -> Option<[u8; 4]> {
		let s = self.0.iter().rev().find(|s| (s.from..=s.to).contains(&field) && s.sticks.is_some())?.sticks?;
		Some([s[2], s[3], s[0], s[1]])
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn spans_are_inclusive_and_overlaps_or() {
		let f = parse("700-703:4000; 702:40 ;900-900:0x800").unwrap();
		assert_eq!(f.buttons(699), 0);
		assert_eq!(f.buttons(700), 0x4000);
		assert_eq!(f.buttons(702), 0x4040);
		assert_eq!(f.buttons(703), 0x4000);
		assert_eq!(f.buttons(704), 0);
		assert_eq!(f.buttons(900), 0x800);
	}

	#[test]
	fn a_bad_entry_is_an_error() {
		assert!(parse("10-5:40").is_err());
		assert!(parse("10:zz").is_err());
		assert!(parse("ten-12:40").is_err());
		assert!(parse("12").is_err());
		assert!(parse("").unwrap().0.is_empty());
		assert!(parse("5-6:0:80").is_err());
		assert!(parse("5-6:0:80,zz").is_err());
	}

	#[test]
	fn sticks_replace_in_pad_order() {
		let f = parse("10-20:40:80,00;15-16:0:ff,80,10,20").unwrap();
		assert_eq!(f.sticks(9), None);
		assert_eq!(f.sticks(10), Some([0x80, 0x80, 0x80, 0x00]));
		assert_eq!(f.sticks(15), Some([0x10, 0x20, 0xff, 0x80]));
		assert_eq!(f.buttons(15), 0x40);
		assert_eq!(f.sticks(21), None);
	}
}
