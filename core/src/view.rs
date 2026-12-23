//! Where one is looking, and how that turns into dots.

use crate::canvas::{Rect, P};

/// A window on the map. A dot is `1 << shift` units wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub centre: P,
    pub shift: u8,
    pub w: i32,
    pub h: i32,
}

impl View {
    /// The top left dot, counted from the map's zero. Whole dots, so that a pattern
    /// moves along with the map when it is pushed.
    pub fn corner(&self) -> P { ((self.centre.0 >> self.shift) - self.w / 2, (self.centre.1 >> self.shift) - self.h / 2) }

    pub fn dot(&self, p: P) -> P {
        let (c, half) = (self.corner(), (1 << self.shift) >> 1);
        ((p.0.saturating_add(half) >> self.shift) - c.0, (p.1.saturating_add(half) >> self.shift) - c.1)
    }

    /// The middle of a dot, in units.
    pub fn place(&self, p: P) -> P {
        let c = self.corner();
        ((p.0 + c.0) << self.shift, (p.1 + c.1) << self.shift)
    }

    pub fn area(&self) -> Rect { Rect::new(0, 0, self.w - 1, self.h - 1) }

    /// What is in view, in units, with `margin` dots around it.
    pub fn units(&self, margin: i32) -> Rect {
        let (a, b) = (self.place((-margin, -margin)), self.place((self.w + margin, self.h + margin)));
        Rect::new(a.0, a.1, b.0, b.1)
    }
}
