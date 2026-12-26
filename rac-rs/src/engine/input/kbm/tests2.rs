//! [b159 CONTROLS2] Situations, layouts, migration, toggles, ramp, interaction, wheel option, prompt names.
use super::opts::{self, Opt};
use super::rows as r;
use super::sit::{DRIVE, FLY, FOOT};
use super::*;
use winit::keyboard::KeyCode as K;

static A: [ActionDef; 18] = [
	r::FORWARD, r::BACKWARD, r::LEFT, r::RIGHT, r::JUMP.pad(0), r::CROUCH.pad(5), r::INTERACT, r::WRENCH.pad(2), r::PAUSE.pad(6), r::FIRE.pad(1), r::QUICK_SELECT.pad(3),
	r::NEXT_WEAPON, r::PREV_WEAPON, r::ZOOM_IN, r::ZOOM_OUT, r::DRIVE_ACCEL, r::DRIVE_LEFT, r::DRIVE_RIGHT,
];
static AX: [AxisMap; 2] = [AxisMap { sits: DRIVE, axis: Axis::Throttle, out: AxisOut::Buttons { neg: 0x80, pos: 0x40 } }, AxisMap { sits: DRIVE | FLY, axis: Axis::Steer, out: AxisOut::Stick { index: 2, sign: 1, dead: 27 } }];
static T: Table = Table { actions: &A, menu: &[], axes: &AX, interact_fallback: 0x10 };

fn play_in(sit: Sit, offer: Offer) -> Ctx {
	Ctx { menu: None, play: Play { sit, offer, steer_ad: false }, layout: Layout::Modern }
}

fn key(k: K) -> Input {
	Input::Key(k)
}

fn run(h: &mut Hand, keys: &[Input], c: &Ctx) -> Out {
	h.field(&T, &Binds::of(&T, c.layout), &|i| keys.contains(&i), c, 0.02)
}

#[test]
fn a_key_does_what_the_situation_says() {
	let b = Binds::defaults(&T);
	let w = |i: Input| i == key(K::KeyW);
	let o = eval(&T, &b, &w, &play_in(Sit::Foot, Offer::Nothing));
	assert_eq!((o.buttons, o.sticks[3]), (0, 0x01), "on foot W runs");
	let o = eval(&T, &b, &w, &play_in(Sit::Drive, Offer::Nothing));
	assert_eq!((o.buttons, o.sticks), (0x40, [0x80; 4]), "in a vehicle W accelerates");
	let space = |i: Input| i == key(K::Space);
	assert_eq!(eval(&T, &b, &space, &play_in(Sit::Drive, Offer::Nothing)).buttons, 0);
	// The Classic layout: the same PS2 buttons everywhere.
	let c = Binds::of(&T, Layout::Classic);
	for s in [Sit::Foot, Sit::Drive, Sit::Fly] {
		let mut x = play_in(s, Offer::Nothing);
		x.layout = Layout::Classic;
		assert_eq!(eval(&T, &c, &space, &x).buttons, 0x40, "{s:?}");
		assert_eq!(eval(&T, &c, &w, &x).sticks[3], 0x01, "{s:?}");
	}
}

