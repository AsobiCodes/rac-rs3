//! State shared by the window thread and the game thread.

use std::sync::atomic::{AtomicBool, AtomicU64};

pub(crate) fn review_waits() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC_R8_WAITS").is_ok_and(|v| v == "1"))
}

#[derive(Default)]
pub struct Shared {
	/// The pad of the window (input::pack).
	pub pad: AtomicU64,
	/// The window is closing: the game thread ends.
	pub quit: AtomicBool,
	/// The game thread ended (a stop, the field count, a failed boot): the window ends.
	pub over: AtomicBool,
	/// The number of fields the game ran (for the window's title and the log).
	pub field: AtomicU64,
	pub aim: crate::aim_hud::Live,
	/// The native picture's views and newly loaded level (native.rs; empty with RAC3_PICTURE=gs).
	pub native: std::sync::Mutex<crate::native::NativeState>,
	/// Signal the initial window context to an early quicksave loader.
	pub scene_ready: std::sync::Condvar,
	/// F1 in the native picture: the window shows the whole emulated PS2 picture until F1 again (host.rs sets it, game.rs reads it).
	pub emu: AtomicBool,
	/// The window can draw the native world now (a level world in the renderer and a camera): host.rs sets it every redraw,
	/// game.rs sends world-less GS pictures only while it is set.
	pub native_live: AtomicBool,
    pub first_world: FirstWorld,
	/// The game is waiting for the first native scene upload. The host can
	/// keep showing the travel picture while polling input and the worker.
	pub arriving: AtomicBool,
	/// [R3Q] F5: a quick save of the current field's end (host.rs sets it, game.rs takes it; states.rs).
	pub save_req: AtomicBool,
	/// [RV13 m5] The newest picture is a frozen screen (the pause menu, a vendor): host.rs sets it, the mouse camera (game.rs)
	/// does not turn the world camera meanwhile.
	pub frozen: AtomicBool,
	/// [b16 Q2] A quit was asked (window close, Quit to Desktop): the game thread ends after its card save (quit.rs).
	pub quit_req: AtomicBool,
	/// The graphics card is gone (host/gone.rs): the game thread waits for no picture and no level in the renderer any more.
	pub no_picture: AtomicBool,
}

// One direct restore per game thread. Arm before publishing the field so a
// fast redraw cannot get in front of its ticket. No lock spans a GS send,
// render, present, or wait. Cancellation follows the upload path.
#[derive(Default)]
pub struct FirstWorld {
    pub minimized: AtomicBool,
    target: AtomicU64,
    ticket: std::sync::Mutex<Option<rac_engine::viewer::gpu::arrival::Upload>>,
    shown: AtomicBool,
    /// While the gate waits: the window's last picture, and how long it has gone on drawing pictures of OTHER fields.
    past: std::sync::Mutex<(Option<std::time::Instant>, std::time::Duration)>,
}
/// The window draws, but not the field the gate waits for: that field will not come any more (a held or dropped picture).
const LOST_FIELD: std::time::Duration = std::time::Duration::from_secs(4);
impl FirstWorld {
    pub fn send(&self, sh: &Shared, field: u64, send: impl FnOnce() -> bool) -> bool {
        use std::{sync::atomic::Ordering::*, time::{Instant,Duration}};
        if self.shown.load(Acquire) {return send();}
        let start=Instant::now();
        let mut sent=false;
        let visible_since=std::cell::Cell::new(start);
        let expired=std::cell::Cell::new(false);
        *self.past.lock().unwrap()=Default::default();
        let done=rac_engine::viewer::gpu::arrival::wait(Duration::MAX, |ticket| {
            *self.ticket.lock().unwrap()=Some(ticket);
            self.target.store(field,Release);
            sent=send();
            if !sent {self.skip(field);}
        }, |_| {
            if sh.quit.load(Relaxed) || sh.quit_req.load(Relaxed) || sh.emu.load(Relaxed) || sh.no_picture.load(Relaxed) {return true;}
            if self.minimized.load(Relaxed) {
                if start.elapsed()>=Duration::from_secs(120) {
                    static WARN:std::sync::Once=std::sync::Once::new();
                    WARN.call_once(||eprintln!("rac3: first picture paused while minimized"));
                }
                visible_since.set(Instant::now());
                return false;
            }
            expired.set(visible_since.get().elapsed()>=Duration::from_secs(120) || self.past.lock().unwrap().1>=LOST_FIELD);
            expired.get()
        });
        self.target.store(0,Release);
        self.ticket.lock().unwrap().take();
        if done || expired.get() {
            eprintln!("rac3: first world field={field} presented={done} wait_ms={}",start.elapsed().as_millis());
        }
        // The gate always opens: a picture that does not come must never end the game. A standalone GS
        // frame releases only this field and leaves the next world armed.
        if expired.get() {self.seen();}
        sent
    }
    /// F1 was on when the first picture came: the player has seen the console's own one. The first field after F1 goes off keeps that
    /// picture (`ps2_view::hold`), so a wait for its world would never end.
    pub fn seen(&self) {self.shown.store(true,std::sync::atomic::Ordering::Release);}
    /// Window, after each picture: it showed `field`. A long pause between two pictures (a level going up, shaders) counts as one short step.
    pub fn drew(&self, field:u64) {
        let target=self.target.load(std::sync::atomic::Ordering::Acquire);
        if target==0 || field==target {return;}
        let mut past=self.past.lock().unwrap();
        let now=std::time::Instant::now();
        if let Some(last)=past.0.replace(now) {past.1+=(now-last).min(std::time::Duration::from_millis(100));}
    }
    pub fn waiting(&self, field:u64) -> bool {
        field!=0 && self.target.load(std::sync::atomic::Ordering::Acquire)==field
    }
    pub fn candidate(&self, field:u64, camera:bool, overlay:bool) -> bool {
        if !camera { self.skip(field); }
        camera && overlay && self.waiting(field)
    }
    pub fn skip(&self, field:u64) {
        if self.waiting(field) {
            let mut slot = self.ticket.lock().unwrap();
            if self.waiting(field) { slot.take(); }
        }
    }
    pub fn presented(&self, field:u64) {
        if !self.waiting(field) { return; }
        let mut slot = self.ticket.lock().unwrap();
        if self.waiting(field) && let Some(ticket) = slot.take() {
            self.shown.store(true,std::sync::atomic::Ordering::Release);
            ticket.ready();
        }
    }
}
