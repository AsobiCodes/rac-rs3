//! C003. A zero count alone can be the first field of a populated list.
//! Require the localized, visible empty-state widget on the active page.
use super::{Facts, State, live_place, place_at, rd};
use crate::menu_sites;
use rac_engine::ui::{
    orbit::paint,
    prim::{Prim, Rect},
};
use std::sync::Arc;

fn visible(ram: &[u8], node: u32, caption: u32) -> bool {
    (0x10_0000..0x200_0000).contains(&node)
        && rd(ram, node + 12).is_some_and(|bits| bits & 1 != 0)
        && rd(ram, node + 60) == Some(caption)
}

pub(crate) fn read(ram: &[u8], root: u32) -> Option<Facts> {
    let place = live_place(ram, root)?;
    if rd(ram, place + 0x40)? != 0 {
        return None;
    }
    let comic = menu_sites::origin(ram, root, 0x15b68) + 0x15b68;
    let ui = menu_sites::from_selector(ram, comic)?;
    // PAL writes T 15c7 into the middle row (Florana 0x464510..0x464538).
    let [node] = menu_sites::widgets::<1>(ram, ui, 0x160012)?;
    let (bank, n) = menu_sites::text_bank(ram, root)?;
    let row = (0..n)
        .map(|i| bank + i * 16)
        .find(|&r| rd(ram, r + 4) == Some(0x15c7))?;
    let ptr = rd(ram, row)?;
    if !(0x10_0000..0x200_0000).contains(&ptr)
        || !visible(ram, node, ptr)
    {
        return None;
    }
    let desc = super::long_text(ram, bank, n, 0x15c7)?;
    Some(Facts {
        place: place_at(ram, place),
        desc,
        ..Default::default()
    })
}

/// Keep the existing tab, Back and Close handling. No synthetic row zero,
/// photograph, new cursor or queued selection.
pub(super) fn take(st: &mut State, ram: &[u8], root: u32) -> bool {
    if !crate::orbit::enabled() || st.source.is_some_and(|s| s.current(ram, root)) {
        return false;
    }
    let Some(f) = read(ram, root) else {
        return false;
    };
    st.source = None;
    st.lookup = None;
    st.data.clear();
    st.warm = false;
    st.cursor = Default::default();
    st.photo = Default::default();
    st.panorama = Default::default();
    if st.view.as_deref() != Some(&f) {
        st.view = Some(Arc::new(f));
    }
    true
}

pub(crate) fn draw(out: &mut Vec<Prim>, f: &Facts) -> bool {
    if !crate::orbit::enabled() || !f.missions.is_empty() || f.desc.is_empty() {
        return false;
    }
    paint::glass(out, Rect::new(211., 320., 858., 142.));
    paint::symbol(out, 283., 391., 50., 3, paint::GOLD);
    paint::paragraph(out, Rect::new(342., 373., 680., 76.), &f.desc);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_visible_message_only() {
        let mut ram = vec![0u8; 0x100100];
        let node = 0x100000;
        let ptr = 0x123456u32;
        ram[0x10003c..0x100040].copy_from_slice(&ptr.to_le_bytes());
        assert!(!visible(&ram, node, ptr));
        ram[0x10000c] = 1;
        assert!(visible(&ram, node, ptr));
        assert!(!visible(&ram, node, ptr + 1));
        assert!(!visible(&ram, u32::MAX, ptr));
    }
}
