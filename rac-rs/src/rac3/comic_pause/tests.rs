use super::*;

fn view(cur: usize) -> View {
	View {
		site: Site { draw: 0, page: 0, rows: 0, close: 0 },
		cur, live: [true; 3], ask: None, pal: None,
	}
}

#[test]
fn restart_and_exit_require_separate_acceptance() {
	for i in [1, 2] {
		let mut f = view(i);
		assert_eq!(decide(&mut f, Action::Accept), Some(Action::Move(i)));
		assert_eq!(f.ask, Some(i));
		assert_eq!(decide(&mut f, Action::Pick(0)), None);
		assert_eq!(decide(&mut f, Action::Move(3 - i)), None);
		assert_eq!(decide(&mut f, Action::Back), None);
		assert_eq!(f, view(i));
		assert_eq!(decide(&mut f, Action::Pick(i)), Some(Action::Move(i)));
		assert_eq!(decide(&mut f, Action::Accept), Some(Action::Pick(i)));
		assert_eq!(f.ask, None);
	}
}

#[test]
fn resume_is_direct_and_disabled_actions_cannot_be_clicked() {
	let mut f = view(0);
	f.live[1] = false;
	assert_eq!(decide(&mut f, Action::Pick(1)), None);
	assert_eq!(decide(&mut f, Action::Pick(3)), None);
	assert_eq!(decide(&mut f, Action::Accept), Some(Action::Pick(0)));
	assert_eq!(decide(&mut f, Action::Back), Some(Action::Pick(0)));
}

#[test]
fn private_comic_pause_capture_when_available() {
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runs/web48pause/end.ram");
	let Ok(mut ram) = std::fs::read(path) else { return };
	let roots = crate::pause_root::scan_sig(&ram, &crate::modern_open::CODE_RANGES);
	let f = roots.into_iter().filter_map(|root| decode(&ram, root)).find_map(|s| read(&ram, s)).unwrap();
	assert_eq!(f.cur, 0);
	assert_eq!(f.live, [true; 3]);
	assert_eq!(f.site.page, 0x1e0200);
	ram[f.site.page as usize] = 0;
	assert!(read(&ram, f.site).is_none());
}
