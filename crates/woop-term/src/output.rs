//! The output waiting between the thread that reads it and the owner of the
//! session (ADR 0041).

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Memory kept by a queue that was emptied. A flood must not leave every
/// session holding the most it ever used.
const IDLE_CAPACITY: usize = 64 * 1024;

struct State {
    bytes: VecDeque<u8>,
    /// No more output will come.
    closed: bool,
    /// Nobody will take it.
    abandoned: bool,
}

struct Shared {
    state: Mutex<State>,
    /// Signalled when there is room, or nobody to take the output.
    room: Condvar,
    /// Signalled when there is output, or no more will come.
    output: Condvar,
    limit: usize,
}

impl Shared {
    /// No code that can panic runs while the lock is held, so a poisoned
    /// state is still whole.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A queue of at most `limit` bytes, however many writes bring them.
pub(crate) fn queue(limit: usize) -> (Sender, Receiver) {
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            bytes: VecDeque::new(),
            closed: false,
            abandoned: false,
        }),
        room: Condvar::new(),
        output: Condvar::new(),
        limit,
    });
    (Sender(Arc::clone(&shared)), Receiver(shared))
}

/// The end that adds output. Dropping it closes the queue.
pub(crate) struct Sender(Arc<Shared>);

impl Sender {
    /// Adds `bytes`, waiting while the queue is full. Returns whether there
    /// is still somebody to take them.
    pub(crate) fn send(&self, mut bytes: &[u8]) -> bool {
        let mut state = self.0.lock();
        loop {
            if state.abandoned {
                return false;
            }
            let fits = bytes.len().min(self.0.limit - state.bytes.len());
            let needed = state.bytes.len() + fits;
            if needed > state.bytes.capacity() {
                // Doubled by hand: the deque would pass the limit.
                let wanted = (state.bytes.capacity() * 2).clamp(needed, self.0.limit);
                let more = wanted - state.bytes.len();
                state.bytes.reserve_exact(more);
            }
            state.bytes.extend(&bytes[..fits]);
            bytes = &bytes[fits..];
            if fits > 0 {
                self.0.output.notify_one();
            }
            if bytes.is_empty() {
                return true;
            }
            state = self
                .0
                .room
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.output.notify_one();
    }
}

/// What is left in the queue after taking from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Left {
    /// No output is waiting.
    Nothing,
    /// More output is waiting.
    More,
    /// The output is closed and fully taken.
    Closed,
}

/// The end that takes output. Dropping it makes the other end stop.
pub(crate) struct Receiver(Arc<Shared>);

impl Receiver {
    /// Moves at most `most` bytes to `taken`, replacing what it held,
    /// without waiting.
    pub(crate) fn take(&self, most: usize, taken: &mut Vec<u8>) -> Left {
        taken.clear();
        let mut state = self.0.lock();
        let count = most.min(state.bytes.len());
        let (first, second) = state.bytes.as_slices();
        let of_first = count.min(first.len());
        taken.extend_from_slice(&first[..of_first]);
        taken.extend_from_slice(&second[..count - of_first]);
        state.bytes.drain(..count);
        let left = match (state.bytes.is_empty(), state.closed) {
            (false, _) => Left::More,
            (true, true) => Left::Closed,
            (true, false) => Left::Nothing,
        };
        // Freed once unlocked.
        let spare = (state.bytes.is_empty() && state.bytes.capacity() > IDLE_CAPACITY)
            .then(|| std::mem::take(&mut state.bytes));
        drop(state);
        drop(spare);
        if count > 0 {
            self.0.room.notify_one();
        }
        left
    }

