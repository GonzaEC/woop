//! Desktop notifications: an agent needs the user while the window is in
//! the background (ADR 0043). Off unless the user turns them on.
//!
//! Output decides when an agent seems to need the user, so it must not
//! decide what is shown, nor fill the desktop: the text is the agent's name
//! and where it was started, and there are few of them.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::completion;

/// Whether this platform has them.
pub const AVAILABLE: bool = cfg!(windows);

/// Least time between two notifications.
const ANY_INTERVAL: Duration = Duration::from_secs(5);

/// Least time between two notifications of the same session.
const SAME_INTERVAL: Duration = Duration::from_secs(60);

/// Most characters of each part of the text.
const MAX_CHARS: usize = 64;

/// Which sessions ask for the user, and when they were announced.
#[derive(Debug, Default)]
pub struct Announcer {
    asking: HashSet<u64>,
    /// Those that asked while the window was in the background and were
    /// not announced since.
    waiting: HashSet<u64>,
    /// When each session was announced, while that still counts.
    announced: HashMap<u64, Instant>,
    last: Option<Instant>,
}

impl Announcer {
    /// Notes the sessions that ask for the user now. Returns whether one
    /// more does, and the one to announce, if any may be.
    pub fn update(
        &mut self,
        asking: HashSet<u64>,
        background: bool,
        now: Instant,
    ) -> (bool, Option<u64>) {
        let new: Vec<u64> = asking.difference(&self.asking).copied().collect();
        let more = !new.is_empty();
        if background {
            self.waiting.extend(new);
        } else {
            self.waiting.clear();
        }
        self.waiting.retain(|id| asking.contains(id));
        self.asking = asking;
        let within = |since: Instant, span| now.saturating_duration_since(since) < span;
        self.announced
            .retain(|_, &mut at| within(at, SAME_INTERVAL));
        if self.last.is_some_and(|last| within(last, ANY_INTERVAL)) {
            return (more, None);
        }
        let chosen = self
            .waiting
            .iter()
            .copied()
            .filter(|id| !self.announced.contains_key(id))
            .min();
        (more, chosen)
    }

    /// Session `id` is announced at `now`.
    pub fn announce(&mut self, id: u64, now: Instant) {
        self.waiting.remove(&id);
        self.announced.insert(id, now);
        self.last = Some(now);
    }
}

/// What a notification says: a title and a line.
pub fn text(agent: &str, place: Option<&str>) -> (String, String) {
    let part = |value: &str| -> String {
        let hidden = |ch: char| ch.is_control() || completion::is_deceptive(ch);
        value
            .chars()
            .filter(|&ch| !hidden(ch))
            .take(MAX_CHARS)
            .collect()
    };
    (
        format!("{} needs you", part(agent)),
        place.map(part).unwrap_or_default(),
    )
}

/// Shows a notification, and calls `clicked` if the user clicks it. Returns
/// at once. At most one waits for the system at a time; others are dropped.
#[cfg(windows)]
pub fn show(title: String, line: String, clicked: impl Fn() + Send + 'static) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri_winrt_notification::Toast;

    /// The identity the installer registers, under which the system shows
    /// them. Without it, nothing is shown.
    const APP_ID: &str = "Woop.Terminal";
    static BUSY: AtomicBool = AtomicBool::new(false);

    /// Ends the wait however the thread ends.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }

    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    // The system's service may take its time.
    let started = std::thread::Builder::new()
        .name("woop-notify".to_owned())
        .spawn(move || {
            let _done = Done;
            let result = Toast::new(APP_ID)
                .title(&title)
                .text1(&line)
                .on_activated(move |_| {
                    clicked();
                    Ok(())
                })
                .show();
            if let Err(error) = result {
                eprintln!("woop: failed to show a notification: {error}");
            }
        });
    if started.is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

/// Not on this platform.
#[cfg(not(windows))]
pub fn show(_title: String, _line: String, _clicked: impl Fn() + Send + 'static) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids<const N: usize>(ids: [u64; N]) -> HashSet<u64> {
        ids.into()
    }

    #[test]
    fn only_a_session_that_just_asked_is_announced() {
        let start = Instant::now();
        let mut announcer = Announcer::default();
        assert_eq!(announcer.update(ids([]), true, start), (false, None));
        assert_eq!(announcer.update(ids([1]), true, start), (true, Some(1)));
        announcer.announce(1, start);
        let later = start + SAME_INTERVAL * 2;
        assert_eq!(announcer.update(ids([1]), true, later), (false, None));
        assert_eq!(announcer.update(ids([1, 2]), true, later), (true, Some(2)));
    }

    #[test]
    fn nothing_is_announced_while_the_window_is_in_use() {
        let start = Instant::now();
        let mut announcer = Announcer::default();
        assert_eq!(announcer.update(ids([1]), false, start), (true, None));
        // Nor later, for what was already asked.
        assert_eq!(announcer.update(ids([1]), true, start), (false, None));
    }

    #[test]
    fn a_program_that_asks_over_and_over_is_announced_once_in_a_while() {
        let start = Instant::now();
        let mut announcer = Announcer::default();
        let mut shown = 0;
        // Ten minutes, ten times per second.
        for step in 0..6_000u32 {
            let now = start + Duration::from_millis(100) * step;
            announcer.update(ids([]), true, now);
            if let (_, Some(id)) = announcer.update(ids([1]), true, now) {
                announcer.announce(id, now);
                shown += 1;
            }
        }
        assert_eq!(shown, 10);
    }

    #[test]
    fn many_programs_do_not_fill_the_desktop() {
        let start = Instant::now();
        let mut announcer = Announcer::default();
        let mut shown = 0;
        for step in 0..600u32 {
            let now = start + Duration::from_millis(100) * step;
            announcer.update(ids([]), true, now);
            let all = (0..100).collect();
            if let (_, Some(id)) = announcer.update(all, true, now) {
                announcer.announce(id, now);
                shown += 1;
            }
            assert!(announcer.announced.len() <= 13);
        }
        assert_eq!(shown, 12, "one minute, one every five seconds");
    }

    #[test]
    fn a_session_that_waits_its_turn_is_announced_later() {
        let start = Instant::now();
        let mut announcer = Announcer::default();
        // One that rings over and over hides no other.
        announcer.update(ids([1]), true, start);
        announcer.announce(1, start);
        let second = Duration::from_secs(1);
        assert_eq!(announcer.update(ids([1, 2]), true, start + second).1, None);
        let later = start + ANY_INTERVAL;
        announcer.update(ids([2]), true, later);
        assert_eq!(announcer.update(ids([1, 2]), true, later).1, Some(2));
        announcer.announce(2, later);
        assert_eq!(
            announcer.update(ids([1, 2]), true, later + ANY_INTERVAL).1,
            None
        );

        // Unless the user came back, or it no longer asks.
        for (asks, background) in [(ids([2]), false), (ids([]), true)] {
            let mut announcer = Announcer::default();
            announcer.announce(9, start);
            announcer.update(ids([2]), true, start);
            announcer.update(asks, background, start);
            let asks = announcer.asking.clone();
            assert_eq!(announcer.update(asks, true, later).1, None);
        }
    }

    #[test]
    fn the_text_is_bounded_and_clean() {
        let (title, line) = text("Agent\u{202e}\n", Some("my\u{7} project"));
        assert_eq!((&*title, &*line), ("Agent needs you", "my project"));
        let (title, line) = text(&"a".repeat(500), Some(&"b".repeat(500)));
        assert!(title.chars().count() < 80);
        assert_eq!(line.chars().count(), MAX_CHARS);
        assert_eq!(text("Agent", None).1, "");
    }
}
