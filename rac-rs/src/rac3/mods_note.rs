//! [PC] One line on the screen when a file of the mods was damaged or could not be read (engine omni/mods_keep.rs, no retail counterpart).
use rac_engine::omni::mods_keep::{self, Note};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SHOWN: Duration = Duration::from_secs(12);
static NOW: Mutex<Option<(Note, Instant)>> = Mutex::new(None);

const LIST_COPY: [&str; 5] = ["The list of your mods was damaged. Its last good copy is in use.", "La liste de vos mods \u{e9}tait endommag\u{e9}e. Sa derni\u{e8}re copie est utilis\u{e9}e.",
	"Die Liste deiner Mods war besch\u{e4}digt. Ihre letzte gute Kopie wird benutzt.", "La lista de tus mods estaba da\u{f1}ada. Se usa su \u{fa}ltima copia.", "L'elenco delle mod era danneggiato. Viene usata l'ultima copia."];
const LIST_NONE: [&str; 5] = ["The list of your mods was damaged: no mod is on. Switch them on again in Options.", "La liste de vos mods \u{e9}tait endommag\u{e9}e : aucun mod n'est actif. R\u{e9}activez-les dans les options.",
	"Die Liste deiner Mods war besch\u{e4}digt: Keine Mod ist an. Schalte sie in den Optionen wieder ein.", "La lista de tus mods estaba da\u{f1}ada: no hay mods activos. Act\u{ed}valos de nuevo en las opciones.",
	"L'elenco delle mod era danneggiato: nessuna mod \u{e8} attiva. Riattivale nelle opzioni."];
const SET_COPY: [&str; 5] = ["The settings of your mods were damaged. Their last good copy is in use.", "Les r\u{e9}glages de vos mods \u{e9}taient endommag\u{e9}s. Leur derni\u{e8}re copie est utilis\u{e9}e.",
	"Die Einstellungen deiner Mods waren besch\u{e4}digt. Ihre letzte gute Kopie wird benutzt.", "Los ajustes de tus mods estaban da\u{f1}ados. Se usa su \u{fa}ltima copia.", "Le impostazioni delle mod erano danneggiate. Viene usata l'ultima copia."];
const SET_NONE: [&str; 5] = ["The settings of your mods were damaged. They are back at their defaults.", "Les r\u{e9}glages de vos mods \u{e9}taient endommag\u{e9}s. Les valeurs par d\u{e9}faut sont r\u{e9}tablies.",
	"Die Einstellungen deiner Mods waren besch\u{e4}digt. Es gelten wieder die Standardwerte.", "Los ajustes de tus mods estaban da\u{f1}ados. Vuelven a sus valores predeterminados.", "Le impostazioni delle mod erano danneggiate. Sono tornate ai valori predefiniti."];

/// Every redraw.
pub(crate) fn draw(hud: &mut Vec<rac_engine::overlay::Quad>, w: f32, h: f32) {
	let Ok(mut n) = NOW.lock() else { return };
	if n.is_some_and(|(_, t)| t.elapsed() > SHOWN) {
		*n = None;
	}
	if n.is_none() {
		*n = mods_keep::take_note().map(|x| (x, Instant::now()));
	}
	let Some((note, _)) = *n else { return };
	let s = match (note.list, note.copy) {
		(true, true) => LIST_COPY,
		(true, false) => LIST_NONE,
		(false, true) => SET_COPY,
		(false, false) => SET_NONE,
	}[crate::l10n::lang().min(4)];
	let size = (h / 45.0).max(12.0);
	let x = (w - rac_engine::overlay::text_width(s, size)) / 2.0;
	rac_engine::overlay::text(hud, s, x, h * 0.82, size, [1.0, 0.85, 0.4, 1.0]);
}
