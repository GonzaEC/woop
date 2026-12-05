//! The sessions of the window, how their panes are laid out, and which pane
//! has the focus. Only numbers of panes: nothing here starts or ends a
//! session, so all of it can be tested without one.

use iced::widget::pane_grid;

use crate::pane::PaneId;

/// The layout of one tab's panes, and which one has the focus.
pub struct Tab {
    /// Stable identifier, so each tab keeps its own widget state: the pane
    /// grids of different tabs number their panes alike.
    pub id: u64,
    /// The panes.
    pub grid: pane_grid::State<PaneId>,
    /// The one with the focus.
    pub focus: pane_grid::Pane,
    /// What the session runs: a shell, or a command-line agent (ADR 0031).
    pub kind: SessionKind,
    /// The name the user gave it.
    pub name: Option<String>,
}

/// What a session runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionKind {
    /// The user's shell.
    Terminal,
    /// A command-line agent.
    Agent {
        /// The agent's name, from its preset.
        name: String,
        /// When it started, for how long it has run.
        started: std::time::Instant,
        /// The directory it started in, as shown.
        directory: Option<String>,
        /// The whole path of that directory, to archive it.
        path: Option<std::path::PathBuf>,
    },
}

impl Tab {
    /// A tab with one pane, which also identifies it: panes are never
    /// numbered twice.
    pub fn new(pane: PaneId, kind: SessionKind) -> Self {
        let (grid, focus) = pane_grid::State::new(pane);
        Self {
            id: pane,
            grid,
            focus,
            kind,
            name: None,
        }
    }

    /// The pane with the focus.
    pub fn focused(&self) -> Option<PaneId> {
        self.grid.get(self.focus).copied()
    }

    /// Its panes.
    pub fn panes(&self) -> impl Iterator<Item = PaneId> {
        self.grid.iter().map(|(_, &pane)| pane)
    }

    /// Where pane `pane` is.
    fn place(&self, pane: PaneId) -> Option<pane_grid::Pane> {
        let mut places = self.grid.iter();
        places.find(|&(_, &one)| one == pane).map(|(&at, _)| at)
    }
}

/// What removing a pane took with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// It was not there.
    Nothing,
    /// The pane.
    Pane,
    /// Its tab, which had no other.
    Tab,
}

/// Every session, in order, and the one shown.
#[derive(Default)]
pub struct Tabs {
    all: Vec<Tab>,
    /// Always the index of one of them, or 0 if there are none.
    active: usize,
}

impl std::ops::Deref for Tabs {
    type Target = [Tab];

    fn deref(&self) -> &[Tab] {
        &self.all
    }
}

impl Tabs {
    /// The index of the one shown.
    pub fn active(&self) -> usize {
        self.active
    }

    /// The one shown.
    pub fn shown(&self) -> Option<&Tab> {
        self.all.get(self.active)
    }

    /// The one shown, to change its layout.
    pub fn shown_mut(&mut self) -> Option<&mut Tab> {
        self.all.get_mut(self.active)
    }

    /// The pane with the focus, in the one shown.
    pub fn focused(&self) -> Option<PaneId> {
        self.shown()?.focused()
    }

