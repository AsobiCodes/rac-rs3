//! The shared draw normally clears its palette after skinning.
use super::{Times, backend};
use std::mem::{size_of, size_of_val};
use std::panic::{AssertUnwindSafe, catch_unwind};

type Row = [f32; 20];
const ZERO: Row = [0.; 20];
const ROW_BYTES: usize = size_of::<Row>();
const LIMIT_BYTES: usize = (8192 + 32768) * ROW_BYTES;

// Older hosts always clear. An inherent Renderer method takes precedence.
#[allow(dead_code)]
trait ClearAfterDraw {
    fn retain_cast_rows(&mut self, _retain: bool) -> bool {
        false
    }
}
impl ClearAfterDraw for backend::Renderer {}

#[derive(Default)]
pub(super) struct Joints {
    buffer: Option<wgpu::Buffer>,
    last: Vec<Row>,
}

impl Joints {
    pub(super) fn previous(&self, buffer:Option<&wgpu::Buffer>, rows:&[Row], first:usize, len:usize)->bool {
        let span=first..first+len;
        if self.buffer.is_none() || self.buffer.as_ref()!=buffer {return false;}
        let Some(old)=self.last.get(span.clone()) else {return false;};
        let Some(current)=rows.get(span) else {return false;};
        bytemuck::cast_slice::<Row,u8>(old)==bytemuck::cast_slice::<Row,u8>(current)
    }

    pub(super) fn upload(
        &mut self,
        q: &wgpu::Queue,
        r: &mut backend::Renderer,
        rows: &[Row],
        enabled: bool,
        times: Times,
    ) {
        let mut joints = times.span("cast_joints");
        let sparse = enabled && size_of_val(rows) <= LIMIT_BYTES;
        let retain = r.retain_cast_rows(sparse);
        let Some(b) = &r.joints else {
            *self = Self::default();
            return;
        };
        if self.buffer.as_ref() != Some(b) {
            self.last.clear();
            self.buffer = Some(b.clone());
        }
        let mut write = |first: usize, data: &[Row]| {
            drop(joints.take());
            times.write(q, b, (first * ROW_BYTES) as u64, bytemuck::cast_slice(data));
            joints = times.span("cast_joints");
        };
        if sparse {
            let result = catch_unwind(AssertUnwindSafe(|| {
                if retain {
                    update(&mut self.last, rows, &mut write)
                } else {
                    // With a clearing host only nonzero runs differ from the GPU.
                    nonzero(rows, &mut write);
                    Some(())
                }
            }));
            if matches!(result, Ok(Some(()))) {
                return;
            }
        }
        if !rows.is_empty() {
            write(0, rows);
        }
        // Switching back or recovering mid-write can leave a retained tail.
        if rows.len() < self.last.len() {
            let tail = &mut self.last[rows.len()..];
            tail.fill(ZERO);
            write(rows.len(), tail);
        }
        self.last.clear();
        if retain {
            r.retain_cast_rows(false);
        }
    }
}

fn update(last: &mut Vec<Row>, rows: &[Row], mut write: impl FnMut(usize, &[Row])) -> Option<()> {
    if size_of_val(rows) > LIMIT_BYTES {
        return None;
    }
    if rows.len() > last.capacity() {
        let capacity = rows.len().next_power_of_two().min(LIMIT_BYTES / ROW_BYTES);
        last.try_reserve_exact(capacity - last.len()).ok()?;
    }
    last.resize(last.len().max(rows.len()), ZERO);
    let mut start = None;
    for i in 0..last.len() {
        let row = rows.get(i).unwrap_or(&ZERO);
        if different(&last[i], row) {
            start.get_or_insert(i);
            last[i] = *row;
        } else if let Some(first) = start.take() {
            write(first, &last[first..i]);
        }
    }
    if let Some(first) = start {
        write(first, &last[first..]);
    }
    last.truncate(rows.len());
    Some(())
}

fn different(a: &Row, b: &Row) -> bool {
    bytemuck::bytes_of(a) != bytemuck::bytes_of(b)
}

fn nonzero(now: &[Row], mut write: impl FnMut(usize, &[Row])) {
    let mut start = None;
    for (i, row) in now.iter().enumerate() {
        if different(row, &ZERO) {
            start.get_or_insert(i);
        } else if let Some(first) = start.take() {
            write(first, &now[first..i]);
        }
    }
    if let Some(first) = start {
        write(first, &now[first..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edits(last: &mut Vec<Row>, rows: &[Row]) -> Vec<(usize, Vec<Row>)> {
        let mut writes = Vec::new();
        update(last, rows, |at, data| writes.push((at, data.to_vec()))).unwrap();
        writes
    }

    #[test]
    fn unchanged_rows_split_writes_and_all_twenty_words_matter() {
        let mut last = Vec::new();
        let mut rows = [[1.; 20]; 5];
        assert_eq!(edits(&mut last, &rows), vec![(0, rows.to_vec())]);
        assert!(edits(&mut last, &rows).is_empty());
        rows[0][19] = -8192.;
        rows[1][15] = 0.125;
        rows[3][16] = -0.;
        let writes = edits(&mut last, &rows);
        assert_eq!(writes, vec![(0, rows[..2].to_vec()), (3, vec![rows[3]])]);
        rows[3][16] = 0.;
        assert_eq!(edits(&mut last, &rows), vec![(3, vec![rows[3]])]);
    }

    #[test]
    fn free_shrink_reset_and_reuse() {
        let a = [1.; 20];
        let mut last = vec![a, a, ZERO, a, a];
        assert_eq!(
            edits(&mut last, &[ZERO, a]),
            vec![(0, vec![ZERO]), (3, vec![ZERO; 2])]
        );
        assert_eq!(edits(&mut last, &[]), vec![(1, vec![ZERO])]);
        assert!(edits(&mut last, &[]).is_empty());
        assert_eq!(edits(&mut last, &[ZERO, a, a]), vec![(1, vec![a; 2])]);
        assert!(edits(&mut last, &[ZERO, a, a, ZERO]).is_empty());
    }

    #[test]
    fn cleared_buffer_needs_every_nonzero_run() {
        let a = [1.; 20];
        let mut writes = Vec::new();
        nonzero(&[ZERO, a, a, ZERO, a], |at, data| {
            writes.push((at, data.len()))
        });
        assert_eq!(writes, [(1, 2), (4, 1)]);
    }

    #[test]
    fn over_limit_leaves_shadow_untouched() {
        let mut last = vec![ZERO];
        let too_many = vec![ZERO; LIMIT_BYTES / ROW_BYTES + 1];
        assert!(update(&mut last, &too_many, |_, _| unreachable!()).is_none());
        assert_eq!(last, [ZERO]);
    }
}
