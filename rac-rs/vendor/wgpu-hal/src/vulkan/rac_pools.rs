//! rac-rs: the card's memory in two stores. Memory is taken from the driver in blocks, and a block goes back only when nothing at all lies in it:
//! after a planet change a few small lasting things held 3.8 GB of empty blocks open. So what belongs to a level (the engine says when, or the
//! name begins with "of-level ") lies in blocks of its own, which are all empty once the level is left.
//!
//! While one plays nothing goes back to the driver: a block that has just become empty was taken again a picture later, and each giving back held
//! every queue of the card for 7 to 36 ms (25 Dec 2026, measured: all long submits lay on one). The last piece of a block is then kept aside
//! (`Kept`) and holds the block open until something else lies in it. A level change gives all of them back.
use alloc::{string::String, vec::Vec};
use ash::vk;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, Allocator, AllocatorCreateDesc};

/// The engine's answer on the calling thread: does what is made now belong to a level?
pub static OF_LEVEL: std::sync::OnceLock<fn() -> bool> = std::sync::OnceLock::new();
/// The level store at the last report: (bytes in it, bytes of its blocks, names of what lies in it).
pub static REPORT: std::sync::Mutex<(u64, u64, Vec<String>)> = std::sync::Mutex::new((0, 0, Vec::new()));

/// Bytes still counted as allocations because they hold otherwise empty blocks.
pub static HELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

std::thread_local! {
    static OWNER: std::cell::Cell<&'static str> = const { std::cell::Cell::new("Vulkan") };
}

/// Describe unnamed resources created by a linked renderer on this thread.
pub fn named<T>(owner: &'static str, make: impl FnOnce() -> T) -> T {
    struct Restore(&'static str);
    impl Drop for Restore {
        fn drop(&mut self) { OWNER.set(self.0); }
    }
    let _restore = Restore(OWNER.replace(owner));
    make()
}

pub(super) fn owner() -> &'static str {
    OWNER.get()
}

/// A level is played: empty blocks stay. Set by the engine; off = given back at once.
pub static KEEP: AtomicBool = AtomicBool::new(false);
pub static SMALL_BLOCKS: AtomicBool = AtomicBool::new(false);
pub static SHARED_UPLOADS: AtomicBool = AtomicBool::new(false);
pub static HOLD_UNTIL_LEAVE: AtomicBool = AtomicBool::new(false);

pub(super) fn sizes(s: &mut crate::AllocationSizes) {
    // Large resources get their own block. Smaller tails remain in each memory type.
    if SMALL_BLOCKS.load(Relaxed) {
        s.min_device_memblock_size = 16 << 20;
        s.max_device_memblock_size = 16 << 20;
        s.min_host_memblock_size = 32 << 20;
        s.max_host_memblock_size = 32 << 20;
    } else {
        s.min_host_memblock_size = s.min_host_memblock_size.max(64 << 20);
        s.max_host_memblock_size = s.max_host_memblock_size.max(64 << 20);
    }
}
/// Most blocks kept empty, on the card (32 MB) and in main memory, and the bytes of the pieces over `BIG` (they have a block of their own size).
const KEPT: [usize; 2] = [12, 6];
const BIG: u64 = 32 << 20;
const BIG_KEPT: u64 = 256 << 20;

/// The same three for a card of `card` bytes: a small one needs the room for the picture itself (12 x 32 + 256 MB lay empty on any card).
/// From 9 GB on nothing differs. Calculated, not measured on a small card.
fn limits(card: u64) -> ([usize; 2], u64) {
    const GB: u64 = 1 << 30;
    match card {
        c if c < 7 * GB => ([4, 3], 64 << 20),
        c if c < 9 * GB => ([6, 4], 128 << 20),
        _ => (KEPT, BIG_KEPT),
    }
}

/// What was asked for: a kept piece serves the same request again.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Asked {
    size: u64,
    types: u32,
    linear: bool,
    location: gpu_allocator::MemoryLocation,
    level: bool,
}

/// The last piece of a block, free, not yet given back.
struct Kept {
    piece: Allocation,
    block: vk::DeviceMemory,
    asked: Asked,
}

pub(super) struct Pools {
    /// Pieces in use by block, and what each was asked as (block, offset).
    used: HashMap<vk::DeviceMemory, u32>,
    asked: HashMap<(vk::DeviceMemory, u64), Asked>,
    /// The oldest first.
    kept: Vec<Kept>,
    lasting: Allocator,
    level: Allocator,
    /// Blocks of the level store (a handle the driver gives out again is set anew with its next use).
    of_level: std::collections::HashSet<vk::DeviceMemory>,
    /// See `limits`.
    most: [usize; 2],
    most_big: u64,
}

impl Pools {
    /// `card`: the card's own memory in bytes.
    pub(super) fn new(desc: &AllocatorCreateDesc, card: u64) -> gpu_allocator::Result<Self> {
        let (most, most_big) = limits(card);
        Ok(Self { most, most_big, lasting: Allocator::new(desc)?, level: Allocator::new(desc)?, of_level: Default::default(), used: Default::default(), asked: Default::default(), kept: Vec::new() })
    }

