//! What an agent session is doing, worked out from when it prints, rings
//! the bell or sends a notice, and when the user types (ADR 0033).
//!
//! Agents are not asked anything and their screen is not read: a program
//! can print whatever it likes, so the state is a hint for the user and
//! nothing is ever done because of it. Times are given by the caller, so
//! every rule can be tested without waiting.

use std::time::{Duration, Instant};

/// An agent that printed nothing for this long is waiting. While agents
/// work they redraw a spinner or a timer, at least once per second.
const QUIET: Duration = Duration::from_millis(2_000);

/// Output this soon after the user typed, or the session changed size, is
/// the echo or the redraw it caused, not work.
const ECHO: Duration = Duration::from_millis(400);

/// After asking for attention, an agent redraws its screen once more; output
/// this soon after does not count as working again.
const SETTLE: Duration = Duration::from_millis(1_500);

/// Most characters of a notice shown on a card: output chooses them, and
/// each is shaped when it is first drawn.
const MAX_NOTICE: usize = 64;

/// Least time a notice is shown before the next one replaces it.
const NOTICE_INTERVAL: Duration = Duration::from_millis(500);

/// What an agent is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It is producing output.
    Working,
    /// It is quiet, or asked for attention: it waits for the user.
    Waiting,
}

/// The signals seen from one agent session.
#[derive(Debug, Default, Clone)]
pub struct Activity {
    /// The last output that counts as work.
    worked: Option<Instant>,
    /// The last time the user typed or the session changed size.
    disturbed: Option<Instant>,
    /// When it last rang the bell or sent a notice.
    asked: Option<Instant>,
    /// Its last notice, until the user types.
    notice: Option<String>,
    /// When `notice` was set.
    noticed: Option<Instant>,
    /// The notice that replaces it once it was shown long enough.
    next: Option<String>,
    /// The last time the user had it in view.
    seen: Option<Instant>,
}

impl Activity {
    /// A session that was just started: starting up counts as work.
    pub fn started(now: Instant) -> Self {
        Self {
            worked: Some(now),
            ..Self::default()
        }
    }

    /// It printed something.
    pub fn output(&mut self, now: Instant) {
        let within = |since: Option<Instant>, span| {
            since.is_some_and(|since| now.saturating_duration_since(since) < span)
        };
        if !within(self.disturbed, ECHO) && !within(self.asked, SETTLE) {
            self.worked = Some(now);
            self.asked = None;
        }
    }

    /// The user typed into it: what it asked for was seen.
    pub fn input(&mut self, now: Instant) {
        self.disturbed = Some(now);
        self.asked = None;
        self.notice = None;
        self.next = None;
    }

    /// Its size changed, so it redraws.
    pub fn resized(&mut self, now: Instant) {
        self.disturbed = Some(now);
    }

    /// It rang the bell.
    pub fn bell(&mut self, now: Instant) {
        self.asked = Some(now);
    }

    /// It sent a notice. The text comes from the program: characters that
    /// display differently from what they are are left out.
    pub fn notice(&mut self, text: &str, now: Instant) {
        self.asked = Some(now);
        let text: String = text
            .chars()
            .filter(|&ch| !crate::completion::is_deceptive(ch))
            .collect();
        let text: String = text.trim().chars().take(MAX_NOTICE).collect();
        if self.notice_is_new(now) {
            self.next = Some(text);
        } else {
            self.notice = Some(text);
            self.noticed = Some(now);
            self.next = None;
        }
    }

    /// Whether the notice was set too recently to be replaced.
    fn notice_is_new(&self, now: Instant) -> bool {
        self.noticed
            .is_some_and(|set| now.saturating_duration_since(set) < NOTICE_INTERVAL)
    }

    /// Time passed: shows the notice that waited long enough.
    pub fn tick(&mut self, now: Instant) {
        if self.next.is_some() && !self.notice_is_new(now) {
            self.notice = self.next.take();
            self.noticed = Some(now);
        }
    }

    /// What it is doing at `now`.
    pub fn state(&self, now: Instant) -> State {
        let busy = self
            .worked
            .is_some_and(|worked| now.saturating_duration_since(worked) < QUIET);
        if busy && self.asked.is_none() {
            State::Working
        } else {
            State::Waiting
        }
    }

    /// Whether what its card shows may change just because time passes.
    pub fn changes(&self, now: Instant) -> bool {
        self.next.is_some() || self.state(now) == State::Working
    }

    /// The user has it in view.
    pub fn look(&mut self, now: Instant) {
        self.seen = Some(now);
    }

    /// Whether it went from working to waiting out of the user's view.
    pub fn needs_attention(&self, now: Instant) -> bool {
        // It is noticed to wait once quiet, or as soon as it asks.
        let quiet = self.worked.map(|worked| worked + QUIET);
        let since = self.asked.or(quiet);
        self.state(now) == State::Waiting && since.is_some_and(|since| self.seen < Some(since))
    }

