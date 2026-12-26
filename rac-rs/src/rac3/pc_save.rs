//! PC policy around the existing PAL save server. Never infer success from a UI message.
use crate::{l10n::word, nm1_native::MSG_W, nm1_slots, pause_root::rd};
use ee_oracle::mc;
use rac_engine::{
    profile_save,
    ui::{
        kit::Scale,
        orbit::passage::{self, Phase},
    },
    viewer::Gpu,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU16, AtomicU64, Ordering::Relaxed},
    },
};
use winit::event::{ElementState, MouseButton, WindowEvent};

#[derive(Default)]
struct State {
    path: PathBuf,
    error: Option<String>,
    pending: bool,
    muted: bool,
    release: bool,
    last_gen: u64,
    modified: Option<std::time::SystemTime>,
    last: (u32, u32),
    held: bool,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
static CLICK: AtomicU16 = AtomicU16::new(0);
static MARK: AtomicU64 = AtomicU64::new(0);
const OK: u16 = 0x40;
const BACK: u16 = 0x10;

pub fn prepare(path: &Path) {
    if !crate::modern2_style::style().modern() {
        return;
    }
    let mut s = State {
        path: path.to_owned(),
        ..Default::default()
    };
    match profile_save::ensure(path) {
        Ok(true) => eprintln!("pc-save: created formatted profile save"),
        Err(e) => s.error = Some(e.to_string()),
        _ => {}
    }
    s.modified = path.metadata().and_then(|m| m.modified()).ok();
    *STATE.lock().unwrap() = Some(s);
}

fn mark(field: u64) {
    if MARK.swap(field + 32, Relaxed) < field {
        eprintln!("pc-save: writing field={field}");
    }
}

pub fn observe(server: &mut mc::Mc, ram: &[u8], field: u64, native: bool) {
    if !native || !crate::modern2_style::style().modern() {
        return;
    }
    let mut state = STATE.lock().unwrap();
    let Some(s) = state.as_mut() else { return };
    let msg = rd(ram, MSG_W).unwrap_or_default();
    let modal = crate::pause_root::draw::profile_dialog(ram)
        .and_then(|a| rd(ram, a))
        .unwrap_or_default();
    if s.last != (msg, modal) {
        if std::env::var_os("RAC_E47").is_some() {
            eprintln!(
                "pc-save: field={field} msg={msg} modal={modal} slot={:?} busy={}",
                rd(ram, nm1_slots::BOX),
                server.busy()
            );
        }
        s.last = (msg, modal);
    }
    if server.busy() && matches!(msg, 16 | 17 | 25 | 29) {
        mark(field);
    }
    if server.r#gen == s.last_gen && !s.pending {
        return;
    }
    // A readable but unformatted imported container must not invoke a destructive format.
    if server.loaded
        && let Some(card) = server.cards[0].as_mut()
    {
        card.formatted = true;
    }
    s.last_gen = server.r#gen;
    if let Some(bytes) = mc::pending_bytes(&s.path.to_string_lossy()) {
        if !s.pending {
            let why = profile_save::failure(&s.path, bytes.len());
            eprintln!("pc-save: failed field={field} reason={why}");
            s.error = Some(why);
            s.release = true;
        }
        s.pending = true;
    } else {
        if s.pending {
            eprintln!("pc-save: save recovered field={field}");
            s.error = None;
            if s.muted {
                mc::set_persist(Some(s.path.to_string_lossy().into_owned()));
            }
        }
        s.pending = false;
        s.muted = false;
        let modified = s.path.metadata().and_then(|m| m.modified()).ok();
        if modified.is_some() && s.modified != modified {
            s.modified = modified;
            if matches!(msg, 16 | 17 | 25 | 28 | 29) { mark(field); }
            eprintln!("pc-save: on disk field={field} msg={msg}");
        }
    }
}

// Handle only the live dialog dispatch, never a look-alike caption on another page.
pub fn answer(ram: &mut [u8], field: u64, buttons: &mut u16) {
    if !crate::modern2_style::style().modern() {
        return;
    }
    let flag = crate::pause_root::draw::profile_dialog(ram);
    let tutorial = flag.filter(|&a| rd(ram, a) == Some(2));
    let mut g = STATE.lock().unwrap();
    let Some(s) = g.as_mut() else { return };
    if let Some(f) = tutorial {
        // PAL case 2 checks the elapsed counter and the Cross edge, then sets the
        // seen bit and dismisses itself. Leave those side effects to the game.
        ram[(f + 0x1c) as usize..(f + 0x20) as usize].copy_from_slice(&101u32.to_le_bytes());
        ram[(f + 0x20) as usize..(f + 0x24) as usize].fill(0);
        if !s.held {
            eprintln!("pc-save: continue field={field}");
        }
        *buttons = if s.held { 0 } else { OK };
        s.held = !s.held;
    } else {
        s.held = false;
        if crate::story_menu::card::creating() {
            *buttons = 0x20;
        }
    }
    if s.muted
        && (crate::modern2_save::facts().is_some_and(|f| f.kind.saves())
            || rd(ram, nm1_slots::MODE_W) == Some(2) && rd(ram, nm1_slots::STATE_W) == Some(7))
    {
        mc::set_persist(Some(s.path.to_string_lossy().into_owned()));
        s.muted = false;
    }
}

