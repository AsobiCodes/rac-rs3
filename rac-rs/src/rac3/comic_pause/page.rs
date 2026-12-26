use super::{Action, View, picture, request};
use crate::host_screens;
use rac_engine::ui::kit::{Scale, choice_panel::{self, Choices, Hit, Panel}};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};

struct Shown {
	view: View,
	scale: Scale,
	panel: Panel,
	hover: Option<usize>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

pub fn shown() -> bool {
	SHOWN.lock().unwrap().is_some()
}

const LABELS: [[&str; 5]; 3] = [
	["Continue", "Continuer", "Fortsetzen", "Continuar", "Continua"],
	["Restart Level", "Recommencer le niveau", "Level neu starten", "Reiniciar nivel", "Ricomincia livello"],
	["Exit Vid-Comic", "Quitter la BD", "Comic verlassen", "Salir del cómic", "Esci dal fumetto"],
];

pub fn page(g: &mut Gpu, pic: u64) -> bool {
	let Some(view) = picture(pic).filter(|_| crate::modern2_style::style().modern()) else {
		*SHOWN.lock().unwrap() = None;
		return false;
	};
	host_screens::device_frame();
	let look = host_screens::look();
	let lang = look.lang.min(4);
	let pal = view.pal.as_ref();
	let rows = [0, 1, 2].map(|i| (pal.map_or(LABELS[i][lang], |p| p.get(i)), view.live[i]));
	let question = view.ask.map(|i| match i {
		1 => ["Restart this level?", "Recommencer ce niveau ?", "Level neu starten?", "¿Reiniciar el nivel?", "Ricominciare il livello?"][lang],
		_ => ["Exit the Vid-Comic?", "Quitter la BD ?", "Comic verlassen?", "¿Salir del cómic?", "Uscire dal fumetto?"][lang],
	});
	let (accept, back) = if question.is_some() {
		(["Yes", "Oui", "Ja", "Sí", "Sì"][lang], ["No", "Non", "Nein", "No", "No"][lang])
	} else {
		(["Select", "Choisir", "Auswählen", "Elegir", "Seleziona"][lang], ["Back", "Retour", "Zurück", "Volver", "Indietro"][lang])
	};
	let (accept, back) = pal.map_or((accept, back), |p| (p.get(4), p.get(5)));
	let mut panel = choice_panel::draw(Choices {
		title: pal.map_or(["Paused", "Pause", "Pause", "Pausa", "Pausa"][lang], |p| p.get(3)),
		rows: &rows, current: view.cur, question, accept, back,
	}, look.device, look.glyphs);
	host_screens::commit_page(g, std::mem::take(&mut panel.prims));
	let mut guard = SHOWN.lock().unwrap();
	let hover = guard.as_ref().filter(|s| s.view.ask == view.ask && s.view.site == view.site).and_then(|s| s.hover);
	let (w, h) = g.win_size();
	*guard = Some(Shown { view, scale: Scale::fit(w, h), panel, hover });
	true
}

pub fn event(pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	let mut guard = SHOWN.lock().unwrap();
	let Some(s) = guard.as_mut() else { return false };
	let hit = pos.and_then(|(x, y)| {
		let (dx, dy) = s.scale.to_design(x, y);
		s.panel.hit(dx, dy)
	});
	match event {
		WindowEvent::CursorMoved { .. } => {
			let row = if let Some(Hit::Row(i)) = hit { Some(i) } else { None };
			if row != s.hover {
				s.hover = row;
				if let Some(i) = row { request(s.view, Action::Move(i)); }
			}
		}
		WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => match (button, hit) {
			(MouseButton::Right, _) | (MouseButton::Left, Some(Hit::Back)) => request(s.view, Action::Back),
			(MouseButton::Left, Some(Hit::Accept)) => request(s.view, Action::Accept),
			(MouseButton::Left, Some(Hit::Row(i))) => request(s.view, Action::Pick(i)),
			_ => {}
		},
		_ => return false,
	}
	true
}
