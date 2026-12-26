//! [PC] A message with one or two buttons of our own words (no retail counterpart). Windows' plain message box, its buttons renamed while it opens: it
//! needs no graphics card and no window of ours. Blocks the calling thread.

/// `yes` / `no`: the words on the buttons; None = there is only the `no` button. True: `yes` was pressed (closing the box is `no`).
#[cfg(windows)]
pub fn ask(text: &str, caption: &str, yes: Option<&str>, no: &str) -> bool {
	use std::cell::RefCell;
	#[link(name = "user32")]
	unsafe extern "system" {
		fn SetWindowsHookExW(id: i32, f: unsafe extern "system" fn(i32, usize, isize) -> isize, module: isize, thread: u32) -> isize;
		fn UnhookWindowsHookEx(hook: isize) -> i32;
		fn CallNextHookEx(hook: isize, code: i32, w: usize, l: isize) -> isize;
		fn SetDlgItemTextW(dialog: isize, item: i32, text: *const u16) -> i32;
	}
	#[link(name = "kernel32")]
	unsafe extern "system" {
		fn GetCurrentThreadId() -> u32;
	}
	const WH_CBT: i32 = 5;
	const HCBT_ACTIVATE: i32 = 5;
	const IDOK: i32 = 1;
	const IDCANCEL: i32 = 2;
	thread_local! {
		static WORDS: RefCell<Vec<(i32, Vec<u16>)>> = const { RefCell::new(Vec::new()) };
	}
	unsafe extern "system" fn opened(code: i32, w: usize, l: isize) -> isize {
		if code == HCBT_ACTIVATE {
			WORDS.with(|s| {
				if let Ok(s) = s.try_borrow() {
					for (id, t) in s.iter() {
						// SAFETY: `w` is the window that becomes active on this thread; a window without that button ignores it.
						unsafe { SetDlgItemTextW(w as isize, *id, t.as_ptr()) };
					}
				}
			});
		}
		// SAFETY: passes the event on, as every hook has to.
		unsafe { CallNextHookEx(0, code, w, l) }
	}
	let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
	// A box with OK alone calls its button 2 in some versions of Windows and 1 in others: both get the word.
	let words = vec![(IDOK, wide(yes.unwrap_or(no))), (IDCANCEL, wide(no))];
	WORDS.with(|s| *s.borrow_mut() = words);
	// MB_OK or MB_OKCANCEL | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST.
	let kind = u32::from(yes.is_some()) | 0x30 | 0x1_0000 | 0x4_0000;
	// SAFETY: a hook of this thread only, taken off again below; `opened` lives as long as the program.
	let hook = unsafe { SetWindowsHookExW(WH_CBT, opened, 0, GetCurrentThreadId()) };
	let r = crate::gscap_guard::message_box(text, caption, kind);
	if hook != 0 {
		// SAFETY: the handle made above.
		unsafe { UnhookWindowsHookEx(hook) };
	}
	yes.is_some() && r == IDOK
}

/// Linux: the box has one button; closing it is `no`.
#[cfg(not(windows))]
pub fn ask(text: &str, caption: &str, _yes: Option<&str>, _no: &str) -> bool {
	crate::gscap_guard::message_box(text, caption, 0x30);
	false
}
