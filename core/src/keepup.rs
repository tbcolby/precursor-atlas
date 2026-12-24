//! Keeping up with someone on the way, by their steps.
//!
//! Steps say how far, never where. So one only moves along the way that was chosen, and
//! every corner that is confirmed puts it right and teaches how long a step is.

use alloc::format;
use alloc::string::String;

use crate::atlas::{Atlas, Page};
use crate::canvas::P;
use crate::format::{Mode, Road};
use crate::route::Route;
use crate::saved::Journey;
use crate::say;

/// Millimeters of a step until it is known better, and what it may be.
const STEP: u32 = 720;
const STEPS: core::ops::RangeInclusive<u32> = 350..=1_500;
/// So many between two corners teach something.
const ENOUGH: u32 = 80;

/// Since the last corner that is certain.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tally {
    /// There is one.
    pub sure: bool,
    pub steps: u32,
    /// Decimeters of the corners that were passed without a word since.
    pub passed: u32,
    /// They went back to a corner. It stays until they say they are there.
    pub hold: bool,
    /// Millimeters that don't make a decimeter yet.
    pub rest: u32,
    /// What was on the glass, to see whether anything changed.
    told: (u32, u32, P),
}

/// How long it is to the corner of a step, from the one before.
pub(crate) fn leg(r: &Route, step: u32) -> u32 { if step == 0 { 0 } else { r.steps.get(step as usize - 1).map_or(0, |s| s.length) } }

/// The point of the way `along` decimeters after the corner before `step`.
pub(crate) fn point(r: &Route, step: u32, along: u32) -> P {
    let end = &r.steps[(step as usize).min(r.steps.len() - 1)];
    let long = leg(r, step);
    if step == 0 || long == 0 {
        return end.at;
    }
    let line = &r.line[r.steps[step as usize - 1].mark as usize..=(end.mark as usize).min(r.line.len() - 1)];
    let far = |w: &[P]| crate::canvas::distance(w[0], w[1]);
    let all: i64 = line.windows(2).map(far).sum();
    let mut left = all * along.min(long) as i64 / long as i64;
    for w in line.windows(2) {
        let d = far(w);
        if left <= d {
            let on = |a: i32, b: i32| a + ((b - a) as i64 * left / d.max(1)) as i32;
            return (on(w[0].0, w[1].0), on(w[0].1, w[1].1));
        }
        left -= d;
    }
    end.at
}

impl Atlas {
    /// Whether steps mean anything now. Then somebody should count them.
    pub fn counts(&self) -> bool { self.count && self.sensor && self.under_way && self.trip.as_ref().is_some_and(|t| t.route.mode == Mode::Foot) }

    /// There is nothing here that feels a step.
    pub fn no_sensor(&mut self) { self.sensor = false; }

    /// Millimeters.
    pub(crate) fn step_length(&self) -> u32 { if self.stride == 0 { STEP } else { self.stride } }

    /// They took so many steps. True if there is something to draw.
    pub fn stepped(&mut self, steps: u32) -> bool {
        if !self.counts() || steps == 0 {
            return false;
        }
        let long = self.step_length();
        let Some(t) = &mut self.trip else { return false };
        let (r, j) = (&t.route, &mut t.journey);
        // Nobody walks a ferry to its port.
        if j.step > 0 && r.steps.get(j.step as usize - 1).is_some_and(|s| s.road == Road::Ferry) {
            return false;
        }
        let steps = steps.min(1_000);
        self.tally.steps += steps;
        let mm = self.tally.rest + steps * long;
        self.tally.rest = mm % 100;
        j.along = j.along.saturating_add(mm / 100);
        let last = r.steps.len() as u32 - 1;
        let before = j.step;
        loop {
            let leg = leg(r, j.step);
            // Steps are never quite as long as one thinks: wait a little for them to say so.
            if j.step == last || self.tally.hold {
                j.along = j.along.min(leg);
            } else if j.along > leg + (leg / 8).max(150) {
                j.along -= leg;
                j.step += 1;
                self.tally.passed += leg;
                continue;
            }
            break;
        }
        if j.step != before {
            self.word = "Your steps say you are past that corner. If not, Left goes back.".into();
        }
        self.moved()
    }

    /// Put the mark where one is by now. True if it shows.
    fn moved(&mut self) -> bool {
        let Some(t) = &self.trip else { return false };
        let j = &t.journey;
        let at = point(&t.route, j.step, j.along);
        let follow = self.here.is_some_and(|h| crate::canvas::distance(h, self.centre) < 4 << self.shift);
        self.here = Some(at);
        let on_map = matches!(self.open, Page::Map | Page::Route);
        let told = (j.step, leg(&t.route, j.step).saturating_sub(j.along) / 30, at);
        let old = self.tally.told;
        let far = crate::canvas::distance(old.2, at) >= 4 << self.shift;
        let new = if on_map { far } else { matches!(self.open, Page::Walk) && (told.0, told.1) != (old.0, old.1) };
        if new {
            self.tally.told = told;
            self.version += 1;
            if on_map && follow && matches!(self.open, Page::Map) {
                self.centre = at;
            }
        }
        new
    }

