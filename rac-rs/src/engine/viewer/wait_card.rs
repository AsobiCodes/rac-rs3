//! [PC] The loading page of a map whose files are still coming (`level_gate.rs`), and the question before the game goes there. The port's own
//! style (UI 3.0) in the kit's 1280 x 720 design space, drawn by the render thread like every other page: no picture of the console's own loading
//! screen, no game named. The caller gives the facts and the language (0 English, 1 French, 2 German, 3 Spanish, 4 Italian).
use crate::level_gate::Progress;
use crate::ui::font::FontMeasure;
use crate::ui::kit::skin2 as k;
use crate::ui::kit::text::wrap;
use crate::ui::orbit::paint::{self, GOLD, ICE, INK, PALE, WHITE};
use crate::ui::prim::{Align, FontRole, GlyphKind, Prim, Rect, Rgba};

type T5 = [&'static str; 5];

const TITLE: T5 = ["This place is still loading", "Ce lieu est en cours de chargement", "Dieser Ort wird noch geladen", "Este lugar aún se está cargando", "Questo luogo è ancora in caricamento"];
const GOES_ON: T5 = [
	"The game goes on by itself as soon as it is ready.",
	"Le jeu continue tout seul dès que c'est prêt.",
	"Das Spiel geht von selbst weiter, sobald alles bereit ist.",
	"El juego continúa solo en cuanto esté listo.",
	"Il gioco prosegue da solo appena è pronto.",
];
const PAUSED: T5 = [
	"The installation is paused. Open the launcher to go on.",
	"L'installation est en pause. Ouvrez le lanceur pour continuer.",
	"Die Installation ist angehalten. Öffne den Launcher, damit es weitergeht.",
	"La instalación está en pausa. Abre el lanzador para continuar.",
	"L'installazione è in pausa. Apri il launcher per continuare.",
];
const READING: T5 = ["Almost there", "Presque prêt", "Gleich geht es los", "Casi listo", "Quasi pronto"];
const WHOLE: T5 = ["Whole installation", "Installation complète", "Gesamte Installation", "Instalación completa", "Installazione completa"];
const REFUSED_ONE: T5 = ["1 file could not be used", "1 fichier n'a pas pu être utilisé", "1 Datei konnte nicht verwendet werden", "No se pudo usar 1 archivo", "1 file non è utilizzabile"];
const REFUSED: T5 = ["files could not be used", "fichiers n'ont pas pu être utilisés", "Dateien konnten nicht verwendet werden", "archivos no se pudieron usar", "file non sono utilizzabili"];
const TO_TITLE: T5 = ["Back to the title", "Retour au titre", "Zurück zum Titel", "Volver al título", "Torna al titolo"];
const LEAVE_ASK: T5 = [
	"Go back to the title? What you did since your last save is lost.",
	"Revenir au titre ? Ce que vous avez fait depuis la dernière sauvegarde sera perdu.",
	"Zurück zum Titel? Was du seit dem letzten Speichern gemacht hast, geht verloren.",
	"¿Volver al título? Se perderá lo que hayas hecho desde la última partida guardada.",
	"Tornare al titolo? Quello che hai fatto dopo l'ultimo salvataggio andrà perso.",
];
const YES: T5 = ["Yes", "Oui", "Ja", "Sí", "Sì"];
const NO: T5 = ["No", "Non", "Nein", "No", "No"];
const GO_ASK: T5 = [
	"You can stay here and play on, or go now and wait there.",
	"Vous pouvez rester ici et continuer à jouer, ou partir et attendre là-bas.",
	"Du kannst hier bleiben und weiterspielen, oder jetzt fliegen und dort warten.",
	"Puedes quedarte aquí y seguir jugando, o ir ahora y esperar allí.",
	"Puoi restare qui e continuare a giocare, oppure andare ora e aspettare lì.",
];
const GO: T5 = ["Go and wait", "Partir et attendre", "Fliegen und warten", "Ir y esperar", "Vai e aspetta"];
const STAY: T5 = ["Stay here", "Rester ici", "Hier bleiben", "Quedarse aquí", "Resta qui"];

/// The two answers a page can offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
	Yes,
	No,
}

