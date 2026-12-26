//! Rate limit for full-RAM scans. A scan that found nothing is not repeated every field:
//! the wait doubles after each miss (8, 16 .. 256 fields); a hit or a page open resets it. The caller keeps one `Gate` per target.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
	next: u64,
	miss: u32,
}

impl Gate {
	/// True when a scan may run in this field.
	pub fn due(&self, field: u64) -> bool {
		field >= self.next
	}
	/// Record the result of a scan run in `field`; returns `found` so it can wrap the scan call.
	pub fn note(&mut self, field: u64, found: bool) -> bool {
		if found {
			*self = Gate::default();
		} else {
			self.miss = (self.miss + 1).min(6);
			self.next = field.saturating_add(4u64 << self.miss);
		}
		found
	}
	/// Run `scan` when due; `None` while waiting or when the scan found nothing.
	pub fn run<T>(&mut self, field: u64, scan: impl FnOnce() -> Option<T>) -> Option<T> {
		if !self.due(field) {
			return None;
		}
		let r = scan();
		self.note(field, r.is_some());
		r
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_miss_backs_off_and_a_hit_resets() {
		let mut g = Gate::default();
		let mut runs = 0;
		for f in 0..1000u64 {
			g.run(f, || {
				runs += 1;
				None::<u8>
			});
		}
		assert!(runs <= 12, "{runs} scans in 1000 fields");
		assert!(g.run(5000, || Some(1)).is_some());
		assert!(g.due(5001));
	}
}

/// A level number can change before the loaded code and its tables do.
/// Validate the current memory on every use, including a cache hit.
#[derive(Default)]
pub struct TableCache {
    scope: u32,
    last: u64,
    table: Option<u32>,
    scan: Gate,
}

/// An active reference takes precedence over scanning during partial loads.
pub enum Source {
    Scan,
    Loading,
    Address(u32),
}

impl TableCache {
    pub fn resolve(
        &mut self,
        scope: u32,
        field: u64,
        source: Source,
        valid: impl Fn(u32) -> bool,
        discover: impl FnOnce() -> Option<u32>,
    ) -> Option<u32> {
        if self.scope != scope || field < self.last {
            *self = Self { scope, ..Default::default() };
        }
        self.last = field;
        match source {
            Source::Scan => {
                if let Some(t) = self.table.filter(|&t| valid(t)) {
                    return Some(t);
                }
                self.table = self.scan.run(field, || discover().filter(|&t| valid(t)));
            }
            Source::Address(t) => {
                self.scan = Gate::default();
                self.table = valid(t).then_some(t);
            }
            Source::Loading => self.table = None,
        }
        self.table
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;
    #[test]
    fn changing_overlay_without_changing_level() {
        let mut c = TableCache::default();
        assert_eq!(c.resolve(4, 1, Source::Scan, |_| true, || Some(8)), Some(8));
        assert_eq!(c.resolve(4, 2, Source::Scan, |v| v == 12, || Some(12)), Some(12));
        assert_eq!(c.resolve(4, 3, Source::Address(8), |v| v == 12, || unreachable!()), None);
        assert_eq!(c.resolve(4, 4, Source::Loading, |_| true, || unreachable!()), None);
        assert_eq!(c.resolve(4, 5, Source::Scan, |_| true, || None), None);
        assert_eq!(c.resolve(4, 6, Source::Scan, |_| true, || unreachable!()), None);
        assert_eq!(c.resolve(4, 0, Source::Scan, |_| true, || Some(7)), Some(7));
        assert_eq!(c.resolve(5, 1, Source::Scan, |_| true, || Some(9)), Some(9));
    }
}