    /// Further along, or less far, because someone says so.
    pub(crate) fn nudge(&mut self, on: bool) {
        let by = if self.miles { 152 } else { 150 };
        let Some(t) = &mut self.trip else { return };
        let (r, j) = (&t.route, &mut t.journey);
        self.tally.hold = false;
        let last = r.steps.len() as u32 - 1;
        if on {
            let leg = leg(r, j.step);
            if j.along + by <= leg || j.step == last {
                j.along = (j.along + by).min(leg);
            } else {
                // Not over a corner in one go: one should see it.
                if j.along < leg {
                    j.along = leg;
                } else {
                    (j.step, j.along) = (j.step + 1, 0);
                    self.tally.passed += leg;
                }
            }
        } else if j.along > 0 {
            j.along = j.along.saturating_sub(by);
        } else if j.step > 0 {
            j.step -= 1;
            j.along = leg(r, j.step);
            self.tally.passed = self.tally.passed.saturating_sub(j.along);
        }
        self.under_way = true;
        self.moved();
        self.version += 1;
    }

    /// "I'm at the corner": the one of this step. What was walked since the last one that
    /// was certain says how long a step is.
    pub(crate) fn at_corner(&mut self) {
        let Some(t) = &self.trip else { return };
        let far = self.tally.passed + leg(&t.route, t.journey.step);
        if self.tally.sure && self.tally.steps >= ENOUGH {
            let long = (far as u64 * 100 / self.tally.steps as u64) as u32;
            if STEPS.contains(&long) {
                // The more steps, the more it is worth.
                let (old, n) = (self.step_length() as u64, self.tally.steps.min(400) as u64);
                self.stride = ((old * 100 + long as u64 * n) / (100 + n)) as u32;
            }
        }
        self.tally = Tally { sure: true, ..Tally::default() };
        self.under_way = true;
    }

    /// They chose a corner by hand: one they were moved past too early, or any other.
    /// It waits there until they say that they are at one.
    pub(crate) fn back_to_corner(&mut self) {
        let Some(t) = &mut self.trip else { return };
        let long = leg(&t.route, t.journey.step);
        t.journey.along = long;
        self.tally = match self.tally.passed.checked_sub(long) {
            // Their steps since the last certain one still count.
            Some(passed) if self.tally.sure => Tally { passed, hold: true, ..self.tally.clone() },
            _ => Tally { hold: true, ..Tally::default() },
        };
    }

