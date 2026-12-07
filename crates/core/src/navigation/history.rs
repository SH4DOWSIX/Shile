//! Back / forward / up for one tab, like a web browser's history. The places are folders and the
//! Home page ([`Place`]).

use super::place::Place;

/// How many places back (and forward) are remembered.
const LIMIT: usize = 100;

/// Where a view has been and where it is.
#[derive(Clone, Debug)]
pub struct History {
    /// Earlier locations, oldest first.
    back: Vec<Place>,
    current: Place,
    /// Places gone back from, nearest last.
    forward: Vec<Place>,
}

impl History {
    /// A history that starts at `start`.
    pub fn new(start: impl Into<Place>) -> Self {
        Self {
            back: Vec::new(),
            current: start.into(),
            forward: Vec::new(),
        }
    }

    /// Where the view is now.
    pub fn current(&self) -> &Place {
        &self.current
    }

    /// Goes to `to`, like clicking a folder: it can be gone back from, and the forward list is
    /// cleared. Returns `false` (and changes nothing) if `to` is already the current place.
    pub fn navigate(&mut self, to: impl Into<Place>) -> bool {
        let to = to.into();
        if to.same_place(&self.current) {
            return false;
        }
        let from = std::mem::replace(&mut self.current, to);
        self.back.push(from);
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    /// Goes to the folder above. Returns the name of the folder just left, so the view can select
    /// it (as Explorer does). `None` at a drive root, a computer (`\\server`) or the Home page; a
    /// share's root goes up to its computer.
    pub fn up(&mut self) -> Option<String> {
        let parent = self.current.parent()?;
        let left = self.current.name_in_parent()?;
        self.navigate(parent);
        Some(left)
    }

    /// Goes back one step. `None` if there is nowhere to go back to.
    pub fn back(&mut self) -> Option<&Place> {
        self.go_back(1)
    }

    /// Goes forward one step. `None` if there is nowhere to go forward to.
    pub fn forward(&mut self) -> Option<&Place> {
        self.go_forward(1)
    }

    /// Goes back `steps` steps at once (from the history list). `None` if there aren't that many.
    pub fn go_back(&mut self, steps: usize) -> Option<&Place> {
        if steps == 0 || steps > self.back.len() {
            return None;
        }
        for _ in 0..steps {
            let previous = self.back.pop()?;
            let left = std::mem::replace(&mut self.current, previous);
            self.forward.push(left);
        }
        Some(&self.current)
    }

    /// Goes forward `steps` steps at once. `None` if there aren't that many.
    pub fn go_forward(&mut self, steps: usize) -> Option<&Place> {
        if steps == 0 || steps > self.forward.len() {
            return None;
        }
        for _ in 0..steps {
            let next = self.forward.pop()?;
            let left = std::mem::replace(&mut self.current, next);
            self.back.push(left);
        }
        Some(&self.current)
    }

    /// Whether Back would do anything.
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether Forward would do anything.
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Whether Up would do anything.
    pub fn can_go_up(&self) -> bool {
        self.current.parent().is_some()
    }

    /// The places Back leads to, nearest first (for the history list).
    pub fn back_list(&self) -> impl Iterator<Item = &Place> {
        self.back.iter().rev()
    }

    /// The places Forward leads to, nearest first.
    pub fn forward_list(&self) -> impl Iterator<Item = &Place> {
        self.forward.iter().rev()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::Location;

    fn loc(path: &str) -> Location {
        Location::parse_with(path, None, &|_| None).expect("valid path")
    }

    fn here(h: &History) -> String {
        h.current().to_string()
    }

    #[test]
    fn back_and_forward_like_a_browser() {
        let mut h = History::new(loc(r"C:\"));
        assert!(!h.can_go_back() && !h.can_go_forward());
        assert!(h.navigate(loc(r"C:\Users")));
        assert!(h.navigate(loc(r"C:\Users\me")));
        assert_eq!(
            h.back().map(ToString::to_string).as_deref(),
            Some(r"C:\Users")
        );
        assert_eq!(h.back().map(ToString::to_string).as_deref(), Some(r"C:\"));
        assert_eq!(h.back(), None);
        assert_eq!(here(&h), r"C:\");
        assert_eq!(
            h.forward().map(ToString::to_string).as_deref(),
            Some(r"C:\Users")
        );
        assert!(h.can_go_back() && h.can_go_forward());
    }

    #[test]
    fn going_somewhere_new_clears_forward() {
        let mut h = History::new(loc(r"C:\a"));
        h.navigate(loc(r"C:\b"));
        h.back();
        assert!(h.can_go_forward());
        h.navigate(loc(r"C:\c"));
        assert!(!h.can_go_forward());
        let back: Vec<String> = h.back_list().map(ToString::to_string).collect();
        assert_eq!(back, [r"C:\a"]);
    }

    #[test]
    fn the_same_folder_is_not_added_twice() {
        let mut h = History::new(loc(r"C:\Users"));
        assert!(!h.navigate(loc(r"c:\users\")));
        assert!(!h.can_go_back());
    }

    #[test]
    fn up_goes_to_the_parent_and_names_the_folder_left() {
        let mut h = History::new(loc(r"C:\Users\me"));
        assert_eq!(h.up().as_deref(), Some("me"));
        assert_eq!(here(&h), r"C:\Users");
        assert_eq!(h.up().as_deref(), Some("Users"));
        assert_eq!(here(&h), r"C:\");
        assert!(!h.can_go_up());
        assert_eq!(h.up(), None);
        // Up is a normal step: Back returns.
        assert_eq!(
            h.back().map(ToString::to_string).as_deref(),
            Some(r"C:\Users")
        );
    }

    #[test]
    fn up_from_a_share_goes_to_its_computer_and_names_the_share() {
        let mut h = History::new(loc(r"\\nas\media\films"));
        assert_eq!(h.up().as_deref(), Some("films"));
        assert_eq!(h.up().as_deref(), Some("media"));
        assert_eq!(here(&h), r"\\nas");
        assert!(!h.can_go_up());
        assert_eq!(h.up(), None);
    }

    #[test]
    fn jumping_several_steps_from_the_history_list() {
        let mut h = History::new(loc(r"C:\1"));
        for p in [r"C:\2", r"C:\3", r"C:\4"] {
            h.navigate(loc(p));
        }
        let back: Vec<String> = h.back_list().map(ToString::to_string).collect();
        assert_eq!(back, [r"C:\3", r"C:\2", r"C:\1"]);
        assert_eq!(
            h.go_back(2).map(ToString::to_string).as_deref(),
            Some(r"C:\2")
        );
        let forward: Vec<String> = h.forward_list().map(ToString::to_string).collect();
        assert_eq!(forward, [r"C:\3", r"C:\4"]);
        assert_eq!(
            h.go_forward(2).map(ToString::to_string).as_deref(),
            Some(r"C:\4")
        );
        assert_eq!(h.go_back(9), None);
        assert_eq!(h.go_back(0), None);
        assert_eq!(here(&h), r"C:\4");
    }

    #[test]
    fn home_is_a_stop_like_any_folder() {
        let mut h = History::new(Place::Home);
        assert!(!h.can_go_up());
        assert_eq!(h.up(), None);
        assert!(h.navigate(loc(r"C:\Users")));
        assert!(h.can_go_up());
        assert_eq!(h.back(), Some(&Place::Home));
        assert!(!h.navigate(Place::Home), "already home");
        assert_eq!(
            h.forward().map(ToString::to_string).as_deref(),
            Some(r"C:\Users")
        );
        assert!(h.navigate(Place::Home));
        assert_eq!(here(&h), "Home");
        let back: Vec<String> = h.back_list().map(ToString::to_string).collect();
        assert_eq!(back, [r"C:\Users", "Home"]);
    }

    #[test]
    fn history_is_capped() {
        let mut h = History::new(loc(r"C:\start"));
        for i in 0..250 {
            h.navigate(loc(&format!(r"C:\f{i}")));
        }
        assert_eq!(h.back_list().count(), LIMIT);
        assert_eq!(
            h.back_list().last().map(ToString::to_string).as_deref(),
            Some(r"C:\f149")
        );
    }
}
