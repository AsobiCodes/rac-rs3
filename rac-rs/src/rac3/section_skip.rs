//! PAL story controllers. Ask the game to perform its usual exit on its next update.
//! Never transplant a save or write mission flags, rewards or the destination level.
use crate::addrs::u32_at;

fn word(r: &[u8], p: usize) -> usize {
	u32_at(r, p as u32).unwrap_or_default() as usize
}

fn class(r: &[u8], p: usize) -> usize { word(r, p + 0xa8) >> 16 }

// The PAL moby array moves at level load. The active character can be
// spawned (drone) even though the controller is always a placed record.
fn table(r: &[u8], player: usize) -> Option<(usize, usize, usize)> {
	for p in (0x1d_c000..0x1e_5000).step_by(4) {
		let a = word(r, p);
		if !(0x80_0000..=player).contains(&a) || (player-a) % 256 != 0 { continue; }
		let (end, limit) = (word(r, p+4), word(r, p+8));
		if a < end && player < limit && end <= limit && limit <= r.len() && limit-a <= 0x10_0000
			&& (end-a) % 256 == 0 && (limit-a) % 256 == 0 && class(r, a) == 0 {
			return Some((a, end, limit));
		}
	}
	None
}

// PAL 0x3a24f0 checks the controlled drone against the exit box. Going
// straight to state 3 would leave the player at the entry and miss the
// mission event at 0x3a2508. Move the drone into the actual exit instead.
fn drone_exit(r: &mut [u8], hero: usize, vars: usize) -> bool {
	if vars+0x6c > r.len() || class(r, hero) != 0x1a4e { return false; }
	let cube = word(r,vars+0x68);
	let base = word(r,0x1dee00);
	if cube != 38 || base < 0x80_0000 || base+128*(cube+1) > r.len() { return false; }
	let c = base + 128*cube + 48;
	// Match the PAL exit, rejecting a stale cube table during streaming.
	if [248.51,645.44,62.97].iter().enumerate().any(|(i,&expected)| {
		let value = f32::from_bits(word(r,c+i*4) as u32);
		!value.is_finite() || (value-expected).abs() > 0.1
	}) { return false; }
	if r[0x1a4c60..0x1a4c6c] == r[c..c+12] { return false; }
	r.copy_within(c..c+12,hero+16);
	r.copy_within(c..c+12,0x1a4c60);
	true
}

// PAL 0x4326f0 on the Phoenix. Preserve the secondary state when absent.
fn enter(r: &mut [u8], p: usize, state: u8, secondary: Option<u8>) {
	r[p+0x94] = r[p+0x20];
	r[p+0x20] = state;
	r[p+0x96..p+0x98].fill(0);
	r[p+0xbe] &= !1;
	if let Some(s) = secondary {
		r[p+0x95] = s;
		r[p+0xbe] &= !2;
	}
}

pub fn field(r: &mut [u8], field: u64) {
	if field % 5 != 0 || word(r, 0x1d4b48) != 5 { return; }
	let level = word(r, 0x1d545c);
	let hero = word(r, 0x1a71a0);
	if !(0x80_0000..0x200_0000).contains(&hero) || hero+256 > r.len() || hero & 15 != 0 { return; }
	let (key, controller) = match (level, class(r,hero), word(r,0x1a71a4)) {
		(19, 0x57, 0x3f | 0x40) => (crate::cheats::CLANK, 0x1ca2),
		(23, 0x57, 0x3f | 0x40) | (23, 0x27d, 0x5a | 0x5b) => (crate::cheats::CLANK, 0x1b68),
		(27, 0x57, 0x3f | 0x40) | (27, 0x1a4e, 0x51 | 0x52 | 0x58) => (crate::cheats::CLANK, 0x1a71),
		(31..=35, 0x1363, 0x9a..=0xa2) => (crate::cheats::COMICS, 0x184c),
		(1..=29, 0, 0x74) => (crate::cheats::HACKER, 0x1ae0),
		_ => return,
	};
	if !crate::cheats::on(&crate::options::get(), key) { return; }
	let Some((a,end,limit)) = table(r,hero) else { return };
	for p in (a..end).step_by(256) {
		if class(r,p) != controller || !(0x28_0000..0x60_0000).contains(&word(r,p+0x64)) { continue; }
		let v = word(r,p+0x68);
		if v < limit || v+0x60 > r.len() { continue; }
		match (controller,r[p+0x20],r[p+0x95]) {
			// Underground terminal, film finale, and final exit zone respectively.
			(0x1ca2,3,_) if word(r,p+0x64)==0x3c6708 => enter(r,p,4,None),
			(0x1b68,2,1) | (0x1b68,6,2) if word(r,p+0x64)==0x3a2068 => enter(r,p,8,Some(2)),
			// Start the final drone, then let its own route run the exit.
			(0x1a71,4 | 6,2) if word(r,p+0x64)==0x3a1250 && class(r,hero)==0x57 => enter(r,p,7,Some(1)),
			(0x1a71,5 | 7,1) if word(r,p+0x64)==0x3a1250 => {
				if !drone_exit(r,hero,v) { continue; }
			}
			// PAL comic controller consumes request 1, shows results and returns
			// to the ship. Cap elapsed time to avoid granting a speed skill point.
			(0x184c,6,_) if r[0x142732]==0 => {
				r[0x1426d0..0x1426d2].copy_from_slice(&35999u16.to_le_bytes());
				r[0x142732] = 1;
			}
			// The retail round-success handler frees the ring actors and counts
			// one round. Require an initialised board even in the round intro.
			(0x1ae0,4 | 16,_) if r[p+0xbe]&1 != 0 => {
				let board = word(r,v+0x30);
				if !(a..limit).contains(&board) || (board-a)%256 != 0 || class(r,board)!=0x1c4f
					|| !(1..=16).contains(&word(r,v+0x28)) || word(r,v+0x2c)>=word(r,v+0x28) { continue; }
				enter(r,p,5,None);
			}
			_ => continue,
		}
		eprintln!("rac3: {key} level {level} controller {controller:x} field {field}");
		break;
	}
}