#[test]
fn interact_presses_what_is_offered_and_only_then() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	opts::load(None);
	let f = [key(K::KeyF)];
	let mut h = Hand::new();
	assert_eq!(run(&mut h, &f, &play_in(Sit::Foot, Offer::Nothing)).buttons, 0, "F never opens the wheel");
	for _ in 0..40 {
		run(&mut h, &f, &play_in(Sit::Foot, Offer::Nothing));
	}
	assert_eq!(run(&mut h, &f, &play_in(Sit::Foot, Offer::Button(0x10))).buttons, 0, "held from earlier: no");
	run(&mut h, &[], &play_in(Sit::Foot, Offer::Button(0x10)));
	assert_eq!(run(&mut h, &f, &play_in(Sit::Foot, Offer::Button(0x40))).buttons, 0x40, "the button the game names");
	assert_eq!(run(&mut h, &f, &play_in(Sit::Foot, Offer::Nothing)).buttons, 0x40, "stays down with the key");
	run(&mut h, &[], &play_in(Sit::Foot, Offer::Nothing));
	assert_eq!(run(&mut h, &f, &play_in(Sit::Foot, Offer::Unknown)).buttons, 0x10, "unproven disc: Triangle, as before");
	// Hold.
	opts::load(Some("interact:1"));
	let mut h = Hand::new();
	let seen: Vec<bool> = (0..30).map(|_| run(&mut h, &f, &play_in(Sit::Foot, Offer::Button(0x10))).buttons != 0).collect();
	assert!(!seen[0] && !seen[10] && seen[25]);
	opts::load(None);
}

#[test]
fn toggles_and_the_throttle_lets_go_on_back() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	opts::load(Some("crouch:1,accel:1"));
	let c = play_in(Sit::Foot, Offer::Nothing);
	let mut h = Hand::new();
	let ctrl = [key(K::ControlLeft)];
	assert_eq!(run(&mut h, &ctrl, &c).buttons, 8);
	assert_eq!(run(&mut h, &[], &c).buttons, 8, "stays on");
	assert_eq!(run(&mut h, &ctrl, &c).buttons, 0, "the next press ends it");
	let d = play_in(Sit::Drive, Offer::Nothing);
	run(&mut h, &[], &d);
	run(&mut h, &[key(K::KeyW)], &d);
	assert_eq!(run(&mut h, &[], &d).buttons, 0x40, "keeps driving");
	assert_eq!(run(&mut h, &[key(K::KeyS)], &d).buttons, 0);
	assert_eq!(run(&mut h, &[], &d).buttons, 0);
	opts::load(None);
}

#[test]
fn a_steering_key_is_soft_and_comes_back() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	opts::load(None);
	let d = play_in(Sit::Drive, Offer::Nothing);
	let mut h = Hand::new();
	let right: Vec<u8> = (0..10).map(|_| run(&mut h, &[key(K::KeyD)], &d).sticks[2]).collect();
	assert!(right[0] >= 0x80 + 27 && right[0] < 0xd0, "{right:?}");
	assert!(right.windows(2).all(|w| w[0] <= w[1]) && right[9] == 0xff, "{right:?}");
	let back: Vec<u8> = (0..10).map(|_| run(&mut h, &[], &d).sticks[2]).collect();
	assert_eq!(back[9], 0x80);
	opts::load(Some("steerramp:0"));
	let mut h = Hand::new();
	assert_eq!(run(&mut h, &[key(K::KeyD)], &d).sticks[2], 0xff, "Instant");
	opts::load(None);
}

#[test]
fn a_key_held_across_a_change_waits_and_a_move_key_goes_on() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	opts::load(None);
	let mut h = Hand::new();
	let (foot, car) = (play_in(Sit::Foot, Offer::Button(0x10)), play_in(Sit::Drive, Offer::Nothing));
	let held = [key(K::KeyW), key(K::KeyE), key(K::KeyF)];
	assert_eq!(run(&mut h, &held, &foot).buttons, 0x80 | 0x10);
	assert_eq!(run(&mut h, &held, &car).buttons, 0x40, "W accelerates at once, E and F wait");
	assert_eq!(run(&mut h, &held, &foot).sticks[3], 0x01, "and runs again");
	assert_eq!(run(&mut h, &held, &foot).buttons, 0, "the wrench key held since then waits");
	run(&mut h, &[], &foot);
	assert_eq!(run(&mut h, &[key(K::KeyE)], &foot).buttons, 0x80);
}