    /// Waits until there is output or it closes, or `timeout` elapses.
    pub(crate) fn wait(&self, timeout: Duration) {
        let state = self.0.lock();
        let _ = self
            .0
            .output
            .wait_timeout_while(state, timeout, |state| {
                state.bytes.is_empty() && !state.closed
            })
            .unwrap_or_else(PoisonError::into_inner);
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.abandoned = true;
        // The reader may stay blocked while another process holds the other
        // end. Freed once unlocked.
        let unread = std::mem::take(&mut state.bytes);
        drop(state);
        drop(unread);
        self.0.room.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn bytes_come_out_in_order_and_whole() {
        // Writes larger than the queue, and of every size around it.
        let (sender, receiver) = queue(64);
        let expected: Vec<u8> = (0..200usize)
            .flat_map(|size| (0..size).map(move |i| (size * 31 + i) as u8))
            .collect();
        let sending = thread::spawn(move || {
            for size in 0..200usize {
                let bytes: Vec<u8> = (0..size).map(|i| (size * 31 + i) as u8).collect();
                assert!(sender.send(&bytes));
            }
        });
        let (mut all, mut taken) = (Vec::new(), Vec::new());
        loop {
            receiver.wait(Duration::from_secs(5));
            let left = receiver.take(7 + all.len() % 50, &mut taken);
            all.extend_from_slice(&taken);
            if left == Left::Closed {
                break;
            }
        }
        sending.join().expect("sender");
        assert_eq!(all, expected);
    }

    #[test]
    fn what_is_left_is_told() {
        let (sender, receiver) = queue(100);
        let mut taken = Vec::new();
        assert_eq!(receiver.take(10, &mut taken), Left::Nothing);
        assert!(sender.send(&[b'x'; 25]));
        assert_eq!(receiver.take(10, &mut taken), Left::More);
        assert_eq!(receiver.take(15, &mut taken), Left::Nothing);
        assert!(sender.send(b"last"));
        drop(sender);
        assert_eq!(receiver.take(2, &mut taken), Left::More);
        assert_eq!(receiver.take(2, &mut taken), Left::Closed);
        assert_eq!(taken, b"st");
        assert_eq!(receiver.take(2, &mut taken), Left::Closed);
        assert!(taken.is_empty());
    }

    #[test]
    fn memory_never_passes_the_limit_and_is_returned() {
        let limit = 256 * 1024;
        let (sender, receiver) = queue(limit);
        let sending = thread::spawn(move || while sender.send(&[b'x'; 101]) {});
        let mut taken = Vec::new();
        for _ in 0..50 {
            while receiver.0.lock().bytes.len() < limit {
                thread::yield_now();
            }
            let held = {
                let state = receiver.0.lock();
                assert!(state.bytes.len() <= limit);
                state.bytes.capacity()
            };
            assert!(held <= limit, "{held} bytes are held");
            receiver.take(40_000, &mut taken);
        }
        // Emptied while the sender is stopped: nothing large is kept.
        let shared = Arc::clone(&receiver.0);
        shared.lock().abandoned = true;
        shared.room.notify_one();
        sending.join().expect("the sender stops");
        receiver.take(usize::MAX, &mut taken);
        assert!(shared.lock().bytes.capacity() <= IDLE_CAPACITY);
    }

    #[test]
    fn output_nobody_will_take_is_not_kept() {
        let (sender, receiver) = queue(256 * 1024);
        assert!(sender.send(&[b'x'; 256 * 1024]));
        drop(receiver);
        assert_eq!(sender.0.lock().bytes.capacity(), 0);
        assert!(!sender.send(b"more"));
        assert_eq!(sender.0.lock().bytes.capacity(), 0);
    }

    #[test]
    fn a_sender_waiting_for_room_ends_with_the_receiver() {
        let (sender, receiver) = queue(10);
        let sending = thread::spawn(move || sender.send(&[b'x'; 1_000]));
        thread::sleep(Duration::from_millis(50));
        drop(receiver);
        assert!(!sending.join().expect("sender"));
    }

    #[test]
    fn a_panic_of_the_sender_closes_the_queue() {
        let (sender, receiver) = queue(10);
        let sending = thread::spawn(move || {
            assert!(sender.send(b"ok"));
            panic!("on purpose");
        });
        assert!(sending.join().is_err());
        let mut taken = Vec::new();
        assert_eq!(receiver.take(10, &mut taken), Left::Closed);
        assert_eq!(taken, b"ok");
    }
}
