//! Back and forward (UI-15): the places the user was at, oldest first.

use aegis_client::explorer::ExplorerKey;
use aegis_client::view::Selection;
use gpui_component::dock::PanelId;

/// How many places are kept.
const MOST: usize = 100;

/// A page of the center.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CenterPage {
    /// Opened from this explorer row, and opened again if it was closed.
    Row(ExplorerKey),
    /// Reports, reviews and the like: gone once closed.
    Panel(PanelId),
}

/// A page and what was selected there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub page: CenterPage,
    pub selection: Option<Selection>,
}

/// The places, and which of them is on show.
#[derive(Default)]
pub(super) struct Places {
    all: Vec<Place>,
    at: usize,
}

impl Places {
    /// The place on show.
    pub(super) fn current(&self) -> Option<Place> {
        self.all.get(self.at).copied()
    }

    /// Goes to `place`. What was ahead is forgotten, as in a browser.
    pub(super) fn visit(&mut self, place: Place) {
        if self.current() == Some(place) {
            return;
        }
        self.all.truncate(self.at + 1);
        self.all.push(place);
        if self.all.len() > MOST {
            self.all.remove(0);
        }
        self.at = self.all.len() - 1;
    }

    /// Whether there is a place `by` steps from here.
    pub(super) fn can_step(&self, by: isize) -> bool {
        let to = self.at.checked_add_signed(by);
        to.is_some_and(|to| to < self.all.len())
    }

    /// Goes `by` steps and returns the place there.
    pub(super) fn step(&mut self, by: isize) -> Option<Place> {
        if !self.can_step(by) {
            return None;
        }
        self.at = self.at.checked_add_signed(by)?;
        self.current()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visit_forgets_what_was_ahead_and_a_hundred_places_are_kept() {
        let ids: Vec<_> = (0..=200)
            .map(|_| aegis_model::ElementId::new_v7())
            .collect();
        let place = |n: usize| Place {
            page: CenterPage::Row(ExplorerKey::Root),
            selection: Some(Selection::System(ids[n])),
        };
        let mut p = Places::default();
        assert_eq!(p.step(-1), None);
        for n in [1, 2, 2, 3] {
            p.visit(place(n));
        }
        assert_eq!(p.step(-1), Some(place(2)));
        assert_eq!(p.step(-1), Some(place(1)));
        assert!(!p.can_step(-1));
        assert_eq!(p.step(1), Some(place(2)));
        p.visit(place(4));
        assert!(!p.can_step(1));
        assert_eq!(p.step(-1), Some(place(2)));
        for n in 5..=200 {
            p.visit(place(n));
        }
        assert_eq!(p.all.len(), MOST);
        assert_eq!(p.current(), Some(place(200)));
    }
}
