//! Preload the two streams used by the open mission list. All file access and
//! decompression run off the game and window threads. The disc is fixed at boot.
use crate::{icons::Img, menu_sites, pause_root::rd};
pub(crate) mod chart;
use rac_formats::{iso::Disc, wad};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

#[derive(Clone, Copy, Hash, PartialEq, Eq, Debug)]
pub(super) struct Key {
	sector: u64,
	sectors: u64,
	height: u32,
}

impl Key {
	/// The live loader gives us the directory and its sector base. The
	/// selection is one-based, the directory entries are sector/count pairs.
	fn read(ram: &[u8], widget: u32, index: u32, height: u32) -> Option<Self> {
		let addr = |p| rd(ram, p).filter(|a| (0x100000..0x2000000).contains(a));
		if !(0x100000..0x2000000).contains(&widget) || !(1..=128).contains(&index)
			|| (height == 128 && index > 64) { return None; }
		let loader = addr(widget+0x50)?;
		let entry = addr(loader+0x14)? + 8*(index-1);
		let base = rd(ram,loader+0x18)?;
		let offset = rd(ram,entry)?;
		let sectors = rd(ram,entry+4)? as u64;
		if base == 0 || offset == 0 || !(1..=48).contains(&sectors) { return None; }
		Some(Self { sector: base as u64 + offset as u64, sectors, height })
	}

	pub(super) fn pair(ram: &[u8], widgets: [u32;2], entry: u32) -> Option<[Self;2]> {
		Some([
			Self::read(ram, widgets[0], rd(ram, entry+12)?, 256)?,
			Self::read(ram, widgets[1], rd(ram, entry+16)?.checked_add(1)?, 128)?,
		])
	}

	fn decode(self, disc: &mut Disc) -> Option<Arc<Img>> {
		if self.sector.checked_add(self.sectors)? > disc.sector_count { return None; }
		let src = disc.read_sectors(self.sector, self.sectors).ok()?;
		if !wad::is_wad(&src) || wad::compressed_size(&src) > src.len() { return None; }
		let b = wad::decompress(&src).ok()?;
		if rd(&b, 8)? != 256 || rd(&b, 12)? != self.height { return None; }
		menu_sites::pif(&b)
	}
}

type Cache = Mutex<HashMap<Key, Arc<Img>>>;

struct Reader {
	jobs: mpsc::SyncSender<Vec<Key>>,
	cache: Arc<Cache>,
}

impl Reader {
	fn start(iso: PathBuf) -> Option<Self> {
		let (jobs, requests) = mpsc::sync_channel::<Vec<Key>>(2);
		let cache = Arc::new(Cache::default());
		let store = cache.clone();
		std::thread::Builder::new().name("mission-art".into()).spawn(move || {
			let lock = || store.lock().unwrap_or_else(|e|e.into_inner());
			while let Ok(keys) = requests.recv() {
				let mut disc = None;
				for key in keys {
					if lock().contains_key(&key) { continue; }
					if disc.is_none() { disc = Disc::open(&iso).ok(); }
					let Some(disc) = disc.as_mut() else { break };
					let Some(img) = key.decode(disc) else { continue };
					// Limit even a corrupt directory. PAL has 73 photos and 29 banners.
					let mut m = lock();
					if m.len() >= 128 { m.clear(); }
					m.insert(key, img);
				}
			}
		}).ok()?;
		Some(Self { jobs, cache })
	}
}

static READER: OnceLock<Option<Reader>> = OnceLock::new();

fn preload_keys(ram: &[u8], widgets: [u32;2], list: u32, count: u32, selected: usize) -> Vec<Key> {
	let mut order: Vec<_> = (0..count).collect();
	order.sort_unstable_by_key(|i| (*i as usize).abs_diff(selected));
	let mut keys = Vec::new();
	for i in order {
		let Some(pair) = Key::pair(ram, widgets, list + i*super::ENT) else { continue };
		for key in pair {
			if !keys.contains(&key) { keys.push(key); }
		}
	}
	keys
}

pub(super) fn warm(ram: &[u8], widgets: [u32;2], list: u32, count: u32, selected: usize) -> bool {
	let Some(iso) = crate::states::disc_path() else { return false };
	let Some(reader) = READER.get_or_init(||Reader::start(iso.into())) else { return false };
	let keys = preload_keys(ram,widgets,list,count,selected);
	!keys.is_empty() && reader.jobs.try_send(keys).is_ok()
}

pub(super) fn get(key: Key) -> Option<Arc<Img>> {
	READER.get()?.as_ref()?.cache.lock().unwrap_or_else(|e|e.into_inner()).get(&key).cloned()
}

#[cfg(test)]
mod tests {
	use super::*;
	use super::super::{Source,ENT};

	#[test]
	fn directory_and_disc_bounds() {
		let mut ram = vec![0u8;0x120000];
		let mut set = |a: usize,v: u32|ram[a..a+4].copy_from_slice(&v.to_le_bytes());
		set(0x100050,0x100100);
		set(0x100114,0x110000);
		set(0x100118,400);
		set(0x110000,9);
		set(0x110004,16);
		assert_eq!(Key::read(&ram,0x100000,1,256),Some(Key{sector:409,sectors:16,height:256}));
		for n in [0,2,129,u32::MAX] { assert!(Key::read(&ram,0x100000,n,256).is_none()); }
		ram[0x110004] = 50;
		assert!(Key::read(&ram,0x100000,1,256).is_none());
	}

	#[test]
	fn every_photo_and_banner_in_the_player_list_decodes_and_both_active_images_match() {
		let Some(ram) = crate::states::player_ram(50) else { return };
		let Some(iso) = std::env::var_os("RAC3_ISO") else { return };
		let reader = Reader::start(iso.into()).unwrap();
		let src = Source::locate(&ram,0x499330).unwrap();
		let w = src.widgets(&ram).unwrap();
		let active = super::super::position(&ram,src.place,src.count).unwrap();
		let keys = preload_keys(&ram,w,src.list,src.count,active);
		assert_eq!(&keys[..2],&Key::pair(&ram,w,src.list+ENT*active as u32).unwrap());
		let start = std::time::Instant::now();
		reader.jobs.try_send(keys.clone()).unwrap();
		while reader.cache.lock().unwrap().len() < keys.len() {
			assert!(start.elapsed().as_secs() < 5,"incomplete disc preload");
			std::thread::sleep(std::time::Duration::from_millis(1));
		}
		let elapsed = start.elapsed();
		let images = reader.cache.lock().unwrap();
		for i in 0..src.count {
			let pair = Key::pair(&ram,w,src.list+ENT*i).unwrap();
			for (j,key) in pair.into_iter().enumerate() {
				let img = images.get(&key).expect("preloaded PIF2");
				assert_eq!((img.0,img.1),(256,if j==0 {256} else {128}));
				if i as usize == active {
					let guest = menu_sites::Photo::default().read(&ram,w[j]).unwrap();
					assert_eq!(img.2.len(),guest.2.len());
					assert!(img.2 == guest.2);
				}
			}
		}
		eprintln!("missions: {} pairs, {} distinct images preloaded in {:?}",src.count,images.len(),elapsed);
		assert!(images.len() > src.count as usize);
	}
}
