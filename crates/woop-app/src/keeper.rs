//! Writes what is remembered between runs on a thread of its own, so that a
//! slow disk does not stop the window (ADR 0054).

use std::path::PathBuf;
use std::sync::mpsc;

use woop_config::state::State;

/// Keeps the last state given to it.
#[derive(Debug, Default)]
pub struct Keeper {
    /// Where it is given, and what ends with the thread.
    running: Option<(mpsc::Sender<State>, mpsc::Receiver<()>)>,
}

impl Keeper {
    /// Has `state` written to `path`. Those that wait are dropped for it.
    pub fn keep(&mut self, path: PathBuf, state: State) {
        self.keep_with(state, move |state| {
            if let Err(error) = woop_config::state::save(&path, state) {
                eprintln!("woop: {error}");
            }
        });
    }

    fn keep_with(&mut self, state: State, write: impl Fn(&State) + Send + 'static) {
        let write = std::sync::Arc::new(std::sync::Mutex::new(write));
        if self.running.is_none() {
            let (sender, receiver) = mpsc::channel::<State>();
            let (ended, end) = mpsc::channel::<()>();
            let writes = std::sync::Arc::clone(&write);
            let started = std::thread::Builder::new()
                .name("woop-keeper".to_owned())
                .spawn(move || {
                    let _ended = ended;
                    while let Ok(mut state) = receiver.recv() {
                        // Only the last one matters.
                        while let Ok(newer) = receiver.try_recv() {
                            state = newer;
                        }
                        if let Ok(write) = writes.lock() {
                            write(&state);
                        }
                    }
                });
            if started.is_err() {
                if let Ok(write) = write.lock() {
                    write(&state);
                }
                return;
            };
            self.running = Some((sender, end));
        }
        if let Some((sender, _)) = &self.running {
            let _ = sender.send(state);
        }
    }

    /// Waits until the last state was written, though not for long: the
    /// program is about to end.
    pub fn finish(&mut self) {
        if let Some((sender, end)) = self.running.take() {
            drop(sender);
            let _ = end.recv_timeout(std::time::Duration::from_secs(1));
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn wide(width: f32) -> State {
        State {
            window: Some((width, 1.0)),
            ..State::default()
        }
    }

    #[test]
    fn the_last_state_is_written_and_those_that_wait_are_dropped() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let (release, wait) = mpsc::channel::<()>();
        let (started, start) = mpsc::channel();
        let mut keeper = Keeper::default();
        let into = Arc::clone(&written);
        let write = move |state: &State| {
            let _ = started.send(());
            let _ = wait.recv();
            into.lock().expect("lock").push(state.window);
        };
        // The disk is slow: the first is being written while others come.
        keeper.keep_with(wide(1.0), write);
        start.recv().expect("started");
        for width in [2.0, 3.0, 4.0] {
            keeper.keep_with(wide(width), |_| {});
        }
        drop(release);
        keeper.finish();
        let written = written.lock().expect("lock").clone();
        assert_eq!(written, [Some((1.0, 1.0)), Some((4.0, 1.0))]);
        // Once it ended it can start again, and ending it twice does nothing.
        keeper.finish();
        keeper.keep_with(wide(5.0), |_| {});
        keeper.finish();
    }
}
