//! Keeping the two lists at the same place while comparing. Each list scrolls by itself; before
//! every frame, the one that moved takes the other along ([`Together::follow`]).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Pixels, UniformListScrollHandle, point, px};

/// The two lists' scroll positions.
#[derive(Clone)]
pub struct Together {
    lists: [UniformListScrollHandle; 2],
    /// Where both were after the last frame.
    agreed: Rc<Cell<Pixels>>,
}

impl Together {
    /// Puts both lists where `lists[from]` is.
    pub fn new(lists: [UniformListScrollHandle; 2], from: usize) -> Self {
        let together = Self {
            lists,
            agreed: Rc::new(Cell::new(px(0.))),
        };
        let at = together.at(from);
        together.put(1 - from, at);
        together.agreed.set(at);
        together
    }

    fn at(&self, list: usize) -> Pixels {
        self.lists[list].0.borrow().base_handle.offset().y
    }

    fn put(&self, list: usize, y: Pixels) {
        let state = self.lists[list].0.borrow();
        let x = state.base_handle.offset().x;
        state.base_handle.set_offset(point(x, y));
    }

    /// A frame is about to be drawn: if one list was scrolled since the last, the other follows.
    pub fn follow(&self) {
        let (left, right) = (self.at(0), self.at(1));
        if left == right {
            return;
        }
        if left == self.agreed.get() {
            self.put(0, right);
            self.agreed.set(right);
        } else {
            self.put(1, left);
            self.agreed.set(left);
        }
    }

    /// Both lists have been laid out: notes where they are now (a key may have moved them).
    pub fn settled(&self) {
        let left = self.at(0);
        if left == self.at(1) {
            self.agreed.set(left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_that_moved_takes_the_other_along() {
        let lists = [(); 2].map(|()| UniformListScrollHandle::new());
        let together = Together::new(lists, 0);
        let both = || (together.at(0), together.at(1));
        together.put(1, px(-50.));
        together.follow();
        assert_eq!(both(), (px(-50.), px(-50.)));
        together.put(0, px(-20.));
        together.follow();
        assert_eq!(both(), (px(-20.), px(-20.)));
        // A key moved both while the frame was drawn; then the right one is scrolled.
        together.put(0, px(-90.));
        together.put(1, px(-90.));
        together.settled();
        together.put(1, px(-100.));
        together.follow();
        assert_eq!(both(), (px(-100.), px(-100.)));
    }
}