#[test]
fn a_menu_takes_f_as_confirm_only_after_a_new_press() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	opts::load(None);
	let foot = play_in(Sit::Foot, Offer::Button(0x10));
	let mut menu = foot;
	menu.menu = Some(MenuCtx { confirm: 0x40, back: 0x10, alt: 0, sticks: false });
	let f = [key(K::KeyF)];
	let mut h = Hand::new();
	assert_eq!(run(&mut h, &f, &foot).buttons, 0x10, "opens the vendor");
	assert_eq!(run(&mut h, &f, &menu).buttons, 0, "and does not buy in it");
	run(&mut h, &[], &menu);
	assert_eq!(run(&mut h, &f, &menu).buttons, 0x40);
	menu.layout = Layout::Classic;
	assert_eq!(eval(&T, &Binds::of(&T, Layout::Classic), &|i| i == f[0], &menu).buttons, 0x80, "Classic: F is the wrench button there too");
}

#[test]
fn old_keys_go_once_and_later_changes_stay() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	ensure_table(&T);
	let read = |f: &[(&str, &str)]| {
		let f: Vec<(String, String)> = f.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
		init_lines(&move |k| f.iter().find(|e| e.0 == k).map(|e| e.1.clone()));
	};
	let jump = T.index("jump").unwrap();
	let qs = T.index("quick_select").unwrap();
	read(&[]);
	assert_eq!((layout(), binds().0[qs][0], custom()), (Layout::Modern, Some(key(K::Tab)), false));
	assert_eq!(take_lines(), None, "a new player: nothing to write");
	// [b161 KEYS-ONCE] A file of an older version: Modern, the old keys go and the mark is written; the controller stays.
	for old in [("kbm", "jump:KeyN|-"), ("keys", "cross:KeyN")] {
		read(&[old]);
		assert_eq!((layout(), custom(), binds().0[qs][0]), (Layout::Modern, false, Some(key(K::Tab))));
		let l = take_lines().expect("written once");
		let get = |k: &str| l.iter().find(|e| e.0 == k).unwrap().1.clone();
		assert_eq!((get("kbmlayout").as_deref(), get("kbm"), get("keys")), (Some("modern"), None, None));
	}
	// With the mark: a key changed afterwards stays, also on Classic PC.
	read(&[("kbm", "jump:KeyN|-"), ("kbmlayout", "modern")]);
	assert_eq!((layout(), binds().0[jump][0], take_lines()), (Layout::Modern, Some(key(K::KeyN)), None));
	read(&[("kbm", "jump:KeyN|-"), ("kbmlayout", "classic")]);
	assert_eq!((layout(), binds().0[jump][0], binds().0[qs][0]), (Layout::Classic, Some(key(K::KeyN)), Some(key(K::KeyT))));
	// A choice is written and read back; the old lines go.
	set_layout(Layout::Left);
	assign(jump, 1, key(K::KeyN));
	opts::set(Opt::SteerRamp, 2);
	let l = take_lines().unwrap();
	let get = |k: &str| l.iter().find(|e| e.0 == k).unwrap().1.clone();
	assert_eq!((get("kbmlayout").as_deref(), get("keys"), get("kbmopts").as_deref()), (Some("left"), None, Some("steerramp:2")));
	let kbm = get("kbm").unwrap();
	assert_eq!(kbm, "jump:Numpad0|KeyN");
	assert_eq!(take_lines(), None);
	read(&[("kbm", &kbm), ("kbmlayout", "left"), ("kbmopts", "steerramp:2")]);
	assert_eq!((layout(), binds().0[jump][1], opts::get(Opt::SteerRamp)), (Layout::Left, Some(key(K::KeyN)), 2));
	read(&[]);
}

