//! The scenery the prince cannot walk through: rocks, trunks, bushes,
//! volcanoes and the other things that stand up from the ground.
//!
//! Seen from above each is round. Its radius shrinks with height (a column
//! keeps it, a cone narrows to its top, a dome curves in), so the prince
//! slides round it at its foot and comes closer when he jumps. Things lower
//! than a step are walked over; rocks and some low props are firm enough on
//! top to stand on once he has jumped up.

use crate::math::{any_perp, V3};

/// Half the prince's width, as far as the scenery is concerned.
pub const BODY: f32 = 0.13;
/// The highest step he takes without jumping.
pub const STEP: f32 = 0.1;
/// Lower than this a solid is no obstacle to a jump.
pub const HOP: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Column,
    /// Narrowing to this radius at the top.
    Cone(f32),
    Dome,
}

#[derive(Clone, Copy, Debug)]
pub struct Solid {
    /// Its axis, as a direction from the planet's centre.
    pub n: V3,
    /// The distance from the centre to its foot.
    pub base: f32,
    /// Its radius at the foot and its height above it.
    pub r: f32,
    pub h: f32,
    pub shape: Shape,
    /// Whether its top can be stood on.
    pub stand: bool,
}

impl Solid {
    pub fn new(n: V3, base: f32, r: f32, h: f32, shape: Shape, stand: bool) -> Solid {
        Solid { n: n.norm(), base, r, h, shape, stand }
    }

    /// Its radius `y` above its foot, or None at its top and above.
    pub fn width(&self, y: f32) -> Option<f32> {
        if y >= self.h {
            return None;
        }
        let y = y.max(0.0);
        Some(match self.shape {
            Shape::Column => self.r,
            Shape::Cone(top) => self.r + (top - self.r) * y / self.h,
            Shape::Dome => self.r * (1.0 - (y / self.h).powi(2)).sqrt(),
        })
    }

    /// How high its top stands `d` from its axis, where it can be stood on.
    pub fn rise(&self, d: f32) -> Option<f32> {
        if !self.stand || d >= self.r {
            return None;
        }
        Some(match self.shape {
            Shape::Column => self.h,
            Shape::Cone(top) if d <= top => self.h,
            Shape::Cone(top) => self.h * (self.r - d) / (self.r - top),
            Shape::Dome => self.h * (1.0 - (d / self.r).powi(2)).sqrt(),
        })
    }

    /// How far `n` lies from its axis, in world units, and the way out.
    fn offset(&self, n: V3) -> (f32, V3) {
        let side = (n - self.n).flatten(self.n);
        let d = side.len();
        let out = if d > 1e-6 { side * (1.0 / d) } else { any_perp(self.n) };
        (d * self.base, out)
    }

    /// `n` moved `d` from its axis (as `offset` measures it), keeping the
    /// side it is on.
    fn at(&self, out: V3, d: f32) -> V3 {
        let a = (d / self.base).min(1.0).asin();
        (self.n * a.cos() + out * a.sin()).norm()
    }

    /// Whether it is far beyond `reach` of `n`, cheaply.
    fn beyond(&self, n: V3, reach: f32) -> bool {
        (n - self.n).len() * self.base > self.r + reach
    }
}

/// The height, from the planet's centre, of what stands at `n` to be stood
/// on: the ground or the top of a solid.
pub fn support(solids: &[Solid], n: V3, ground: f32) -> f32 {
    let mut top = ground;
    for s in solids.iter().filter(|s| s.stand && !s.beyond(n, 0.0)) {
        if let Some(h) = s.rise(s.offset(n).0) {
            top = top.max(s.base + h);
        }
    }
    top
}

/// Moves something `body` wide at `n`, its feet `feet` from the centre,
/// out of every solid it would be inside; the new direction and the way out
/// of the last solid it touched.
pub fn push_out(solids: &[Solid], mut n: V3, feet: f32, body: f32) -> (V3, Option<V3>) {
    let mut hit = None;
    // A second pass settles corners between two solids.
    for _ in 0..2 {
        for s in solids {
            if s.beyond(n, body) {
                continue;
            }
            let Some(w) = s.width(feet + STEP - s.base) else { continue };
            let (d, out) = s.offset(n);
            if d < w + body {
                n = s.at(out, w + body);
                hit = Some(out);
            }
        }
    }
    (n, hit)
}

/// Bends `wish`, a way to walk from `n` with the feet `feet` from the
/// centre, round the first solid in its way within `reach`; and whether that
/// solid is close and low enough to jump over instead.
pub fn steer(solids: &[Solid], n: V3, feet: f32, wish: V3, reach: f32) -> (V3, bool) {
    let len = wish.flatten(n).len();
    if len < 1e-4 {
        return (wish, false);
    }
    let fwd = wish.flatten(n) * (1.0 / len);
    let side = n.cross(fwd);
    let mut first: Option<(f32, V3, f32, &Solid)> = None;
    for s in solids {
        if s.beyond(n, reach + BODY) {
            continue;
        }
        let Some(w) = s.width(feet + STEP - s.base) else { continue };
        let clear = w + BODY + 0.06;
        let to = (s.n - n).flatten(n) * s.base;
        let along = to.dot(fwd);
        if along < 0.0 || along - clear > reach || to.dot(side).abs() >= clear {
            continue;
        }
        if first.is_none_or(|f| along < f.0) {
            first = Some((along, to, clear, s));
        }
    }
    let Some((_, to, clear, s)) = first else { return (wish, false) };
    // Past it on the side away from its axis, along a tangent to a circle
    // `clear` round it, or straight out to that side when already that close.
    let lat = to.dot(side);
    let away = if lat > 0.0 { -side } else { side };
    let dist = to.len();
    let dir = if dist > clear {
        let a = (clear / dist).asin();
        let toward = to * (1.0 / dist);
        toward * a.cos() + away * a.sin()
    } else {
        away
    };
    let hop = s.h - (feet - s.base) < HOP && dist < clear + 0.25;
    (dir.norm() * len, hop)
}