    /// What it says at the corner's picture, and how much of the way there is done, in 1,000.
    pub(crate) fn how_far(&self, r: &Route, j: &Journey) -> (String, u32) {
        let long = leg(r, j.step);
        if long == 0 {
            return (String::new(), 0);
        }
        let left = long.saturating_sub(j.along);
        let done = ((long - left) as u64 * 1000 / long as u64) as u32;
        let text = if j.along == 0 && !self.counts() {
            format!("{} after the last corner", say::distance(long as u64, self.miles))
        } else if left < 100 {
            "It should be about here".into()
        } else {
            format!("{} to go", say::roughly(left as u64, self.miles))
        };
        (text, done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saved::Place;
    use precursor_appkit_core::keys::Key;

    /// On the page for walking, at the first corner of a long way across the town.
    fn off(mode: Mode) -> Atlas {
        let mut a = Atlas::new(320, 480, None);
        a.on_key(Key::Enter);
        a.mode = mode;
        let m = a.centre;
        a.go(Journey::between(Place { at: (m.0 - 2500, m.1 - 2500), name: "home".into() }, Place { at: (m.0 + 1500, m.1 - 800), name: "work".into() }), false);
        assert!(a.trip.as_ref().is_some_and(|t| t.route.steps.len() > 4 && t.route.length > 10_000), "{:?} {}", a.trip.as_ref().map(|t| (t.route.steps.len(), t.route.length)), a.word);
        a.on_key(Key::Enter);
        a
    }

    fn at(a: &Atlas) -> (u32, u32) { a.trip.as_ref().map_or((u32::MAX, 0), |t| (t.journey.step, t.journey.along)) }

    /// Decimeters from the start, as the app sees it.
    fn seen(a: &Atlas) -> i64 {
        let t = a.trip.as_ref().unwrap();
        (0..t.journey.step).map(|s| leg(&t.route, s) as i64).sum::<i64>() + t.journey.along as i64
    }

    /// Someone whose steps are `mm` long goes all the way and says so at every `tell`th
    /// corner. The largest error in parts of a hundred of what they walked since, leaving out
    /// the 30 m that it waits at a corner.
    fn walk(a: &mut Atlas, mm: u64, tell: usize) -> i64 {
        let r = a.trip.as_ref().unwrap().route.clone();
        let mut corners = alloc::vec![0u64];
        for s in &r.steps {
            corners.push(corners[corners.len() - 1] + s.length as u64);
        }
        a.on_key(Key::Enter);
        let (mut steps, mut worst, mut said, mut next) = (0u64, 0, 0, 1);
        while (steps * mm / 100) < r.length as u64 {
            a.stepped(2);
            steps += 2;
            let true_at = steps * mm / 100;
            while next < r.steps.len() - 1 && corners[next] <= true_at {
                if next % tell == 0 {
                    // They look at the glass first: is it that corner?
                    for _ in 0..40 {
                        match (at(a).0 as usize).cmp(&next) {
                            core::cmp::Ordering::Less => drop(a.on_key(Key::Up)),
                            core::cmp::Ordering::Greater => drop(a.on_key(Key::Left)),
                            _ => break,
                        }
                    }
                    a.on_key(Key::Enter);
                    said = true_at as i64;
                }
                next += 1;
            }
            let off = (seen(a) - true_at as i64).abs() - 300;
            worst = worst.max(off * 100 / (true_at as i64 - said).max(100));
        }
        worst
    }

    #[test]
    fn steps_lead_along_the_way() {
        for mm in [550, 640, 720, 850, 950] {
            for tell in [1, 2, 3] {
                let mut a = off(Mode::Foot);
                let worst = walk(&mut a, mm, tell);
                assert!(worst <= 100 * (mm as i64 - 720).abs() / mm as i64 + 3, "{mm} mm, every {tell}: {worst}% off");
                let long = a.step_length() as i64;
                assert!((long - mm as i64).abs() * 100 < mm as i64 * 14, "{mm} mm, every {tell}: it thinks {long}");
                // It never says that one has arrived. That is for them to say.
                assert!(a.trip.is_some());
                let r = &a.trip.as_ref().unwrap().route;
                assert!(crate::canvas::distance(a.here.unwrap(), r.line[r.line.len() - 1]) < 200);
            }
        }
    }

    #[test]
    fn it_moves_on_by_itself_and_can_be_told_off() {
        let mut a = off(Mode::Foot);
        a.on_key(Key::Enter);
        let long = leg(&a.trip.as_ref().unwrap().route, 1);
        a.stepped(long * 100 / 720);
        assert_eq!(at(&a).0, 1, "at the corner it waits");
        while at(&a).0 == 1 {
            a.stepped(3);
        }
        assert!(a.word.contains("Left"));
        // Not yet! It stays at that corner, however many steps there are, until they say so.
        a.on_key(Key::Left);
        assert_eq!(at(&a), (1, long));
        a.stepped(900);
        assert_eq!(at(&a), (1, long));
        assert_eq!(a.stride, 0);
        a.on_key(Key::Enter);
        assert_eq!(at(&a), (2, 0));
        a.stepped(10);
        assert_eq!(at(&a), (2, 72));
        assert_eq!(a.here, Some(point(&a.trip.as_ref().unwrap().route, 2, 72)));
        // By hand there and back again.
        let was = seen(&a);
        for _ in 0..30 {
            a.on_key(Key::Up);
        }
        assert!(seen(&a) > was + 1500);
        for _ in 0..90 {
            a.on_key(Key::Down);
        }
        assert_eq!(seen(&a), 0);
    }

    #[test]
    fn when_steps_mean_nothing() {
        for mode in [Mode::Bike, Mode::Car] {
            let mut a = off(mode);
            a.on_key(Key::Enter);
            assert!(!a.counts() && !a.stepped(50));
        }
        let mut a = off(Mode::Foot);
        assert!(a.counts());
        a.count = false;
        assert!(!a.counts());
        a.count = true;
        a.no_sensor();
        assert!(!a.counts() && !a.stepped(5));
        a.sensor = true;
        // On the map it goes on, and when the way is gone it ends.
        a.on_key(Key::Backspace);
        a.on_key(Key::Backspace);
        assert!(a.counts());
        a.on_key(Key::F(3));
        a.on_key(Key::Char('c'));
        assert!(!a.counts());
    }

    #[test]
    fn it_is_kept() {
        let mut a = off(Mode::Foot);
        a.on_key(Key::Enter);
        a.stride = 650;
        a.stepped(20);
        let s = a.to_saved();
        let mut b = Atlas::new(320, 480, None);
        b.load(s).unwrap();
        assert_eq!((at(&b), b.stride, b.here), (at(&a), 650, a.here));
        // One from nowhere is no use.
        let mut s = a.to_saved();
        (s.stride, s.journey.as_mut().unwrap().along) = (9, u32::MAX);
        b.load(s).unwrap();
        assert_eq!((at(&b).1, b.stride), (leg(&b.trip.as_ref().unwrap().route, 1), 0));
        b.on_key(Key::F(3));
        b.on_key(Key::Enter);
        b.stepped(u32::MAX);
        b.stepped(u32::MAX);
        b.draw(|_, _| {});
    }
}
