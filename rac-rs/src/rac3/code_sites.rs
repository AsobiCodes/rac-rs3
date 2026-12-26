//! FlushCache runs many times per gameplay field. Find the menu and movie
//! locations once per level image, then check every signature at its live
//! address. The installers still validate handler bodies and hashes each time.
//! Only cache a complete set. Never remember a miss during a partial load.
use crate::{modern_open, movie, pause_root};
use std::sync::{Arc, Mutex};

#[derive(Default, Clone)]
pub struct Sites {
	pub options: Vec<u32>,
	pub roots: Vec<u32>,
	pub movies: Vec<u32>,
	pub vendor: Option<crate::vendor_native::Site>,
}

fn player(ram: &[u8], at: u32) -> bool {
	movie::HEAD.iter().enumerate().all(|(i, &v)| crate::addrs::u32_at(ram, at + 4*i as u32) == Some(v))
}

impl Sites {
	fn discover(ram: &[u8]) -> Self {
		Self {
			options: modern_open::scan_sig(ram, &modern_open::CODE_RANGES),
			roots: pause_root::scan_sig(ram, &modern_open::CODE_RANGES),
			vendor: crate::vendor_native::discover(ram),
			movies: movie::find(ram, movie::SCAN.0, movie::SCAN.1),
		}
	}

	fn valid(&self, ram: &[u8]) -> bool {
		// All 34 PAL gameplay images have all three signatures in the
		// overlapping level code. Keep every match, including secondary copies.
		!self.options.is_empty() && !self.roots.is_empty() && !self.movies.is_empty()
			&& !player(ram, movie::FRONT)
			&& self.vendor.is_none_or(|s| crate::vendor_native::decode(ram, s.handler) == Some(s))
			&& self.movies.iter().all(|&a| player(ram, a))
			&& self.options.iter().all(|&a| modern_open::sig_at(ram, a, modern_open::SIG.len()))
			&& self.roots.iter().all(|&a| pause_root::sig_at(ram, a, pause_root::SIG.len()))
	}
}

struct Cache {
	sites: Option<Arc<Sites>>,
	flushes: u64,
	scans: u64,
	missing: u8,
}

impl Cache {
	const NEW: Self = Self { sites: None, flushes: 0, scans: 0, missing: 0 };

	fn lookup(&mut self, ram: &[u8]) -> Arc<Sites> {
		self.flushes += 1;
		if let Some(s) = &self.sites {
			if s.valid(ram) {
				// Optional shop code can arrive after the common menu code.
				// Retry only its signature and stop after a short loading window.
				if s.vendor.is_none() && self.missing < 6 && ram.len() >= 0x1000000 {
					self.missing += 1;
					if let Some(v) = crate::vendor_native::discover(ram) {
						let mut found = (**s).clone();
						found.vendor = Some(v);
						self.sites = Some(Arc::new(found));
						return self.sites.as_ref().unwrap().clone();
					}
				}
				return s.clone();
			}
		}
		self.scans += 1;
		self.missing = 0;
		let s = Arc::new(Sites::discover(ram));
		self.sites = Some(s.clone());
		s
	}
}

static CACHE: Mutex<Cache> = Mutex::new(Cache::NEW);

pub fn current(ram: &[u8]) -> Arc<Sites> {
	CACHE.lock().unwrap().lookup(ram)
}

pub fn report() {
	let c = CACHE.lock().unwrap();
	eprintln!("rac3: {} cache flushes, {} full code searches", c.flushes, c.scans);
	let g = ee_oracle::rc3::movie::report(); // b74 V: RAC3_FLUSH_GATE=log
	if !g.is_empty() {
		eprintln!("{g}");
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn put(ram: &mut [u8], a: usize, words: impl Iterator<Item=u32>) {
		for (p, w) in ram[a..].chunks_exact_mut(4).zip(words) {
			p.copy_from_slice(&w.to_le_bytes());
		}
	}

	#[test]
	fn validate_all_sites_and_never_cache_partial_loads() {
		let mut ram = vec![0; 0x410000];
		let mut c = Cache::NEW;
		put(&mut ram, 0x400000, modern_open::SIG.iter().map(|w| w.0));
		put(&mut ram, 0x401000, pause_root::SIG.iter().map(|w| w.0));
		assert!(c.lookup(&ram).movies.is_empty());
		put(&mut ram, 0x402000, movie::HEAD.into_iter());
		let s = c.lookup(&ram);
		assert_eq!(s.movies, [0x402000]);
		assert_eq!(s.roots, [0x401000]);
		assert_eq!(s.options, [0x400000]);
		for _ in 0..20 { assert!(Arc::ptr_eq(&s, &c.lookup(&ram))); }
		assert_eq!(c.scans, 2);
		ram[0x401000 + 23*4 + 3] ^= 0x80;
		put(&mut ram, 0x403000, pause_root::SIG.iter().map(|w| w.0));
		assert_eq!(c.lookup(&ram).roots, [0x403000]);
		put(&mut ram, movie::FRONT as usize, movie::HEAD.into_iter());
		assert_eq!(c.lookup(&ram).movies, [movie::FRONT, 0x402000]);
	}
}