/// Whether `n` lies outside every solid's foot, shrunk by `inset` (grass
/// and flowers may tuck in under an edge).
pub fn outside(solids: &[Solid], n: V3, inset: f32) -> bool {
    solids.iter().all(|s| s.beyond(n, -inset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::v3;

    const R: f32 = 18.0;

    /// A direction `d` world units from the pole towards +X.
    fn at(d: f32) -> V3 {
        V3::Y.rotate(v3(0.0, 0.0, -1.0), d / R).norm()
    }

    fn rock() -> Solid {
        Solid::new(V3::Y, R, 0.5, 0.3, Shape::Dome, true)
    }

    fn dist(a: V3, b: V3) -> f32 {
        (a - b).len() * R
    }

    #[test]
    fn walking_into_a_rock_stops_at_its_foot() {
        let rocks = [rock()];
        let (n, hit) = push_out(&rocks, at(0.3), R, BODY);
        let d = dist(n, V3::Y);
        let foot = rocks[0].width(STEP).unwrap() + BODY;
        assert!((d - foot).abs() < 1e-3, "pushed out to {d}, its foot is {foot} out");
        assert!(hit.is_some_and(|out| out.dot(v3(1.0, 0.0, 0.0)) > 0.99), "{hit:?}");
        let (clear, none) = push_out(&rocks, at(0.8), R, BODY);
        assert!(dist(clear, at(0.8)) < 1e-4 && none.is_none(), "beyond it nothing moves");
    }

    #[test]
    fn low_things_are_stepped_over_and_tall_ones_jumped_onto() {
        let pebble = [Solid::new(V3::Y, R, 0.12, 0.06, Shape::Dome, true)];
        assert!(push_out(&pebble, at(0.05), R, BODY).1.is_none(), "a pebble is walked over");
        let rocks = [rock()];
        // In the air above most of its height, he comes down on top of it.
        assert!(push_out(&rocks, at(0.2), R + 0.25, BODY).1.is_none());
        let top = support(&rocks, at(0.2), R);
        assert!((top - (R + 0.3 * (1.0f32 - 0.16).sqrt())).abs() < 1e-3, "stands on its top at {top}");
        assert_eq!(support(&rocks, at(0.7), R), R, "beside it, the ground");
        // Standing on its top does not push him off.
        assert!(push_out(&rocks, at(0.1), top, BODY).1.is_none());
    }

    #[test]
    fn only_firm_tops_hold_him_up() {
        let trunk = [Solid::new(V3::Y, R, 0.1, 9.0, Shape::Column, false)];
        assert_eq!(support(&trunk, V3::Y, R), R);
        let volcano = Solid::new(V3::Y, R, 0.6, 0.6, Shape::Cone(0.25), false);
        assert!((volcano.width(0.3).unwrap() - 0.425).abs() < 1e-5, "a cone narrows halfway up");
        assert!(volcano.width(0.6).is_none());
    }

    #[test]
    fn steering_passes_a_trunk_on_the_side_away_from_it() {
        let trunk = [Solid::new(at(1.0), R, 0.1, 9.0, Shape::Column, false)];
        let east = v3(1.0, 0.0, 0.0);
        // A little to the left of the trunk, heading straight for it.
        let from = V3::Y.rotate(east, 0.05 / R).norm();
        let (dir, hop) = steer(&trunk, from, R, east, 2.0);
        assert!(!hop, "a trunk is no hop");
        let left = from.cross(east).norm();
        assert!(dir.dot(left) * left.dot(at(1.0) - from) < 0.0, "it turns away from the trunk: {dir:?}");
        assert!((dir.len() - 1.0).abs() < 1e-4, "at the same pace");
        // A wish that clears it is left alone.
        let north = v3(0.0, 0.0, 1.0);
        assert_eq!(steer(&trunk, V3::Y, R, north, 2.0).0, north);
    }

    #[test]
    fn a_low_fence_ahead_is_hopped() {
        let rail = [Solid::new(at(0.4), R, 0.05, 0.24, Shape::Column, false)];
        assert!(steer(&rail, V3::Y, R, v3(1.0, 0.0, 0.0), 1.0).1);
    }

    #[test]
    fn grass_keeps_out_of_a_rock_but_not_from_under_its_edge() {
        let rocks = [rock()];
        assert!(!outside(&rocks, at(0.2), 0.05));
        assert!(outside(&rocks, at(0.47), 0.05));
        assert!(outside(&rocks, at(2.0), 0.05));
    }
}
