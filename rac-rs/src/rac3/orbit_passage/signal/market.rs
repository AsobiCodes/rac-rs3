//! Active PAL vendor widgets. Snapshot at M's draw, independently of input.
//! No request, answer, model upload, inventory write or callback installation here.
use super::{plate, raw};
use crate::{
    kbm_prompts as keys, modern2_vendor as vendor,
    pause_root::rd,
    vendor_native::{self, Site},
};
use rac_engine::{
    ui::{orbit::passage::Piece, prim::Prim},
    vendor_page::Facts,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Detail {
    pub(super) identity: String,
    pub(super) lines: Vec<Arc<[Piece]>>,
}
struct Frame {
    pic: u64,
    offer: Arc<Facts>,
    detail: Detail,
}
static SHOPS: Mutex<[Option<Frame>; 64]> = Mutex::new([const { None }; 64]);

fn selected(r: &[u8], a: u32) -> Option<u32> {
    let n = rd(r, a + 0x740)?;
    let i = rd(r, a + 0x80)?;
    (n <= 66 && i < n).then(|| a + 0x140 + 20 * i)
}

// The save-import tile has its own callbacks. A zero quote on it must never
// turn into a free weapon. Keep guest controls and drawing for that tile.
pub(crate) fn unsupported(r: &[u8], a: u32) -> bool {
    rd(r, a + 0x50) == Some(0)
        && selected(r, a).is_some_and(|p| r.get((p + 19) as usize) != Some(&0))
}

struct Nodes<'a> {
    ram: &'a [u8],
    ctx: u32,
}
impl<'a> Nodes<'a> {
    fn new(ram: &'a [u8], ctx: u32) -> Option<Self> {
        if !(0x100000..0x1ffda00).contains(&ctx) {
            return None;
        }
        let n = rd(ram, ctx + 0x1c8)? as usize;
        (n <= 1024).then_some(Self { ram, ctx })
    }
    // A formatted label (type 5) owns a layout object, unlike a flat string.
    fn text(&self, id: u32, formatted: bool) -> Option<&'a [u8]> {
        let n = crate::orbit_c11::widget(self.ram, self.ctx, id)?;
        if !(0x100000..0x1ffff80).contains(&n) || rd(self.ram, n + 12)? & 1 == 0 {
            return None;
        }
        let p = if formatted {
            let obj = rd(self.ram, n + 0x2c)?;
            if !(0x100000..0x1ffff80).contains(&obj) {
                return None;
            }
            rd(self.ram, obj + 16)?
        } else {
            rd(self.ram, n + 60)?
        };
        keys::prompt_original(self.ram, p).or_else(|| raw(self.ram, p, 1024))
    }
}

fn localized<'a>(r: &'a [u8], site: Site, id: u32) -> Option<&'a [u8]> {
    let b = rd(r, site.bank)?;
    let n = rd(r, site.len)?;
    if b > 0x1fc0000 || n > 16384 {
        return None;
    }
    let row = r
        .get(b as usize..(b + 16 * n) as usize)?
        .chunks_exact(16)
        .find(|e| rd(e, 4) == Some(id))?;
    raw(r, rd(row, 0)?, 1024)
}
fn detail(r: &[u8], ctx: u32, s: Site, f: &Facts) -> Option<Detail> {
    let nodes = Nodes::new(r, ctx)?;
    let mut out = Detail::default();
    let a = s.base;
    let text = |id| crate::orbit_notices::decode(localized(r, s, id)?, false);
    let known = |bytes: &[u8], id| {
        localized(r, s, id).is_some_and(|fmt| {
            fmt == bytes || keys::description(fmt, keys::keyboard()).as_ref() == bytes
        })
    };
    if !f.armor {
        // [C] Constructor cases 4 and 6. [I] The latter is Slim's Megacorp stock.
        out.identity = match (rd(r, a + 0x5c)?, rd(r, a + 0x744)?) {
            (1, 0) => text(0xac1)?,
            (0, 1) => text(0xeb7)?,
            _ => String::new(),
        };
    }
    let add = |out: &mut Detail, b: &[u8]| -> Option<()> {
        out.lines.push(super::super::tips::pieces(&keys::vendor_copy(b), false)?);
        Some(())
    };
    if f.armor {
        // [C] Armor uses the smaller group. Accept only the rejection pointer/copy.
        if let Some(b) = nodes.text(0x48000d, false).filter(|b| known(b, 0x8cf)) {
            add(&mut out, b)?;
            for id in [0x480012, 0x480013] {
                if let Some(h) = nodes.text(id, false) {
                    add(&mut out, h)?
                }
            }
        }
        return Some(out);
    }
    let row = selected(r, a)?;
    if f.ammo && crate::orbit_c13::enabled() {
        if f.pal_bulk.is_none() || rd(r,a+0x754)? != f.cost || r.get((row+18) as usize) != Some(&1) {
            return None;
        }
        // A live nonempty secondary detail or a different +26 description
        // belongs to another state. Confirmation has its own text.
        if !f.confirm && (nodes.text(0x480027,false).is_some_and(|s| !s.is_empty())
            || nodes.text(0x480026,true).is_some_and(|s| !s.is_empty() && !known(s,0x135a))) {
            return None;
        }
    }
    let refill = r.get((row + 4) as usize) == Some(&1) && !f.ammo;
    if f.confirm && refill {
        let prompt = nodes.text(0x480026, true)?;
        let fmt = localized(r, s, 0x8ce)?;
        let quantity = rd(r, s.quantity)?.to_string();
        let mut expected = fmt.to_vec();
        if let Some(i) = fmt.windows(2).position(|w| w == b"%d") {
            expected.splice(i..i + 2, quantity.bytes());
        }
        if prompt != expected.as_slice() {
            return None;
        }
        if fmt == prompt {
            expected.push(b' ');
            expected.extend(quantity.bytes())
        }
        add(&mut out, &expected)?;
    }
    if let Some(b) = nodes.text(0x48002b, false).filter(|b| known(b, 0x8cd)) {
        add(&mut out, b)?
    }
    if let Some(b) = nodes.text(0x48002c, true).filter(|b| known(b, 0xbf1)) {
        add(&mut out, b)?
    }
    if out.identity.is_empty() && out.lines.is_empty() {
        return Some(out);
    }
    // P31 already prints the full balance. Carry the visible PAL quote too,
    // including live quantity/stock fields and the handheld price.
    let mut extra = Vec::new();
    for id in [
        0x480024, 0x480025, 0x480027, 0x48002d, 0x48002e, 0x480029, 0x48002a,
    ] {
        if let Some(b) = nodes.text(id, false) {
            if !extra.is_empty() {
                extra.extend_from_slice(b"   ")
            }
            extra.extend_from_slice(b);
        }
    }
    if !extra.is_empty() {
        add(&mut out, &extra)?
    }
    (out.lines.len() <= 3).then_some(out)
}

