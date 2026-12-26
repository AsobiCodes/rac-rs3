//! For `--solid-scan`: which pieces of the disc a body of ours stands for (row of the packet -> pieces). Nothing of a game run asks this.
use std::collections::HashMap;
use std::sync::Mutex;
static NOTES: Mutex<Option<HashMap<usize, Vec<usize>>>> = Mutex::new(None);

pub(crate) fn note(g: &scene_winner::Data) {
	if !crate::solid::noting() { return; }
	let mut own: HashMap<usize, Vec<usize>> = HashMap::new();
	let table = g.get("instances.tsv").and_then(|t| std::str::from_utf8(t).ok()).unwrap_or("");
	for (row, l) in table.lines().skip(1).enumerate() {
		if let Some(p) = l.split_whitespace().nth(4).and_then(|p| p.parse().ok()) { own.entry(row).or_default().push(p); }
	}
	// What stands in for other bodies stands for their pieces.
	for p in g.get("source_replacements").map_or(&[][..], |v| v).chunks_exact(8) {
		let w = |i: usize| u32::from_le_bytes(p[i..i + 4].try_into().unwrap()) as usize;
		let from = own.get(&w(0)).cloned().unwrap_or_default();
		let to = own.entry(w(4)).or_default();
		for f in from { if !to.contains(&f) { to.push(f); } }
	}
	*NOTES.lock().unwrap_or_else(|e| e.into_inner()) = Some(own);
}
pub fn take() -> HashMap<usize, Vec<usize>> { NOTES.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default() }
