//! The retail class id is stable across maps. Mesh pointers and slot indices are not.
use super::*;
use std::sync::{OnceLock, RwLock};

const IDS: [u16; 6] = [0x18dd, 0x18e0, 0x18eb, 0x1a40, 0x1a43, 0x1a44];
static KEYS: RwLock<Vec<(u32,usize)>> = RwLock::new(Vec::new());

pub fn classes(live: impl Iterator<Item=(u32,u16)>) {
    let mut keys = KEYS.write().unwrap();
    keys.clear();
    for (key,id) in live {
        if let Some(i) = IDS.iter().position(|&x| x == id) && !keys.contains(&(key,i)) {
            keys.push((key,i));
        }
    }
}

use std::sync::atomic::{AtomicBool, Ordering};
static SUPPORTED: AtomicBool = AtomicBool::new(false);
pub(super) fn configure(device: &wgpu::Device) {
    #[cfg(not(target_vendor = "apple"))]
    let supported = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }
        .is_some_and(|vk| vk.enabled_device_extensions().iter()
            .any(|ext| ext.to_bytes() == b"VK_KHR_fragment_shading_rate"));
    #[cfg(target_vendor = "apple")]
    let supported = false;
    SUPPORTED.store(supported && crate::viewer::scene_msaa::msaa() == 4, Ordering::Relaxed);
	crate::ui::live::set_dim("p30glass", !enabled());
}
pub(in crate::viewer) fn enabled() -> bool { SUPPORTED.load(Ordering::Relaxed) }
pub(in crate::viewer) fn height() -> usize {
    static FAST: OnceLock<bool> = OnceLock::new();
    let fast = *FAST.get_or_init(|| std::env::var("RAC_FAST_GLASS").as_deref() != Ok("0"));
    if enabled() && fast { 2 } else { 1 }
}

pub(in crate::viewer) fn ranges(scene: Option<&Scene>, metal: &[(u32,u32,u32)], chrome:bool) -> Vec<(u32,u32,usize)> {
    let mut out = Vec::new();
    let keys = KEYS.read().unwrap();
    for &(key,i) in keys.iter() {
        if i < 3 && !chrome {continue;}
        let h = height();
        if let Some(scene) = scene {
            for (&class,runs) in scene.props_class.iter().zip(&scene.slot_runs) {
                if class != key {continue;}
                for &(_,start,count) in runs {
                    out.push((start,start+count,h));
                }
            }
        } else {
            for &(start,count,class) in metal {
                if class == key {out.push((start,start+count,h));}
            }
        }
    }
    static LOG: OnceLock<bool> = OnceLock::new();
    if *LOG.get_or_init(||std::env::var_os("RAC_GLASS_LOG").is_some()) &&
        crate::viewer::framecsv::FIELD.load(Ordering::Relaxed)==697 && !out.is_empty() {
        eprintln!("glass field 697 chrome {chrome} height {} classes {keys:?} runs {}",height(),out.len());
    }
    out.sort_unstable();
    out.dedup();
    if out.windows(2).any(|p|p[0].1>p[1].0) {out.clear();}
    out
}

// Split only where a selected model begins or ends inside a merged draw.
pub(super) fn parts(d:&Draw, spans:&[(u32,u32,usize)], mut submit:impl FnMut(std::ops::Range<u32>,usize)) {
    if d.count == 0 {return;}
    let mut pos = d.start;
    let end = pos + d.count;
    for &(a,b,h) in &spans[spans.partition_point(|s|s.1<=pos)..] {
        if a >= end {break;}
        if b <= pos {continue;}
        if a > pos {submit(pos..a,0);}
        submit(a.max(pos)..b.min(end),h);
        pos = b.min(end);
        if pos == end {break;}
    }
    if pos < end {submit(pos..end,0);}
}