// Re-decode the candidate site in this overlay. Selection, stock, price and the
// visible UI are all read in this hand. A missing reader can only decline.
pub(crate) fn shop_draw(r: &[u8], ctx: u32, a: u32, k: u64) -> bool {
    let Some(pic) = k.checked_add(1) else {
        return false;
    };
    if !crate::pause_root::draw::enabled() || unsupported(r, a) {
        return false;
    }
    let Some(s) = vendor_native::current()
        .and_then(|site| vendor_native::decode(r, site.handler))
        .or_else(|| if k == 0 { vendor_native::discover(r) } else { None })
        .filter(|s| s.base == a)
    else {
        return false;
    };
    let Some(f) = vendor::read(r, s) else {
        return false;
    };
    let Some(detail) = detail(r, ctx, s, &f) else {
        return false;
    };
    let mut ring = SHOPS.lock().unwrap_or_else(|e| e.into_inner());
    ring[pic as usize % 64] = Some(Frame {
        pic,
        offer: Arc::new(f),
        detail,
    });
    true
}
pub(crate) fn begin_shop(k: u64) {
    let mut ring = SHOPS.lock().unwrap_or_else(|e| e.into_inner());
    if k == 0 {
        ring.fill_with(|| None)
    }
    ring[k.wrapping_add(1) as usize % 64] = None;
}
pub(crate) fn shop_picture(pic: u64) -> Option<Arc<Facts>> {
    SHOPS.lock().unwrap_or_else(|e| e.into_inner())[pic as usize % 64]
        .as_ref()
        .filter(|p| p.pic == pic)
        .map(|p| p.offer.clone())
}
pub(crate) fn supplement(f: &Arc<Facts>, out: &mut Vec<Prim>) {
    let ring = SHOPS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = ring.iter().flatten().find(|p| Arc::ptr_eq(f, &p.offer)) {
        plate::shop(out, &p.detail)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn hidden_layout_is_not_an_offer() {
        let mut r = vec![0u8; 0x101000];
        let mut set = |a: usize, v: u32| r[a..a + 4].copy_from_slice(&v.to_le_bytes());
        set(0x1001c8, 1);
        set(0x1001cc + 8 * 0x2c, 0x48002c);
        set(0x1001d0 + 8 * 0x2c, 0x100400);
        set(0x10042c, 0x100600);
        set(0x100610, 0x100700);
        r[0x100700] = 0x13;
        assert!(
            super::Nodes::new(&r, 0x100000)
                .unwrap()
                .text(0x48002c, true)
                .is_none()
        );
        r[0x10040c] = 1;
        assert_eq!(
            super::Nodes::new(&r, 0x100000)
                .unwrap()
                .text(0x48002c, true),
            Some(&[0x13][..])
        );
    }
}