pub fn input(buttons: &mut u16) -> bool {
    let mut g = STATE.lock().unwrap();
    let Some(s) = g.as_mut() else { return false };
    if s.error.is_none() && !s.release {
        return false;
    }
    if !crate::modern2_style::style().modern() {
        return false;
    }
    let raw = *buttons & (OK | BACK);
    let click = CLICK.swap(0, Relaxed);
    *buttons = 0;
    if s.release && click == 0 {
        s.release = raw != 0;
        return true;
    }
    let key = raw | click;
    if key & OK != 0 {
        s.release = true;
        if s.pending {
            if mc::flush_pending() {
                eprintln!("pc-save: retry succeeded");
                s.error = None;
            } else {
                eprintln!("pc-save: retry failed");
                s.error = Some(profile_save::failure(
                    &s.path,
                    mc::pending_bytes(&s.path.to_string_lossy()).map_or(0, |v| v.len()),
                ));
            }
        } else {
            s.error = profile_save::ensure(&s.path).err().map(|e| e.to_string());
        }
    } else if key & BACK != 0 {
        eprintln!("pc-save: continue after error");
        s.error = None;
        s.release = true;
        if s.pending {
            mc::set_persist(None);
            s.muted = true;
        }
    }
    true
}

pub fn event(pos: Option<(f32, f32)>, win: (u32, u32), event: &WindowEvent) -> bool {
    if let WindowEvent::KeyboardInput { event: key, .. } = event {
        use winit::keyboard::{KeyCode, PhysicalKey};
        if key.state == ElementState::Pressed
            && !key.repeat
            && STATE
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|s| s.error.is_some())
            && crate::modern2_style::style().modern()
        {
            let code = match key.physical_key {
                PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => OK,
                PhysicalKey::Code(KeyCode::Escape) => BACK,
                _ => return false,
            };
            CLICK.store(code, Relaxed);
            return true;
        }
    }
    if !matches!(
        event,
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            ..
        }
    ) || !STATE
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| s.error.is_some())
    {
        return false;
    }
    if !crate::modern2_style::style().modern() {
        return false;
    }
    if let Some((x, y)) = pos {
        let (x, y) = Scale::fit(win.0, win.1).to_design(x, y);
        if (469.0..525.0).contains(&y) {
            if (222.0..622.0).contains(&x) {
                CLICK.store(OK, Relaxed);
            }
            if (658.0..1058.0).contains(&x) {
                CLICK.store(BACK, Relaxed);
            }
        }
    }
    true
}

pub fn loading(g: &mut Gpu, field: u64) {
    let label = word(&[
        "LOADING",
        "CHARGEMENT",
        "L\u{c4}DT",
        "CARGANDO",
        "CARICAMENTO",
    ]);
    g.ui_gpu
        .set_scene(passage::transition(Phase::Load(1), field, &label));
}

pub fn draw(g: &mut Gpu, field: u64) {
    if !crate::modern2_style::style().modern() {
        return;
    }
    if crate::retail_ui::screens::tutorial(field) && !rac_engine::ui::is_open()
        && !crate::omni_pc::modal() {
        // The modal also has a separately submitted native notice. Let
        // the world and HUD through while the actual game accepts Continue.
        g.ui_gpu.discard_pending_page();
    }
    let error = STATE.lock().unwrap().as_ref().and_then(|s| s.error.clone());
    if let Some(reason) = error {
        crate::story_menu::card::failure(g, &reason);
    } else if field != 0 && field <= MARK.load(Relaxed) {
        crate::story_menu::card::mark(g);
    }
}

