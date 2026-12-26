//! A window must outlive the renderer that owns the surface. Keep pumping
//! events while graphics resources are released. Wake the UI once, after
//! the owner has dropped, including during an unwinding exit.
use std::sync::{Arc,atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};

pub struct Exit {
    ready: Arc<AtomicBool>,
    proxy: EventLoopProxy<()>,
    deadline: Option<Instant>,
}
pub struct Notify(Arc<AtomicBool>,EventLoopProxy<()>);
impl Drop for Notify {
    fn drop(&mut self) {
        self.0.store(true,Ordering::Release);
        let _=self.1.send_event(());
    }
}
impl Exit {
    pub fn new(proxy: EventLoopProxy<()>) -> Self {
        Self {ready:Arc::default(),proxy,deadline:None}
    }
    pub fn notify(&self)->Notify {Notify(self.ready.clone(),self.proxy.clone())}
    pub fn ready(&self)->bool {self.ready.load(Ordering::Acquire)}
    pub fn pending(&self)->bool {self.deadline.is_some()}
    pub fn drain(&mut self,el:&ActiveEventLoop,limit:Duration)->bool {
        if self.ready(){return true;}
        let deadline=*self.deadline.get_or_insert_with(||Instant::now()+limit);
        if Instant::now()>=deadline {
            eprintln!("render worker cleanup exceeded deadline");
            return true;
        }
        // The wake of `Notify` can get lost while the window goes: the loop then slept until the deadline (8 s at every close).
        el.set_control_flow(ControlFlow::WaitUntil(deadline.min(Instant::now()+Duration::from_millis(30))));
        false
    }
}
