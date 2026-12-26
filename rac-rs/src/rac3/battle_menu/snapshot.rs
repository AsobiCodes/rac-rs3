//! Read after the EE step. A page may be pushed and painted between input samples.
//! Only the active PAL record selected by the dispatcher can own the GS field.
use super::{Arc, Facts, Photo, Site, decode_site, facts, rd};
use std::sync::Mutex;

const COUNT: usize = 64;
struct Entry {
    pic: u64,
    chart: bool,
    from_chart: bool,
    picker: Option<Arc<Facts>>,
    missions: Option<Arc<crate::modern2_ms::Facts>>,
}
static RING: Mutex<[Option<Entry>; COUNT]> = Mutex::new([const { None }; COUNT]);
static ART: Mutex<Option<(Site, Photo)>> = Mutex::new(None);

pub(crate) fn begin(pic: u64) {
    let mut ring = RING.lock().unwrap();
    if pic == 1 { ring.fill_with(|| None); }
    ring[pic as usize % COUNT] = None;
}

fn at<T>(pic: u64, read: impl FnOnce(&Entry) -> T) -> Option<T> {
    let ring = RING.lock().unwrap();
    ring[pic as usize % COUNT].as_ref().filter(|e| e.pic == pic).map(read)
}

pub(crate) fn chart(pic: u64) -> bool {
    at(pic, |e| e.chart).unwrap_or(false)
}

pub(crate) fn from_chart(pic: u64) -> bool {
    at(pic, |e| e.from_chart).unwrap_or(false)
}

// Square calls mode(1,-1) before closing the chart. The paired setter stores
// both operands gp-relative. The same Missions page is also used from pause.
pub(crate) fn chart_mode(ram: &[u8], root: u32) -> Option<bool> {
    let gp = crate::menu_sites::pause_gp(ram, root)?;
    let pc = root + 0xab80 + 0x15a8;
    let call = rd(ram, pc)?;
    if call >> 26 != 3 { return None; }
    let set = (call & 0x03ff_ffff) << 2;
    let op = rd(ram, set)?;
    if op >> 16 != 0xaf84 || rd(ram, set + 4)? != 0x03e00008
        || rd(ram, set + 8)? >> 16 != 0xaf85 { return None; }
    Some(rd(ram, gp.wrapping_add(crate::nm2_pause::imm(op)))? == 1)
}

pub(crate) fn picker(pic: u64) -> Option<Arc<Facts>> {
    at(pic, |e| e.picker.clone()).flatten()
}

pub(crate) fn missions(pic: u64) -> Option<Arc<crate::modern2_ms::Facts>> {
    at(pic, |e| e.missions.clone()).flatten()
}

pub(crate) fn sample(ram: &[u8], pic: u64, root: u32, top: u32, offset: u32) {
    // The caller already checked the relative page record, the +24 init flag,
    // the builder (which can clear after construction) and its paired input.
    let mut entry = Entry { pic, chart: offset == 0xab80, from_chart: false, picker: None, missions: None };
    if offset == crate::modern2_ms::MS_OFF {
        let last = pic.saturating_sub(1);
        entry.from_chart = chart_mode(ram, root) == Some(true)
            || chart(last) || from_chart(last);
        entry.missions = crate::modern2_ms::overview(ram, root)
            .or_else(|| crate::modern2_ms::empty::read(ram, root).map(Arc::new))
            .or_else(|| crate::modern2_ms::picture(pic).then(crate::modern2_ms::facts).flatten());
        if rac_engine::draw_gate::diagnostic() {
            eprintln!("ui-missions field={pic} ship={} bound={}", entry.from_chart, entry.missions.is_some());
        }
    } else if let Some(s) = rd(ram, top + 12).and_then(|input| decode_site(ram, top, root + offset, input)) {
        let mut art = ART.lock().unwrap();
        if art.as_ref().is_none_or(|(last, _)| *last != s) {
            *art = Some((s, Photo::default()));
        }
        let cache = &mut art.as_mut().unwrap().1;
        entry.picker = facts::read(ram, s, cache).map(Arc::new);
        if crate::nm3_hand::log_on() {
            eprintln!("picker picture={pic} owner={offset:x} selected={:?} rows={} photo={}",
                entry.picker.as_ref().map(|f| f.selected),
                entry.picker.as_ref().map_or(0, |f| f.rows.len()),
                entry.picker.as_ref().is_some_and(|f| f.picture.is_some()));
        }
    }
    RING.lock().unwrap()[pic as usize % COUNT] = Some(entry);
}