/// How a button is named: the key's text, or the pad's symbol.
#[derive(Clone, Copy, Debug)]
pub enum Key {
	Name(&'static str),
	Pad(GlyphKind),
}

#[derive(Clone, Debug)]
pub enum Page {
	/// The game is held. `No` on it = back to the title.
	Waiting { reading: bool },
	/// Back to the title?
	Leave,
	/// Asked before the flight.
	Go,
}

pub struct View<'a> {
	pub page: Page,
	pub progress: &'a Progress,
	/// Files that are there but unusable (`refused::count`).
	pub refused: usize,
	pub lang: usize,
	pub yes: Key,
	pub no: Key,
	/// Seconds since the page came up (movement only).
	pub time: f32,
}

const PANEL: Rect = Rect { x: 240.0, y: 196.0, w: 800.0, h: 262.0 };
const LEFT: Rect = Rect { x: 240.0, y: 482.0, w: 388.0, h: 58.0 };
const RIGHT: Rect = Rect { x: 652.0, y: 482.0, w: 388.0, h: 58.0 };
const WAY_BACK: Rect = Rect { x: 446.0, y: 482.0, w: 388.0, h: 58.0 };

/// The answer under a point of the design space.
pub fn hit(page: &Page, x: f32, y: f32) -> Option<Answer> {
	match page {
		Page::Waiting { reading: true } => None,
		Page::Waiting { .. } => WAY_BACK.contains(x, y).then_some(Answer::No),
		_ if LEFT.contains(x, y) => Some(Answer::Yes),
		_ => RIGHT.contains(x, y).then_some(Answer::No),
	}
}

fn flat(out: &mut Vec<Prim>, r: Rect, c: Rgba) {
	k::chamfer(out, r, 0.0, c, c, None, None);
}

/// A sentence in at most `rows` lines from `y` down, smaller when it is long.
fn sentence(out: &mut Vec<Prim>, y: f32, size: f32, rows: usize, c: Rgba, s: &str) {
	let mut px = size;
	let lines = loop {
		let v = wrap(&FontMeasure, FontRole::SemiBold, px, s, PANEL.w - 88.0);
		if v.len() <= rows || px <= 14.0 {
			break v;
		}
		px -= 1.0;
	};
	for (i, l) in lines.iter().take(rows).enumerate() {
		k::text(out, PANEL.x + 44.0, y + i as f32 * (px + 7.0), FontRole::SemiBold, px, c, Align::Left, PANEL.w - 88.0, 0.0, l);
	}
}

fn button(out: &mut Vec<Prim>, r: Rect, key: Key, text: &str) {
	paint::glass(out, r);
	let y = r.y + r.h * 0.5;
	match key {
		Key::Name(n) => {
			k::chamfer(out, Rect::new(r.x + 18.0, y - 17.0, 76.0, 34.0), 7.0, INK, INK, Some((1.0, GOLD)), None);
			paint::label(out, r.x + 56.0, y, 68.0, 19.0, GOLD, Align::Center, n);
		}
		Key::Pad(kind) => out.push(Prim::Glyph { rect: Rect::new(r.x + 38.0, y - 18.0, 36.0, 36.0), kind, colour: ICE }),
	}
	k::text(out, r.x + 110.0, y, FontRole::SemiBold, 22.0, WHITE, Align::Left, r.w - 128.0, 0.0, text);
}

/// Twelve points in a ring, the bright one goes round: it shows that the program lives, not how long it takes.
fn ring(out: &mut Vec<Prim>, x: f32, y: f32, time: f32, still: bool) {
	let head = (time * 10.0) as i32;
	for n in 0..12 {
		let a = n as f32 * std::f32::consts::TAU / 12.0;
		let age = (head - n).rem_euclid(12) as f32;
		let c = if still { PALE.tint(0.35) } else { ICE.tint(1.0 - age * 0.075) };
		out.push(Prim::RRect { rect: Rect::new(x + a.cos() * 17.0 - 2.5, y + a.sin() * 17.0 - 2.5, 5.0, 5.0), radius: 2.5, fill: c, border: None });
	}
}