    /// Where tab `id` is.
    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.all.iter().position(|tab| tab.id == id)
    }

    /// Tab `id`.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.all.iter_mut().find(|tab| tab.id == id)
    }

    /// Whether pane `pane` is in the one shown.
    pub fn shows(&self, pane: PaneId) -> bool {
        self.shown().is_some_and(|tab| tab.place(pane).is_some())
    }

    /// Shows tab number `index`, if there is one.
    pub fn show(&mut self, index: usize) {
        if index < self.all.len() {
            self.active = index;
        }
    }

    /// Shows the one after the shown one, or before it, around the ends.
    pub fn step(&mut self, forward: bool) {
        let count = self.all.len();
        if count > 1 {
            let by = if forward { 1 } else { count - 1 };
            self.active = (self.active + by) % count;
        }
    }

    /// Adds one at the end and shows it.
    pub fn push(&mut self, tab: Tab) {
        self.all.push(tab);
        self.active = self.all.len() - 1;
    }

    /// Adds one at `index`. The one shown stays shown.
    pub fn insert(&mut self, index: usize, tab: Tab) {
        let index = index.min(self.all.len());
        if !self.all.is_empty() && index <= self.active {
            self.active += 1;
        }
        self.all.insert(index, tab);
    }

    /// Two of them change places. The one shown stays shown.
    pub fn swap(&mut self, one: usize, other: usize) {
        if one.max(other) >= self.all.len() {
            return;
        }
        self.all.swap(one, other);
        if self.active == one {
            self.active = other;
        } else if self.active == other {
            self.active = one;
        }
    }

    /// Gives the focus to pane `pane` of the one shown. Returns whether it
    /// is there.
    pub fn focus(&mut self, pane: PaneId) -> bool {
        let Some(tab) = self.shown_mut() else {
            return false;
        };
        let Some(place) = tab.place(pane) else {
            return false;
        };
        tab.focus = place;
        true
    }

    /// Moves the focus to the pane next to it.
    pub fn move_focus(&mut self, direction: pane_grid::Direction) {
        if let Some(tab) = self.shown_mut()
            && let Some(next) = tab.grid.adjacent(tab.focus, direction)
        {
            tab.focus = next;
        }
    }

    /// Splits the pane with the focus, and gives it to the new one, `pane`.
    pub fn split(&mut self, axis: pane_grid::Axis, pane: PaneId) {
        if let Some(tab) = self.shown_mut()
            && let Some((place, _)) = tab.grid.split(axis, tab.focus, pane)
        {
            tab.focus = place;
        }
    }

    /// Takes pane `pane` out, and its tab if it has no other. The pane next
    /// to it gets the focus it had. If its tab was shown, the one before it
    /// is, or the new first one.
    pub fn remove(&mut self, pane: PaneId) -> Removed {
        let found = self
            .all
            .iter()
            .enumerate()
            .find_map(|(index, tab)| Some((index, tab.place(pane)?)));
        let Some((index, place)) = found else {
            return Removed::Nothing;
        };
        let tab = &mut self.all[index];
        if let Some((_, sibling)) = tab.grid.close(place) {
            if tab.focus == place {
                tab.focus = sibling;
            }
            return Removed::Pane;
        }
        self.all.remove(index);
        if self.active >= index && self.active > 0 {
            self.active -= 1;
        }
        Removed::Tab
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pane_grid::{Axis, Direction};
    use proptest::prelude::*;

    fn tab(pane: PaneId) -> Tab {
        Tab::new(pane, SessionKind::Terminal)
    }

    fn tabs(panes: &[PaneId]) -> Tabs {
        let mut tabs = Tabs::default();
        for &pane in panes {
            tabs.push(tab(pane));
        }
        tabs
    }

    fn order(tabs: &Tabs) -> Vec<u64> {
        tabs.iter().map(|tab| tab.id).collect()
    }

    #[test]
    fn without_any_nothing_is_shown_and_nothing_fails() {
        let mut tabs = Tabs::default();
        tabs.step(true);
        tabs.show(3);
        tabs.swap(0, 1);
        tabs.split(Axis::Vertical, 1);
        tabs.move_focus(Direction::Left);
        assert!(!tabs.focus(1) && !tabs.shows(1));
        assert_eq!(tabs.remove(1), Removed::Nothing);
        assert_eq!((tabs.focused(), tabs.active(), tabs.len()), (None, 0, 0));
    }

    #[test]
    fn the_one_shown_stays_shown_when_others_come_go_or_move() {
        let mut all = tabs(&[1, 2, 3]);
        all.show(1);
        all.insert(0, tab(4));
        assert_eq!((order(&all), all.focused()), (vec![4, 1, 2, 3], Some(2)));
        all.insert(9, tab(5));
        all.insert(3, tab(6));
        assert_eq!(
            (order(&all), all.focused()),
            (vec![4, 1, 2, 6, 3, 5], Some(2))
        );
        all.swap(2, 5);
        assert_eq!((all.active(), all.focused()), (5, Some(2)));
        all.swap(5, 0);
        assert_eq!((all.active(), all.focused()), (0, Some(2)));
        all.swap(1, 2);
        all.swap(0, 99);
        assert_eq!(all.focused(), Some(2));
        assert_eq!(all.remove(4), Removed::Tab);
        assert_eq!(all.remove(1), Removed::Tab);
        assert_eq!(all.focused(), Some(2));
        // The first one, into none.
        let mut all = Tabs::default();
        all.insert(0, tab(1));
        assert_eq!((all.active(), all.focused()), (0, Some(1)));
    }

    #[test]
    fn closing_the_one_shown_shows_the_one_before_it() {
        let mut all = tabs(&[1, 2, 3]);
        all.remove(3);
        assert_eq!(all.focused(), Some(2));
        all.show(0);
        all.remove(1);
        assert_eq!(all.focused(), Some(2));
        all.remove(2);
        assert_eq!((all.focused(), all.active()), (None, 0));
    }

    #[test]
    fn going_through_them_goes_around_the_ends() {
        let mut all = tabs(&[1, 2, 3]);
        all.step(true);
        assert_eq!(all.focused(), Some(1));
        all.step(false);
        assert_eq!(all.focused(), Some(3));
        all.show(7);
        assert_eq!(all.focused(), Some(3));
    }

    #[test]
    fn the_focus_goes_to_the_pane_next_to_the_one_that_closes() {
        let mut all = tabs(&[1]);
        all.split(Axis::Vertical, 2);
        all.split(Axis::Horizontal, 3);
        assert_eq!(all.focused(), Some(3));
        all.move_focus(Direction::Left);
        assert_eq!(all.focused(), Some(1));
        all.move_focus(Direction::Left);
        assert_eq!(all.focused(), Some(1), "nothing is there");
        // One without the focus.
        assert_eq!(all.remove(2), Removed::Pane);
        assert_eq!(all.focused(), Some(1));
        assert_eq!(all.remove(1), Removed::Pane);
        assert_eq!(all.focused(), Some(3));
        // Its tab is still the one its first pane named.
        assert_eq!((order(&all), all.index_of(1)), (vec![1], Some(0)));
        assert_eq!(all.remove(3), Removed::Tab);
    }

    #[test]
    fn only_panes_that_are_shown_get_the_focus() {
        let mut all = tabs(&[1, 2]);
        all.split(Axis::Vertical, 3);
        assert!(all.shows(2) && all.shows(3) && !all.shows(1));
        assert!(all.focus(2) && !all.focus(1));
        assert_eq!(all.focused(), Some(2));
        all.show(0);
        assert_eq!(all.focused(), Some(1));
    }

    proptest! {
        /// Whatever is done, one that is there is shown, its focus is one of
        /// its panes, and every pane is in one place.
        #[test]
        fn something_is_always_shown_and_focused(
            steps in prop::collection::vec((0..9_u8, 0..12_usize, 0..12_usize), 0..60)
        ) {
            let mut all = Tabs::default();
            let mut panes = std::collections::BTreeSet::new();
            for (next, (step, one, other)) in (1..).zip(steps) {
                let some = panes.iter().copied().nth(one).unwrap_or(99);
                match step {
                    0 | 1 => {
                        all.push(tab(next));
                        panes.insert(next);
                    }
                    2 => {
                        all.insert(one, tab(next));
                        panes.insert(next);
                    }
                    3 if !all.is_empty() => {
                        let axis = if other % 2 == 0 { Axis::Vertical } else { Axis::Horizontal };
                        all.split(axis, next);
                        panes.insert(next);
                    }
                    4 => {
                        all.remove(some);
                        panes.remove(&some);
                    }
                    5 => all.swap(one, other),
                    6 => all.show(one),
                    7 => {
                        all.focus(some);
                    }
                    _ => all.step(other % 2 == 0),
                }
                prop_assert_eq!(all.is_empty(), panes.is_empty());
                let mut there: Vec<PaneId> = all.iter().flat_map(Tab::panes).collect();
                there.sort_unstable();
                prop_assert_eq!(&there, &panes.iter().copied().collect::<Vec<_>>());
                if all.is_empty() {
                    prop_assert_eq!((all.active(), all.focused()), (0, None));
                } else {
                    let focused = all.focused();
                    prop_assert!(focused.is_some_and(|pane| all.shows(pane)));
                }
            }
        }
    }
}