#[test]
fn the_wheel_option_moves_the_wheel() {
	let _g = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
	ensure_table(&T);
	init(None, None, None, None);
	assert_eq!((opts::get(Opt::WheelUse), opts::get(Opt::WheelDir), opts::get(Opt::Layout)), (0, 0, 0));
	opts::set(Opt::WheelUse, 1);
	let z = T.index("zoom_in").unwrap();
	assert_eq!(binds().0[z], [Some(key(K::PageUp)), Some(Input::Wheel(Wheel::Up))]);
	assert_eq!((opts::get(Opt::WheelUse), opts::get(Opt::Layout)), (1, opts::LAYOUT_CUSTOM));
	opts::set(Opt::WheelDir, 1);
	assert_eq!(binds().0[z][1], Some(Input::Wheel(Wheel::Down)));
	opts::set(Opt::WheelUse, 0);
	assert_eq!(binds().0[T.index("next_weapon").unwrap()][0], Some(Input::Wheel(Wheel::Up)));
	opts::set(Opt::Layout, 0);
	assert_eq!(binds(), Binds::defaults(&T));
	init(None, None, None, None);
}

#[test]
fn a_prompt_names_the_key_that_does_it_here() {
	let b = Binds::defaults(&T);
	let n = |bit, s, i| prompt::key_of(&T, &b, Layout::Modern, bit, s, i);
	assert_eq!(n(0x10, Sit::Foot, true), Some(key(K::KeyF)), "the offer");
	assert_eq!(n(0x10, Sit::Foot, false), Some(key(K::Tab)), "the wheel");
	assert_eq!(n(0x40, Sit::Foot, false), Some(key(K::Space)));
	assert_eq!(n(0x40, Sit::Drive, false), Some(key(K::KeyW)), "accelerate");
	assert_eq!(n(0x1000, Sit::Foot, false), None);
	let c = Binds::of(&T, Layout::Classic);
	assert_eq!(prompt::key_of(&T, &c, Layout::Classic, 0x10, Sit::Foot, true), Some(key(K::KeyT)), "Classic has no interaction key");
	assert_eq!(prompt::stick_of(&T, &b, Layout::Modern, true, Sit::Foot), "WASD");
	assert_eq!(prompt::stick_of(&T, &b, Layout::Modern, true, Sit::Drive), "A/D");
	assert_eq!(prompt::stick_of(&T, &b, Layout::Left, true, Sit::Foot), "W/A/S/D", "keys that are not the layout's");
	assert_eq!(prompt::stick_of(&T, &Binds::of(&T, Layout::Left), Layout::Left, true, Sit::Foot), "Arrows");
}

/// No layout has one key on two actions of one situation.
pub fn no_double_keys(t: &Table) {
	for l in [Layout::Modern, Layout::Left] {
		let b = Binds::of(t, l);
		for a in 0..t.actions.len() {
			let s = b.shared(t, a);
			assert!(s.is_empty(), "{l:?}: {} shares a key with {:?}", t.actions[a].id, s.iter().map(|&g| t.actions[g].id).collect::<Vec<_>>());
		}
	}
}

#[test]
fn the_page_has_a_tab_per_situation_and_marks_double_keys() {
	no_double_keys(&T);
	assert_eq!(page::tabs(&T), [page::Tab::Options, page::Tab::Sit(Sit::Foot), page::Tab::Sit(Sit::Drive), page::Tab::Sit(Sit::Fly), page::Tab::Sit(Sit::Turret), page::Tab::Sit(Sit::Clank), page::Tab::Sit(Sit::Giant)]);
	let mut b = Binds::defaults(&T);
	let (jump, w) = (T.index("jump").unwrap(), T.index("wrench").unwrap());
	b.assign(jump, 1, key(K::KeyE));
	assert_eq!(page::conflicts(&T, &b, jump, 1), vec![w]);
	assert_eq!(page::conflicts(&T, &b, jump, 0), Vec::<usize>::new());
	assert_eq!(page::conflict_text(&T, &b, jump, 0).as_deref(), Some("Also used by: Wrench"));
	assert_eq!(FOOT & DRIVE, 0);
	assert!(opts::available(&T, Opt::HoldAccel) && !opts::available(&T, Opt::SwapStrafe) && opts::available(&T, Opt::WheelUse));
	assert!(opts::OPTS.iter().enumerate().all(|(i, d)| d.opt as usize == i));
}