/// The whole page (`Waiting`, `Leave`: over black; `Go`: over the page the player is on).
pub fn page(v: &View) -> Vec<Prim> {
	let mut out = Vec::new();
	let l = v.lang.min(4);
	if matches!(v.page, Page::Go) {
		out.push(Prim::Backdrop { blur_px: 0.0, scrim: Rgba::rgba(2, 8, 18, 0.72) });
	}
	paint::glass(&mut out, PANEL);
	let paused = v.progress.paused && !matches!(v.page, Page::Waiting { reading: true });
	paint::label(&mut out, PANEL.x + 44.0, PANEL.y + 44.0, PANEL.w - 150.0, 32.0, WHITE, Align::Left, TITLE[l]);
	ring(&mut out, PANEL.x + PANEL.w - 58.0, PANEL.y + 44.0, v.time, paused);
	let text = match v.page {
		Page::Waiting { reading: true } => READING[l],
		Page::Waiting { .. } if paused => PAUSED[l],
		Page::Waiting { .. } => GOES_ON[l],
		Page::Leave => LEAVE_ASK[l],
		Page::Go => GO_ASK[l],
	};
	sentence(&mut out, PANEL.y + 88.0, 21.0, 2, if paused { GOLD } else { PALE }, text);
	let bar = Rect::new(PANEL.x + 44.0, PANEL.y + 158.0, PANEL.w - 88.0, 8.0);
	flat(&mut out, bar, PALE.tint(0.22));
	let share = if matches!(v.page, Page::Waiting { reading: true }) { 100 } else { v.progress.percent.min(100) };
	if share > 0 {
		k::glow_bar(&mut out, Rect::new(bar.x, bar.y, bar.w * share as f32 / 100.0, bar.h), if paused { GOLD } else { ICE }, 5.0);
	}
	k::text(&mut out, bar.x, bar.y + 27.0, FontRole::SemiBold, 17.0, PALE, Align::Left, 480.0, 0.0, WHOLE[l]);
	k::text(&mut out, bar.x + bar.w, bar.y + 27.0, FontRole::SemiBold, 17.0, WHITE, Align::Right, 120.0, 0.0, &format!("{share} %"));
	// One last line: the launcher's own words while it works; for a paused one, `Go` still has to say what to do.
	let note = match (paused, &v.page) {
		(true, Page::Waiting { .. }) => "",
		(true, _) => PAUSED[l],
		(false, _) => v.progress.line.as_str(),
	};
	if !note.is_empty() {
		sentence(&mut out, bar.y + 55.0, 17.0, 1, if paused { GOLD } else { PALE }, note);
	}
	if v.refused > 0 {
		let t = if v.refused == 1 { REFUSED_ONE[l].to_string() } else { format!("{} {}", v.refused, REFUSED[l]) };
		sentence(&mut out, bar.y + 81.0, 16.0, 1, GOLD, &t);
	}
	match v.page {
		Page::Waiting { reading: true } => (),
		Page::Waiting { .. } => button(&mut out, WAY_BACK, v.no, TO_TITLE[l]),
		Page::Leave => {
			button(&mut out, LEFT, v.yes, YES[l]);
			button(&mut out, RIGHT, v.no, NO[l]);
		}
		Page::Go => {
			button(&mut out, LEFT, v.yes, GO[l]);
			button(&mut out, RIGHT, v.no, STAY[l]);
		}
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::ui::kit::text::TextMeasure;

	const PAGES: [Page; 4] = [Page::Waiting { reading: false }, Page::Waiting { reading: true }, Page::Leave, Page::Go];

	/// No text is wider than its place, in any language, and the fonts have every letter.
	#[test]
	fn every_text_fits() {
		let mut all = Vec::new();
		for lang in 0..5 {
			for page_ in &PAGES {
				for paused in [false, true] {
					let progress = Progress { paused, percent: 63, line: "Planet 14 of 27: building the level".into() };
					let v = View { page: page_.clone(), progress: &progress, refused: 12, lang, yes: Key::Name("Enter"), no: Key::Name("Esc"), time: 0.4 };
					for p in page(&v) {
						if let Prim::Text(t) = p {
							let w = FontMeasure.width(t.role, t.px, &t.text);
							assert!(t.max_w <= 0.0 || w <= t.max_w + 0.5, "{lang} {page_:?}: {:?} is {w} wide, place {}", t.text, t.max_w);
							all.push(t.text.clone());
						}
					}
				}
			}
		}
		assert!(crate::ui::fit::missing_in(&all).is_empty());
	}

	#[test]
	fn the_mouse_finds_the_buttons() {
		assert_eq!(hit(&Page::Go, 300.0, 500.0), Some(Answer::Yes));
		assert_eq!(hit(&Page::Leave, 900.0, 500.0), Some(Answer::No));
		assert_eq!(hit(&Page::Waiting { reading: false }, 640.0, 500.0), Some(Answer::No));
		assert_eq!(hit(&Page::Waiting { reading: true }, 640.0, 500.0), None);
		assert_eq!(hit(&Page::Go, 640.0, 300.0), None);
	}
}
