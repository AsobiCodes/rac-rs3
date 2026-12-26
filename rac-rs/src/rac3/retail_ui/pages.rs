//! Snapshot presentation data, never resample controls or step the game.
use super::{N, rd, text};
use crate::{modern2_sp as sp, pause_root};
use rac_engine::{
    ui::{
        orbit::paint::{self, GOLD, ICE, WHITE},
        prim::{Align, FontRole, Prim, Rect, TextRun},
        retail_text::{Line, Place, Span},
    },
    viewer::Gpu,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct State {
    pic: u64,
    root: Option<(pause_root::Facts, bool, Option<String>)>,
    special: Option<Arc<sp::Facts>>,
    shop: Option<Arc<rac_engine::vendor_page::Facts>>,
    terminal: Option<[Vec<Span>; 7]>,
}

static PAGES: Mutex<[Option<State>; N]> = Mutex::new([const { None }; N]);

fn get<T>(pic: u64, f: impl FnOnce(&State) -> Option<T>) -> Option<T> {
    let ring = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    f(ring[pic as usize % N].as_ref().filter(|s| s.pic == pic)?)
}

pub(crate) fn root(pic: u64) -> Option<(pause_root::Facts, bool, Option<String>)> {
    get(pic, |s| s.root.clone())
}

pub(crate) fn special(pic: u64) -> Option<Arc<sp::Facts>> {
    get(pic, |s| s.special.clone())
}

pub(crate) fn shop(pic: u64) -> Option<Arc<rac_engine::vendor_page::Facts>> {
    get(pic, |s| s.shop.clone())
}

pub(crate) fn menu(ram: &[u8], pic: u64, root: u32, top: u32, offer: Option<u32>) {
    let facts = pause_root::root_dialog()
        .or_else(|| pause_root::strict_root(ram, root, pic).map(|f| (f, false, None)));
    let special = sp::kind_of(ram, top, root).and_then(|kind| {
        sp::strict_view(ram, root, kind).or_else(|| sp::facts().filter(|f| f.kind == kind))
    });
    let shop = offer.and_then(|base| {
        crate::vendor_native::current()
            .filter(|s| s.base == base)
            .or_else(|| crate::vendor_native::discover(ram).filter(|s| s.base == base))
            .and_then(|s| crate::modern2_vendor::read(ram, s))
            .map(Arc::new)
    });
    let mut ring = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = ring[pic as usize % N].as_mut().filter(|s| s.pic == pic) {
        s.root = facts;
        s.special = special;
        if shop.is_some() {
            s.shop = shop;
        }
    }
}

// 03 3adcd8 / 3adda0 toggle these together via 3ae558. The current bank
// owns the strings. Include the Continue row at +140, not just the first five.
fn terminal(ram: &[u8]) -> Option<[Vec<Span>; 7]> {
    if rd(ram, crate::addrs::CUR_LEVEL) != Some(3) || rd(ram, 0x3ae558) != Some(0x27bdfff0) {
        return None;
    }
    // +1c8 is the population, not the last occupied hash slot.
    // ram41hack has 69 entries but 4a000e is at table +1508.
    let nodes = crate::menu_sites::widgets::<3>(ram, 0x1e0f60, 0x4a000e)?;
    for node in nodes {
        if !(0x100000..0x1ffff80).contains(&node) || rd(ram, node + 12)? & 1 == 0 {
            return None;
        }
    }
    let mut rows = std::array::from_fn(|_| Vec::new());
    for (i, row) in rows.iter_mut().enumerate() {
        let addr = 0x1e1bd0 + 64 * i;
        let bytes = ram.get(addr..addr + 64)?;
        *row = text::decode(&bytes[..bytes.iter().position(|&b| b == 0)?]);
        if matches!(i, 0 | 1 | 4 | 5)
            && let [Span::Text(t)] = row.as_slice()
            && let Some((key, label)) = t.split_once(' ')
            && crate::kbm_prompts::keyboard()
        {
            *row = vec![Span::Key(key.into()), Span::Text(format!(" {label}"))];
        }
    }
    Some(rows)
}

pub(super) fn begin(pic: u64) {
    let mut ring = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    if pic == 1 {
        ring.fill_with(|| None);
    }
    ring[pic as usize % N] = Some(State {
        pic,
        ..Default::default()
    });
}

pub(super) fn sample(ram: &[u8], pic: u64) {
    let terminal = terminal(ram);
    let mut ring = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let slot = &mut ring[pic as usize % N];
    if slot.as_ref().is_none_or(|s| s.pic != pic) {
        *slot = Some(State {
            pic,
            ..Default::default()
        });
    }
    if let Some(s) = slot {
        s.terminal = terminal;
    }
}

pub(super) fn draw(g: &mut Gpu, pic: u64) -> bool {
    let Some(rows) = get(pic, |s| s.terminal.clone()) else {
        return false;
    };
    let mut out = Vec::new();
    paint::glass(&mut out, Rect::new(192., 132., 896., 456.));
    out.push(Prim::RRect {
        rect: Rect::new(554., 132., 172., 3.),
        radius: 1.,
        fill: GOLD,
        border: None,
    });
    let title = rows[6]
        .iter()
        .filter_map(|s| {
            if let Span::Text(t) = s {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect();
    out.push(Prim::Text(TextRun {
        x: 640.,
        y: 204.,
        px: 46.,
        max_w: 810.,
        text: title,
        align: Align::Center,
        track: 1.,
        role: FontRole::SemiBold,
        colour: WHITE,
    }));
    for y in [260., 448.] {
        out.push(Prim::RRect {
            rect: Rect::new(260., y, 760., 2.),
            radius: 1.,
            fill: ICE.tint(0.65),
            border: None,
        });
    }
    for (i, spans) in rows.into_iter().take(6).enumerate() {
        let xy = [
            [265., 300.],
            [265., 370.],
            [700., 300.],
            [700., 370.],
            [265., 500.],
            [700., 500.],
        ][i];
        Line {
            spans,
            xy,
            place: Place::Row,
            height: 24.,
            alpha: 1.,
        }
        .paint(&mut out);
    }
    g.ui_gpu.set_scene(out);
    true
}

pub(crate) fn question(pic:u64)->bool {
    let rows=text::rows(pic);
    rows.len()==2 && rows[0].place==Place::Row &&
        rows[1].spans.iter().filter(|s|!matches!(s,Span::Text(_))).count()==2
}

// An arena store can unwind into a picker whose handler is not at the
// normal pause-stack address. Bind the localized widget layout directly.
// The selected title repeats in the scrolling list, after price and unit.
fn picker(rows:&[Line])->Option<Vec<Prim>> {
    use crate::battle_menu::facts::{Facts,Row};
    if rows.len()<10 || !rows[1..4].iter().all(|l|l.place==Place::Prompt) {return None;}
    let labels:Vec<_>=rows.iter().map(|l|l.label().trim().to_owned()).collect();
    let unit=(6..labels.len()).find(|&i|labels[i].ends_with(':')
        && labels[i-1].parse::<u32>().is_ok())?;
    let list=labels.get(unit+1..)?;
    let selected=list.iter().position(|v|v==&labels[4])?;
    if list.len()>20 || list.iter().any(String::is_empty) {return None;}
    let f=Facts {
        title:labels[0].clone(),select:labels[1].clone(),vendor:labels[3].clone(),
        brief:labels[5..unit-1].join(" "),prize:labels[unit].clone(),
        amount:labels[unit-1].clone(),selected,
        rows:list.iter().map(|v|Row{name:v.clone(),done:false}).collect(),
        ..Default::default()
    };
    let mut scene=crate::battle_menu::page::build(&f,crate::host_screens::look(),None);
    paint::adapt(&mut scene);
    paint::label(&mut scene,640.,685.,440.,18.,ICE,Align::Center,&labels[2]);
    Some(scene)
}

// Cache display primitives only, never hit targets or a rendered frame.
thread_local! {
    static MARKET: std::cell::RefCell<Option<(u64,bool,Vec<Prim>)>> = const {std::cell::RefCell::new(None)};
}
// Do not re-expose a pause root under the last picker dim. Confirm the
// current play traversal and the outgoing picker on every redraw.
pub(crate) fn returning_to_play(pic: u64) -> bool {
    MARKET.with_borrow(|last| last.as_ref().is_some_and(|(at, shop, _)| {
        !shop && matches!(pic.checked_sub(*at), Some(1..=2))
    })) && super::play_panels(pic) && !crate::story_menu::arena_picture(pic)
        && crate::battle_menu::snapshot::picker(pic).is_none()
        && text::rows(pic).iter().all(|l| !matches!(l.place, Place::Prompt | Place::Message))
}
pub(crate) fn handoff(g:&mut Gpu,pic:u64) {
    if returning_to_play(pic) { return; }
    let rows=text::rows(pic);
    let shop=crate::modern2_vendor::picture(pic).is_some();
    // A complete picker owns its photo and list. The visible text window
    // alone has neither the total nor the selected preview.
    let full = crate::story_menu::arena_picture(pic)
        || crate::battle_menu::snapshot::picker(pic).is_some();
    let picker=if shop || full {None} else {picker(&rows)};
    let market=shop || full || picker.is_some();
    if let Some(page)=picker {
        g.ui_gpu.set_scene(page);
        g.ui_gpu.orbit.show(rac_engine::ui::orbit::Page::new(117));
        if rac_engine::draw_gate::diagnostic(){eprintln!("ui-picker field={pic}");}
    }
    MARKET.with_borrow_mut(|last| {
        // The vendor disappears from the input stack before the challenge
        // picker owns a preview. Health alone can still arrive on this dim.
        if let Some((at, true, prims)) = last.as_ref()
            && matches!(pic.checked_sub(*at), Some(1..=4))
            && !shop && !super::weapon_panel(pic)
            && (rows.is_empty() || crate::story_menu::pending_preview(pic))
            && !rac_engine::ui::is_open() && !rac_engine::achievements::is_open()
            && !crate::omni_pc::modal() && !crate::orbit_passage::queued(pic) {
            g.ui_gpu.set_scene(prims.clone());
            g.ui_gpu.orbit.repeat();
            return;
        }
        if market {
            if let Some(p)=g.ui_gpu.scene().filter(|v|!v.is_empty()) {*last=Some((pic,shop,p.to_vec()));}
        } else if let Some((at,was_shop,p))=last.as_ref() {
            let age = pic.checked_sub(*at);
            if matches!(age, Some(1..=4)) && rows.is_empty()
                && !rac_engine::ui::is_open() && !rac_engine::achievements::is_open()
                && !crate::omni_pc::modal() && !crate::orbit_passage::queued(pic)
                && ((*was_shop && !super::play_panels(pic))
                    || (crate::pause_root::owned_picture(pic) && !super::play_panels(pic))) {
                g.ui_gpu.set_scene(p.clone());
                g.ui_gpu.orbit.repeat();
            } else {*last=None;}
        }
    });
}
