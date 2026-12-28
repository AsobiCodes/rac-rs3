//! A caller that validates the installed length before consuming a shelf
//! entry can keep the loose handle for a miss. Never retain it across calls.
use super::{bad, test};
use std::fs::File;
use std::io::{Read, Result};
use std::ops::RangeInclusive;
use std::path::Path;

pub(crate) struct Loose<'a> {
	file: File,
	len: usize,
	path: &'a Path,
}

impl<'a> Loose<'a> {
	/// Missing or inaccessible: let the ordinary reader decide between
	/// the packed file and a repaired loose file. An invalid loose length
	/// still overrides the packed file and must be rejected.
	pub(crate) fn open(path: &'a Path, allowed: RangeInclusive<u64>) -> Result<Option<Self>> {
		let Ok(file) = File::open(path) else { return Ok(None) };
		let Ok(meta) = file.metadata() else { return Ok(None) };
		if !meta.is_file() { return Ok(None); }
		if !allowed.contains(&meta.len()) || meta.len() >= usize::MAX as u64 {
			return Err(bad("loose file length out of range"));
		}
		Ok(Some(Self { file, len: meta.len() as usize, path }))
	}

	/// Read through EOF, allowing just one extra byte to detect growth.
	/// A short or growing file cannot be accepted as a matching prefix.
	pub(crate) fn read(self) -> Result<Vec<u8>> {
		let mut clock = test::Clock::new(self.path);
		let mut bytes = Vec::with_capacity(self.len + 1);
		self.file.take(self.len as u64 + 1).read_to_end(&mut bytes)?;
		if bytes.len() != self.len { return Err(bad("loose file length changed")); }
		clock.mark("plain", self.len);
		Ok(bytes)
	}
}