    /// Its last notice, if the user has not typed since.
    pub fn last_notice(&self) -> Option<&str> {
        self.notice.as_deref().filter(|text| !text.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn it_works_while_it_prints_and_waits_once_quiet() {
        let start = Instant::now();
        let mut activity = Activity::started(start);
        assert_eq!(activity.state(start), State::Working);
        activity.output(at(start, 1_000));
        assert_eq!(activity.state(at(start, 2_900)), State::Working);
        assert_eq!(activity.state(at(start, 3_000)), State::Waiting);
        activity.output(at(start, 9_000));
        assert_eq!(activity.state(at(start, 9_100)), State::Working);
    }

    #[test]
    fn the_echo_of_typing_and_redraws_are_not_work() {
        let start = Instant::now();
        let mut activity = Activity::default();
        activity.input(start);
        activity.output(at(start, 100));
        assert_eq!(activity.state(at(start, 100)), State::Waiting);
        activity.resized(at(start, 5_000));
        activity.output(at(start, 5_200));
        assert_eq!(activity.state(at(start, 5_200)), State::Waiting);
        // Output that goes on after the echo is work.
        activity.output(at(start, 5_600));
        assert_eq!(activity.state(at(start, 5_600)), State::Working);
    }

    #[test]
    fn the_bell_means_waiting_at_once_despite_the_last_redraw() {
        let start = Instant::now();
        let mut activity = Activity::started(start);
        activity.bell(at(start, 500));
        activity.output(at(start, 600));
        assert_eq!(activity.state(at(start, 600)), State::Waiting);
        // An agent that goes on by itself is working again.
        activity.output(at(start, 2_500));
        assert_eq!(activity.state(at(start, 2_500)), State::Working);
    }

    #[test]
    fn notices_stay_until_the_user_types_and_are_cleaned() {
        let start = Instant::now();
        let mut activity = Activity::default();
        activity.notice(" needs \u{202e}approval ", start);
        assert_eq!(activity.last_notice(), Some("needs approval"));
        assert_eq!(activity.state(start), State::Waiting);
        activity.output(at(start, 10_000));
        assert_eq!(activity.last_notice(), Some("needs approval"));
        activity.input(at(start, 11_000));
        assert_eq!(activity.last_notice(), None);
        activity.notice("\u{200b} ", at(start, 12_000));
        assert_eq!(activity.last_notice(), None);
    }

    #[test]
    fn a_flood_of_notices_changes_the_card_at_a_bounded_rate() {
        let start = Instant::now();
        let mut activity = Activity::default();
        let (mut shown, mut changes) = (None, 0);
        for index in 0..1_000 {
            let now = at(start, index);
            activity.notice(&format!("{index}"), now);
            activity.tick(now);
            if shown.as_deref() != activity.last_notice() {
                changes += 1;
                shown = activity.last_notice().map(str::to_owned);
            }
        }
        assert!(changes <= 3, "{changes}");
        // The last one is shown in the end, without any more output.
        let later = at(start, 5_000);
        assert!(activity.changes(later));
        activity.tick(later);
        assert_eq!(activity.last_notice(), Some("999"));
        assert!(!activity.changes(later));
    }

    #[test]
    fn long_notices_are_cut() {
        let mut activity = Activity::default();
        activity.notice(&"é".repeat(300), Instant::now());
        assert_eq!(
            activity.last_notice().map(|text| text.chars().count()),
            Some(MAX_NOTICE)
        );
    }

    #[test]
    fn it_needs_the_user_only_if_it_stopped_out_of_view() {
        let start = Instant::now();
        let mut activity = Activity::started(start);
        activity.look(at(start, 100));
        activity.output(at(start, 1_000));
        assert!(!activity.needs_attention(at(start, 1_100)), "still working");
        assert!(activity.needs_attention(at(start, 3_100)));
        activity.look(at(start, 4_000));
        assert!(!activity.needs_attention(at(start, 4_100)));
        // It asks while out of view, at once.
        activity.output(at(start, 9_000));
        activity.bell(at(start, 9_100));
        assert!(activity.needs_attention(at(start, 9_100)));
        // It stops in view.
        activity.input(at(start, 9_200));
        activity.output(at(start, 10_000));
        activity.look(at(start, 12_500));
        assert!(!activity.needs_attention(at(start, 13_000)));
    }

    #[test]
    fn times_out_of_order_do_not_panic() {
        let start = Instant::now();
        let mut activity = Activity::started(at(start, 5_000));
        activity.input(at(start, 9_000));
        activity.output(start);
        assert_eq!(activity.state(start), State::Working);
    }
}