    pub(super) fn allocate(&mut self, desc: &AllocationCreateDesc<'_>) -> gpu_allocator::Result<Allocation> {
        // Uploads live until submission completes, independent of the level.
        let upload = SHARED_UPLOADS.load(Relaxed)
            && desc.location == gpu_allocator::MemoryLocation::CpuToGpu;
        let level = !upload && (desc.name.starts_with("of-level ") || OF_LEVEL.get().is_some_and(|f| f()));
        let r = &desc.requirements;
        let asked = Asked { size: r.size, types: r.memory_type_bits, linear: desc.linear, location: desc.location, level };
        if !KEEP.load(Relaxed) {
            self.give_back([0, 0]);
        }
        // A resize often needs slightly less than a free piece. Preserve its
        // real capacity and every Vulkan compatibility constraint on reuse.
        let flexible = HOLD_UNTIL_LEAVE.load(Relaxed);
        let best = self.kept.iter().enumerate().filter(|(_, k)| {
            let capacity = k.asked.size;
            (capacity == asked.size || (flexible && capacity > asked.size && capacity / 2 <= asked.size))
                && k.asked == (Asked { size: capacity, ..asked })
                && k.piece.offset() % r.alignment.max(1) == 0
        }).min_by_key(|(_, k)| k.asked.size).map(|(i, _)| i);
        if let Some(i) = best {
            let k = self.kept.remove(i);
            return Ok(self.taken(k.piece, k.block, k.asked));
        }
        let mut a = if level { &mut self.level } else { &mut self.lasting }.allocate(desc);
        if a.is_err() && !self.kept.is_empty() && !(KEEP.load(Relaxed) && HOLD_UNTIL_LEAVE.load(Relaxed)) {
            self.give_back([0, 0]);
            a = if level { &mut self.level } else { &mut self.lasting }.allocate(desc);
        }
        let a = a?;
        // SAFETY: only the handle is read, as a name of the block.
        let block = unsafe { a.memory() };
        if level { self.of_level.insert(block); } else { self.of_level.remove(&block); }
        let a = self.taken(a, block, asked);
        // The block has something in it again: its kept piece is free for good, the block stays.
        if let Some(i) = self.kept.iter().position(|k| k.block == block) {
            let k = self.kept.remove(i);
            self.really_free(k)?;
        }
        Ok(a)
    }

    fn taken(&mut self, a: Allocation, block: vk::DeviceMemory, asked: Asked) -> Allocation {
        *self.used.entry(block).or_default() += 1;
        self.asked.insert((block, a.offset()), asked);
        a
    }

    fn really_free(&mut self, k: Kept) -> gpu_allocator::Result<()> {
        if k.asked.level { &mut self.level } else { &mut self.lasting }.free(k.piece)
    }

    /// The oldest kept pieces go until `most` (card, main memory) are left and the big ones fit.
    fn give_back(&mut self, most: [usize; 2]) {
        let main = |k: &Kept| (k.asked.location != gpu_allocator::MemoryLocation::GpuOnly) as usize;
        let big = |k: &Kept| if k.piece.size() > BIG { k.piece.size() } else { 0 };
        loop {
            let over = |w: usize| self.kept.iter().filter(|k| main(k) == w).count() > most[w];
            let i = if self.kept.iter().map(big).sum::<u64>() > self.most_big {
                self.kept.iter().position(|k| big(k) > 0)
            } else if over(0) {
                self.kept.iter().position(|k| main(k) == 0)
            } else if over(1) {
                self.kept.iter().position(|k| main(k) == 1)
            } else {
                None
            };
            let Some(i) = i else { return };
            let k = self.kept.remove(i);
            if let Err(e) = self.really_free(k) {
                log::warn!("card memory: {e}");
            }
        }
    }

    pub(super) fn free(&mut self, a: Allocation) -> gpu_allocator::Result<()> {
        // SAFETY: as above.
        let block = unsafe { a.memory() };
        let level = self.of_level.contains(&block);
        let asked = self.asked.remove(&(block, a.offset()));
        let left = self.used.get_mut(&block).map_or(0, |n| {
            *n = n.saturating_sub(1);
            *n
        });
        if left == 0 {
            self.used.remove(&block);
        }
        let keep = KEEP.load(Relaxed);
        match asked {
            Some(asked) if left == 0 && keep => {
                self.kept.push(Kept { piece: a, block, asked: Asked { level, ..asked } });
                if !HOLD_UNTIL_LEAVE.load(Relaxed) {
                    self.give_back(self.most);
                }
                Ok(())
            }
            _ => {
                if !keep {
                    self.give_back([0, 0]);
                }
                if level { self.level.free(a) } else { self.lasting.free(a) }
            }
        }
    }

    /// Both stores as one.
    pub(super) fn generate_report(&self) -> gpu_allocator::AllocatorReport {
        HELD.store(self.kept.iter().map(|k| k.piece.size()).sum(), Relaxed);
        let (mut a, b) = (self.lasting.generate_report(), self.level.generate_report());
        if let Ok(mut r) = REPORT.lock() {
            *r = (b.total_allocated_bytes, b.total_capacity_bytes, b.allocations.iter().map(|x| x.name.clone()).collect());
        }
        let n = a.allocations.len();
        a.allocations.extend(b.allocations);
        a.blocks.extend(b.blocks.into_iter().map(|mut x| {
            x.allocations = x.allocations.start + n..x.allocations.end + n;
            x
        }));
        a.total_allocated_bytes += b.total_allocated_bytes;
        a.total_capacity_bytes += b.total_capacity_bytes;
        a
    }
}
