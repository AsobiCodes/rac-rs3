//! [PC] Is a save slot of one memory card lost in another one (engine card_safe.rs `Lost`)? By the play time inside the save files: the card
//! server's clock writes no dates into them.
//! Block 3 = the play time, 4 bytes.
use crate::omni_card::{slot, DIR};
use ee_oracle::mc::persist_card;

const PLAY_TIME: u32 = 3;

fn word(b: &[u8], at: usize) -> Option<u32> {
	Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The play time in a save file; None: no save in it.
fn play_time(file: &[u8]) -> Option<u32> {
	let end = (word(file, 8)? as usize).saturating_add(16).min(file.len());
	let mut at = 16;
	while at < end {
		let (id, n) = (word(file, at)?, word(file, at + 4)? as usize);
		if id == PLAY_TIME && n == 4 {
			return word(file, at + 8).filter(|&t| t > 0);
		}
		at = at.checked_add(n.checked_next_multiple_of(4)?.checked_add(8)?)?;
	}
	None
}

/// The play times of the four slots.
fn slots(card: &[u8]) -> Option<[Option<u32>; 4]> {
	let card = persist_card(card)?;
	let mut out = [None; 4];
	for file in card.root.kids.iter().filter(|e| e.name == DIR).flat_map(|dir| &dir.kids) {
		if let Some(i) = slot(&file.name) {
			out[i] = play_time(&file.data);
		}
	}
	Some(out)
}

/// A slot of `ours` is gone in `now`, or holds a save with less play time.
pub fn lost(ours: &[u8], now: &[u8]) -> bool {
	let (Some(a), Some(b)) = (slots(ours), slots(now)) else { return false };
	a.iter().zip(b).any(|(a, b)| a.is_some_and(|a| b.is_none_or(|b| b < a)))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn save(time: u32) -> Vec<u8> {
		[0x40, 0, 48, 0x1234, 0, 4, 9, 7, 5, 0, 0, PLAY_TIME, 4, time, 0, 0].iter().flat_map(|w: &u32| w.to_le_bytes()).collect()
	}
	/// The layout of mc.rs `Ent::save`.
	fn ent(name: &str, data: &[u8], kids: &[Vec<u8>]) -> Vec<u8> {
		let mut b = (name.len() as u64).to_le_bytes().to_vec();
		b.extend_from_slice(name.as_bytes());
		b.extend_from_slice(&[0x97, 0x84, 0, 0]);
		b.extend_from_slice(&(data.len() as u32).to_le_bytes());
		b.extend_from_slice(&[0; 20]);
		b.extend_from_slice(&(data.len() as u64).to_le_bytes());
		b.extend_from_slice(data);
		b.extend_from_slice(&(kids.len() as u64).to_le_bytes());
		b.extend(kids.iter().flatten());
		b
	}
	fn card(times: &[u32]) -> Vec<u8> {
		let files: Vec<_> = times.iter().enumerate().map(|(i, &t)| ent(&format!("save{i}.bin"), &save(t), &[])).collect();
		let mut b = b"RAC2MC01".to_vec();
		b.extend_from_slice(&[0, 1, 0, 0, 0, 4, 0, 0, 1]);
		b.extend(ent("", &[], &[ent(DIR, &[], &files)]));
		b
	}

	#[test]
	fn a_slot_is_lost_when_it_is_gone_or_older() {
		let ours = card(&[500, 0, 70]);
		assert_eq!(slots(&ours), Some([Some(500), None, Some(70), None]));
		assert!(!lost(&ours, &ours));
		assert!(!lost(&ours, &card(&[501, 0, 70])), "played on in the other version");
		assert!(!lost(&ours, &card(&[500, 30, 70, 9])), "new saves in free slots");
		assert!(lost(&ours, &card(&[499, 30, 90])), "a card read before our save");
		assert!(lost(&ours, &card(&[500, 30])) && lost(&ours, &card(&[])));
		assert!(!lost(&card(&[]), &ours) && !lost(b"junk", &ours) && !lost(&ours, b"junk"));
	}

	#[test]
	fn a_cut_save_file_is_none() {
		let s = save(5);
		for n in 0..s.len() {
			assert!(matches!(play_time(&s[..n]), None | Some(5)));
		}
		assert_eq!(play_time(&[0xff; 64]), None);
	}
}
