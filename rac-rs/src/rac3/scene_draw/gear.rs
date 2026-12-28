//! Warm the selected weapon ring without touching the live held class.
//! The game reuses that one RAM buffer for every weapon. Read the model
//! from the disc in the background. Only a matching source identity can
//! later use the unbound form, with the live GS slots and attachment mask.
use crate::{arsenal, modern2_grid, states, upgrade::disc_model, weapon_keys};
use rac_engine::viewer::studio::ahead;
use std::sync::mpsc::{self, SyncSender};

#[derive(Default)]
pub(crate) struct Ring {
	epoch: (u64, u64),
	table: u32,
	cursor: u32,
	submitted: Vec<u16>,
	line: Option<SyncSender<Job>>,
	failed: bool,
}

struct Job {
	epoch: (u64, u64),
	class: u16,
}

fn epoch() -> Option<(u64, u64)> {
	Some((rac_engine::serve::generation(), ahead::gear_level()?))
}

impl Ring {
	// Use a table already located by the upgrade code when available.
	// Otherwise spread modern2_grid's aligned search over many fields.
	// Keep this hint private: it must never affect the upgrade scene.
	fn locate(&mut self, ram: &[u8], known: u32) -> Option<u32> {
		for t in [known, self.table] {
			if modern2_grid::refill_table_ok(ram, t) {
				self.table = t;
				return Some(t);
			}
		}
		self.table = 0;
		let start = self.cursor.max(0x20_0000);
		let end = (start + 0x4000).min(0x70_0000);
		self.cursor = if end == 0x70_0000 { 0 } else { end };
		let t = (start..end).step_by(4).find(|&t| {
			let a = (t + 0x27 * 0xf0) as usize;
			ram.get(a..a + 2) == Some(&[1, 0][..]) && modern2_grid::refill_table_ok(ram, t)
		})?;
		self.table = t;
		Some(t)
	}

	pub(crate) fn offer(&mut self, ram: &[u8], field: u64, known: u32) {
		if self.failed || (self.table != 0 && field % 8 != 0) { return; }
		let Some(current) = epoch() else { return };
		if self.epoch != current {
			self.epoch = current;
			self.cursor = 0;
			self.submitted.clear();
		}
		if self.submitted.len() >= 48 { return; }
		let Some(table) = self.locate(ram, known) else { return };
		if field % 8 != 0 { return; }
		for cell in weapon_keys::ring(ram) {
			let Some((family, _)) = arsenal::record(cell) else { continue };
			let Some(v) = arsenal::version(ram, family.base.into()) else { continue };
			let Some(&rec) = family.records.get(usize::from(v.saturating_sub(1))) else { continue };
			if rec == 0 || v == 0 { continue; }
			let Some(class) = modern2_grid::model_class(ram, table + 0xf0 * u32::from(rec)) else { continue };
			if self.submitted.contains(&class) { continue; }
			if self.line.is_none() {
				let Some(iso) = states::disc_path() else { return };
				self.line = worker(iso);
			}
			let Some(line) = &self.line else { self.failed = true; return };
			match line.try_send(Job { epoch: current, class }) {
				Ok(()) => self.submitted.push(class),
				Err(mpsc::TrySendError::Disconnected(_)) => self.failed = true,
				Err(mpsc::TrySendError::Full(_)) => {}
			}
			break;
		}
	}
}

fn worker(iso: &'static str) -> Option<SyncSender<Job>> {
	let (send, receive) = mpsc::sync_channel::<Job>(1);
	std::thread::Builder::new().name("gear-ring".into()).stack_size(4 << 20).spawn(move || {
		rac_engine::hot::idle();
		let Some(mut reader) = disc_model::Reader::open(iso) else { return };
		for job in receive {
			if rac_engine::serve::generation() != job.epoch.0 { continue; }
			let _ = reader.warm_equipment(job.class, |class| {
				rac_engine::serve::generation() == job.epoch.0 && ahead::warm_gear(job.epoch.1, class)
			});
		}
	}).ok()?;
	Some(send)
}
