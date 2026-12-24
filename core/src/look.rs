//! Four ways to draw the same map.

use crate::format::Road;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Look {
    /// Ruled water, hatched towns, solid houses.
    #[default]
    Engraved,
    /// Few lines, and thick ones.
    Bold,
    /// The other way round, and little of it: white on black.
    Night,
    /// Paths, tops with their height, springs.
    Hiking,
}

/// Width of a road in dots, by zoom (rows, a dot is half a metre in the first)
/// and by class. 0 is not drawn.
type Widths = [[i32; 5]; 10];

/// From 4 on a road is white with a rim.
const ENGRAVED: Widths = [
    [29, 23, 21, 19, 11],
    [21, 17, 15, 13, 7],
    [13, 11, 9, 7, 4],
    [9, 7, 6, 4, 1],
    [7, 5, 4, 1, 1],
    [6, 5, 1, 1, 1],
    [5, 3, 1, 1, 0],
    [4, 2, 1, 0, 0],
    [3, 2, 1, 0, 0],
    [3, 1, 0, 0, 0],
];

/// Solid all of them.
const BOLD: Widths = [
    [25, 21, 19, 17, 9],
    [19, 15, 14, 12, 6],
    [13, 11, 9, 7, 4],
    [9, 7, 6, 4, 2],
    [7, 5, 4, 2, 1],
    [6, 5, 3, 1, 0],
    [5, 4, 2, 0, 0],
    [5, 3, 2, 0, 0],
    [4, 3, 1, 0, 0],
    [3, 2, 0, 0, 0],
];

/// Solid too, but every dot of it is light in somebody's eyes.
const NIGHT: Widths = [
    [11, 8, 6, 4, 2],
    [9, 7, 5, 3, 2],
    [7, 5, 4, 2, 1],
    [6, 4, 3, 2, 1],
    [5, 3, 2, 1, 1],
    [4, 3, 2, 1, 0],
    [3, 2, 1, 0, 0],
    [3, 2, 1, 0, 0],
    [2, 1, 1, 0, 0],
    [2, 1, 0, 0, 0],
];

/// Streets stand back behind the paths.
const HIKING: Widths = [
    [25, 21, 17, 13, 9],
    [17, 13, 11, 9, 5],
    [11, 9, 7, 5, 1],
    [7, 6, 5, 1, 1],
    [6, 5, 1, 1, 1],
    [5, 4, 1, 1, 0],
    [5, 3, 1, 1, 0],
    [4, 2, 1, 0, 0],
    [3, 2, 1, 0, 0],
    [3, 1, 0, 0, 0],
];

impl Look {
    pub const ALL: [Look; 4] = [Look::Engraved, Look::Bold, Look::Night, Look::Hiking];

    /// One that isn't known is the usual one.
    pub fn from(n: u8) -> Self { Self::ALL.get(n as usize).copied().unwrap_or_default() }

    pub fn name(self) -> &'static str { ["Engraved", "Bold", "Night", "Hiking"][self as usize] }

    pub fn about(self) -> &'static str { ["The usual one, for a calm look around", "Thick black streets, for bright sun", "White on black, for tired eyes", "Paths, tops with their height, water to drink"][self as usize] }

    pub fn road(self, road: Road, shift: u8) -> i32 {
        let all = match self {
            Look::Engraved => &ENGRAVED,
            Look::Bold => &BOLD,
            Look::Night => &NIGHT,
            Look::Hiking => &HIKING,
        };
        all[(shift as usize).min(9)].get(road as usize).copied().unwrap_or(1)
    }

    /// Streets are lines, not white ribbons with a rim.
    pub fn solid(self) -> bool { matches!(self, Look::Bold | Look::Night) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lesser_road_is_never_wider() {
        for l in Look::ALL {
            assert_eq!(Look::from(l as u8), l);
            for s in 0..12 {
                let w: alloc::vec::Vec<i32> = (0..5).map(|r| l.road(Road::from(r), s)).collect();
                assert!(w.windows(2).all(|w| w[0] >= w[1]) && w.iter().zip((0..5).map(|r| l.road(Road::from(r), s + 1))).all(|(a, b)| *a >= b), "{l:?} {s}");
            }
        }
        assert_eq!(Look::from(200), Look::Engraved);
    }
}
