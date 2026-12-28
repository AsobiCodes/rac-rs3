//! A room can be published by its single owner before the OS finishes
//! tearing down the loader thread. A detached job that outlives its level
//! can only send into that level's private channel, never into its successor.
use super::{Cut, Room};
use std::sync::{Mutex, mpsc};
use std::thread::{Builder, JoinHandle};

type Output = Option<(Cut, Option<Room>)>;
pub(super) enum Job {
    Original(JoinHandle<Output>),
    Posted(Mutex<mpsc::Receiver<Output>>),
}

impl Job {
    pub(super) fn spawn(work: impl FnOnce() -> Output + Send + 'static) -> std::io::Result<Self> {
        let builder = Builder::new().name("room-moved".into());
        if crate::devtune::f32("room_post", 0.) <= 0.5 {
            return builder.spawn(work).map(Self::Original);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let handle = builder.spawn(move || {
            let result = work();
            let _ = tx.send(result);
        })?;
        drop(handle);
        Ok(Self::Posted(Mutex::new(rx)))
    }

    pub(super) fn take(slot: &mut Option<(Vec<usize>, Self)>) -> Option<(Vec<usize>, Output)> {
        let _poll = crate::viewer::profile::span("room_take");
        let done = match &mut slot.as_mut()?.1 {
            Self::Original(job) if !job.is_finished() => return None,
            Self::Original(_) => None,
            Self::Posted(rx) => match rx.get_mut().unwrap_or_else(|e| e.into_inner()).try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(None),
                Err(mpsc::TryRecvError::Empty) => return None,
            },
        };
        let (key, job) = slot.take()?;
        let output = match job {
            Self::Original(handle) => handle.join().ok().flatten(),
            Self::Posted(_) => done.flatten(),
        };
        Some((key, output))
    }
}
