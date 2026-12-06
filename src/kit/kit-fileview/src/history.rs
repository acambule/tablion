//! Where a file view has been: back, forward and up. Pure logic, no user interface.

use std::path::{Path, PathBuf};

/// How many places back can go.
const LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    current: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

impl History {
    pub fn new(start: PathBuf) -> Self {
        Self {
            current: start,
            back: Vec::new(),
            forward: Vec::new(),
        }
    }

    pub fn current(&self) -> &Path {
        &self.current
    }

    /// The places behind (oldest first), the current place and the places ahead (the next one
    /// last), for saving the history.
    pub fn parts(&self) -> (&[PathBuf], &Path, &[PathBuf]) {
        (&self.back, &self.current, &self.forward)
    }

    /// A history from what [`History::parts`] gave. Too long lists are cut at the limit.
    pub fn from_parts(mut back: Vec<PathBuf>, current: PathBuf, mut forward: Vec<PathBuf>) -> Self {
        if back.len() > LIMIT {
            back.drain(..back.len() - LIMIT);
        }
        forward.truncate(LIMIT);
        Self {
            current,
            back,
            forward,
        }
    }

    /// Goes to a place. What was forward is forgotten, as in a browser. The same place again
    /// changes nothing.
    pub fn go(&mut self, to: PathBuf) {
        if to == self.current {
            return;
        }
        let from = std::mem::replace(&mut self.current, to);
        self.back.push(from);
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// The folder above, if there is one.
    pub fn parent(&self) -> Option<PathBuf> {
        // The trash is a place of its own: nothing is above it.
        if kit_fs::trash::is_location(&self.current) {
            return None;
        }
        self.current.parent().map(Path::to_owned)
    }

    pub fn can_up(&self) -> bool {
        self.parent().is_some()
    }

    /// Goes back; returns the place that was left, so that it can be selected.
    pub fn back(&mut self) -> Option<&Path> {
        let to = self.back.pop()?;
        self.forward.push(std::mem::replace(&mut self.current, to));
        Some(self.forward.last()?.as_path())
    }

    pub fn forward(&mut self) -> Option<&Path> {
        let to = self.forward.pop()?;
        self.back.push(std::mem::replace(&mut self.current, to));
        Some(self.back.last()?.as_path())
    }

    /// Goes to the parent folder; returns the place that was left.
    pub fn up(&mut self) -> Option<PathBuf> {
        let parent = self.parent()?;
        let left = self.current.clone();
        self.go(parent);
        Some(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn parts_bring_the_same_history_back() {
        let mut h = History::new(p("/a"));
        h.go(p("/a/b"));
        h.go(p("/a/b/c"));
        h.back();
        let (back, current, forward) = h.parts();
        let copy = History::from_parts(back.to_vec(), current.to_owned(), forward.to_vec());
        assert_eq!(copy, h);
        let long: Vec<PathBuf> = (0..LIMIT + 7).map(|i| p(&format!("/{i}"))).collect();
        let cut = History::from_parts(long.clone(), p("/x"), Vec::new());
        assert_eq!(cut.parts().0.len(), LIMIT);
        assert_eq!(cut.parts().0.first(), long.get(7));
    }

    #[test]
    fn back_and_forward_walk_the_places_in_order() {
        let mut h = History::new(p("/a"));
        assert!(!h.can_back() && !h.can_forward());
        h.go(p("/a/b"));
        h.go(p("/a/b/c"));
        assert_eq!(h.back(), Some(p("/a/b/c").as_path()));
        assert_eq!(h.current(), Path::new("/a/b"));
        assert_eq!(h.back(), Some(p("/a/b").as_path()));
        assert_eq!(h.back(), None);
        assert_eq!(h.current(), Path::new("/a"));
        assert_eq!(h.forward(), Some(p("/a").as_path()));
        assert_eq!(h.forward(), Some(p("/a/b").as_path()));
        assert_eq!(h.forward(), None);
        assert_eq!(h.current(), Path::new("/a/b/c"));
    }

    #[test]
    fn a_new_place_forgets_what_was_forward_and_the_same_place_is_no_step() {
        let mut h = History::new(p("/a"));
        h.go(p("/b"));
        h.go(p("/b"));
        assert_eq!(h.back(), Some(p("/b").as_path()));
        assert!(!h.can_back());
        assert!(h.can_forward());
        h.go(p("/c"));
        assert!(!h.can_forward());
    }

    #[test]
    fn up_goes_to_the_parent_and_says_where_it_came_from() {
        let mut h = History::new(p("/a/b"));
        assert_eq!(h.up(), Some(p("/a/b")));
        assert_eq!(h.current(), Path::new("/a"));
        assert_eq!(h.up(), Some(p("/a")));
        assert_eq!(h.current(), Path::new("/"));
        assert!(!h.can_up());
        assert_eq!(h.up(), None);
        // Up is a step like any other.
        assert_eq!(h.back(), Some(p("/").as_path()));
        assert_eq!(h.current(), Path::new("/a"));
    }

    #[test]
    fn the_history_is_limited() {
        let mut h = History::new(p("/0"));
        for i in 1..=(LIMIT + 20) {
            h.go(PathBuf::from(format!("/{i}")));
        }
        let mut steps = 0;
        while h.back().is_some() {
            steps += 1;
        }
        assert_eq!(steps, LIMIT);
    }
}
