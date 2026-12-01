//! Work that may never end, given a limited time (ADR 0046): asking the
//! file system about a drive that does not answer blocks for minutes, and
//! nothing can stop it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Most threads that may be stuck at once. With this many nothing more is
/// asked, so that a dead drive cannot collect threads without end.
const MAX_THREADS: usize = 16;

/// Directories and programs are counted apart, so that a drive that does
/// not answer for one does not keep the others from being asked about.
pub static DIRECTORIES: AtomicUsize = AtomicUsize::new(0);
/// See [`DIRECTORIES`].
pub static PROGRAMS: AtomicUsize = AtomicUsize::new(0);
/// See [`DIRECTORIES`]: those of the sessions that are opened again.
pub static REMEMBERED: AtomicUsize = AtomicUsize::new(0);
/// See [`DIRECTORIES`]: the searches for agents.
pub static AGENTS: AtomicUsize = AtomicUsize::new(0);

/// Counts a thread for as long as it runs, however it ends.
struct Running(&'static AtomicUsize);

impl Running {
    fn start(count: &'static AtomicUsize, most: usize) -> Option<Self> {
        // Counted from here on, so that giving up takes it back.
        let before = count.fetch_add(1, Ordering::AcqRel);
        let running = Self(count);
        (before < most).then_some(running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Starts `work` on a thread of its own, unless `most` of `count` run
/// already. Returns whether it started.
pub fn start(
    count: &'static AtomicUsize,
    most: usize,
    work: impl FnOnce() + Send + 'static,
) -> bool {
    let Some(running) = Running::start(count, most) else {
        return false;
    };
    std::thread::Builder::new()
        .name("woop-bounded".to_owned())
        .spawn(move || {
            let _running = running;
            work();
        })
        .is_ok()
}

/// What `work` gives, unless it takes longer than `limit`: then it goes on
/// alone, and what it gives is lost.
pub fn within<T: Send + 'static>(
    count: &'static AtomicUsize,
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let running = Running::start(count, MAX_THREADS)?;
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("woop-bounded".to_owned())
        .spawn(move || {
            let _running = running;
            let _ = sender.send(work());
        })
        .ok()?;
    receiver.recv_timeout(limit).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn no_more_than_so_many_run_at_once() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let (release, wait) = mpsc::channel::<()>();
        let (ended, end) = mpsc::channel();
        assert!(start(&COUNT, 1, move || {
            let _ = wait.recv();
            let _ = ended.send(());
        }));
        assert!(!start(&COUNT, 1, || {}));
        drop(release);
        end.recv_timeout(Duration::from_secs(10)).expect("ended");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !start(&COUNT, 1, || {}) {
            assert!(Instant::now() < deadline, "it ended, so another may start");
            std::thread::yield_now();
        }
    }

    #[test]
    fn work_that_never_ends_is_left_behind_and_its_threads_are_bounded() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let soon = Duration::from_millis(5);
        let start = Instant::now();
        let mut stuck = Vec::new();
        for _ in 0..MAX_THREADS * 3 {
            let (release, wait) = mpsc::channel::<()>();
            stuck.push(release);
            assert_eq!(within(&COUNT, soon, move || wait.recv().is_ok()), None);
            assert!(COUNT.load(Ordering::Acquire) <= MAX_THREADS);
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(COUNT.load(Ordering::Acquire), MAX_THREADS);
        assert_eq!(within(&COUNT, soon, || 1), None, "all of them are stuck");
        // They are counted until they end.
        drop(stuck);
        let deadline = Instant::now() + Duration::from_secs(5);
        while COUNT.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
            std::thread::sleep(soon);
        }
        assert_eq!(within(&COUNT, Duration::from_secs(5), || 1), Some(1));
    }

    #[test]
    fn work_that_panics_gives_nothing_and_is_not_counted() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let gave: Option<()> = within(&COUNT, Duration::from_secs(5), || panic!("on purpose"));
        assert_eq!(gave, None);
        let deadline = Instant::now() + Duration::from_secs(5);
        while COUNT.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(COUNT.load(Ordering::Acquire), 0);
    }
}