// Keep live bank IDs, including slot 1-A aliases. No mutation of PAL text or save data.
fn replacement(id: u32) -> Option<String> {
    Some(match id {
        0x1ab
        | 0x1ad..=0x1af
        | 0x1b8
        | 0x1bc
        | 0x1753..=0x1756
        | 0x17f4..=0x17f6
        | 0x1b90
        | 0x1ebb
        | 0x1ebc
        | 0xb75 => String::new(),
        0x1ac | 0x1757 => word(&["Loading", "Chargement", "Laden", "Cargando", "Caricamento"]),
        0x1a6 | 0x1a7 | 0x1761 | 0x1762 => word(&[
            "Overwrite this save?",
            "\u{c9}craser cette sauvegarde ?",
            "Spielstand \u{fc}berschreiben?",
            "\u{bf}Sobrescribir esta partida?",
            "Sovrascrivere il salvataggio?",
        ]),
        0x198 | 0x199 | 0x1759 | 0x175a | 0x1fd8 | 0x1fd9 => word(&[
            "Not enough space to save.",
            "Espace insuffisant.",
            "Zu wenig Speicherplatz.",
            "Espacio insuficiente.",
            "Spazio insufficiente.",
        ]),
        0x194 | 0x1aa | 0x1b0 | 0x1b2 | 0x1b3 | 0x1758 | 0x175b | 0x175c => word(&[
            "Could not save. Save manually to resume auto-save.",
            "Sauvegarde impossible. Sauvegardez manuellement.",
            "Speichern fehlgeschlagen. Bitte manuell speichern.",
            "No se pudo guardar. Guarda manualmente.",
            "Salvataggio non riuscito. Salva manualmente.",
        ]),
        0x1b1 | 0x175d => word(&[
            "Could not load this save.",
            "Chargement impossible.",
            "Laden fehlgeschlagen.",
            "No se pudo cargar.",
            "Caricamento non riuscito.",
        ]),
        0x17fa | 0x17fb | 0x18cf | 0x1b94 | 0x1b4 | 0x1283 => word(&[
            "Check earlier games for saves",
            "Rechercher les sauvegardes des jeux pr\u{e9}c\u{e9}dents",
            "Fr\u{fc}here Spiele nach Spielst\u{e4}nden durchsuchen",
            "Buscar partidas de juegos anteriores",
            "Cerca salvataggi dei giochi precedenti",
        ]),
        0x195
        | 0x196
        | 0x19b..=0x1a5
        | 0x1b7
        | 0x1751
        | 0x175e..=0x1760
        | 0x1763
        | 0x1764
        | 0x1fda
        | 0x1fdb => word(&[
            "No save found.",
            "Aucune sauvegarde.",
            "Kein Spielstand gefunden.",
            "No hay partidas guardadas.",
            "Nessun salvataggio.",
        ]),
        _ => return None,
    })
}

#[derive(Default)]
struct CopyBank {
    key: (u32, u32, u32, usize),
    text: std::collections::HashMap<Vec<u8>, String>,
}
thread_local! { static COPY: std::cell::RefCell<CopyBank> = Default::default(); }
pub(crate) fn bank(ram: &[u8], root: u32) {
    let Some((base, n)) = crate::menu_sites::text_bank(ram, root) else {
        return;
    };
    COPY.with_borrow_mut(|b| {
        let key = (
            base,
            n,
            rd(ram, base).unwrap_or_default(),
            crate::l10n::lang(),
        );
        if b.key == key {
            return;
        }
        b.key = key;
        b.text.clear();
        for row in (0..n).map(|k| base + 16 * k) {
            let Some(copy) = rd(ram, row + 4).and_then(replacement) else {
                continue;
            };
            let Some(p) = rd(ram, row).map(|v| v as usize) else {
                continue;
            };
            let Some(bytes) = ram.get(p..(p + 768).min(ram.len())) else {
                continue;
            };
            let raw = bytes.split(|&v| v == 0).next().unwrap_or_default();
            if raw.len() >= 8 {
                b.text.insert(raw.to_vec(), copy);
            }
        }
    });
}
pub(crate) fn copy(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 8 {
        return None;
    }
    COPY.with_borrow(|b| b.text.get(bytes).cloned())
        .filter(|_| crate::modern2_style::style().modern())
}

// Generic locked panels are captured separately from the native slot pages.
// Check the actual title/overlay dispatch so another question with an idle
// save server in the background cannot disappear.
pub(crate) fn owned_panel(ram:&[u8])->bool {
    let msg=rd(ram,MSG_W).unwrap_or_default();
    let front=matches!(rd(ram,nm1_slots::BOX),Some(2|3))
        && crate::nm1_native::BOX_HEAD.iter().enumerate().all(|(i,&w)|
            rd(ram,crate::nm1_native::BOX_H+4*i as u32)==Some(w));
    if front { return matches!(msg,3..=10|12..=17|19..=27|29..=33); }
    let modal=crate::pause_root::draw::profile_dialog(ram).and_then(|a|rd(ram,a));
    if modal==Some(2) {return true;}
    if crate::story_menu::card::pause() {return true;}
    let progress=matches!(msg,9|10|12|13|16|17|23|25|29..=32);
    (modal==Some(1) && progress) ||
        (crate::modern2_save::facts().is_some() && (progress || msg==33))
}
