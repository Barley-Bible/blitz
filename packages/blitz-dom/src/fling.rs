//! Touch panning: where the page should be at each frame while the finger
//! moves ([`Track`]), the release velocity of a pan, and the curve a fling
//! follows afterwards.
//!
//! The curve matches Android's native scrolling (`OverScroller`, which
//! Chromium on Android also uses): the distance and duration grow with the
//! release velocity on a physical friction model, and the scroll glides to a
//! stop at zero speed along a spline rather than decaying exponentially and
//! halting at a threshold. Lengths here are CSS pixels and times are
//! milliseconds; the physics is worked in device pixels using the display
//! scale, as Android works it in pixels using the display density.

/// Android's `ViewConfiguration` limits, in density-independent (CSS) pixels
/// per second: slower releases don't fling, faster ones are capped.
const MIN_FLING_VELOCITY: f64 = 50.0;
const MAX_FLING_VELOCITY: f64 = 8000.0;

/// Only movement within this window before the release counts towards its
/// velocity, and a pointer that hasn't moved for `STOPPED_MS` before the
/// release is taken to have stopped (no fling).
const VELOCITY_WINDOW_MS: f64 = 100.0;
const STOPPED_MS: f64 = 40.0;

/// Android's default scroll friction and the deceleration it is derived with.
const FRICTION: f64 = 0.015;
const GRAVITY: f64 = 9.80665; // m/s^2
const INCHES_PER_METER: f64 = 39.37;
const INFLEXION: f64 = 0.35;
/// ln(0.78) / ln(0.9)
fn deceleration_rate() -> f64 {
    0.78f64.ln() / 0.9f64.ln()
}

/// The current time in milliseconds (wall clock, as Blitz's scroll animations use).
pub(crate) fn now_ms() -> f64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// A pan's movement since the previous sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sample {
    /// Milliseconds (any fixed origin).
    pub(crate) time: f64,
    pub(crate) dx: f64,
    pub(crate) dy: f64,
}

/// The pan's velocity at `now_ms` (CSS px per ms): a least-squares line
/// through the pointer's positions in the last [`VELOCITY_WINDOW_MS`].
/// `None` if the pointer had stopped or there is too little to go on.
pub(crate) fn release_velocity(samples: &[Sample], now_ms: f64) -> Option<(f64, f64)> {
    let last = samples.last()?;
    if now_ms - last.time > STOPPED_MS {
        return None;
    }
    // positions relative to the first sample in the window
    let start = samples.partition_point(|s| last.time - s.time > VELOCITY_WINDOW_MS);
    let window = &samples[start..];
    if window.len() < 2 {
        return None;
    }
    let (mut x, mut y) = (0.0, 0.0);
    let points: Vec<(f64, f64, f64)> = window
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if i > 0 {
                x += s.dx;
                y += s.dy;
            }
            (s.time, x, y)
        })
        .collect();
    let n = points.len() as f64;
    let mean_t = points.iter().map(|p| p.0).sum::<f64>() / n;
    let var_t: f64 = points.iter().map(|p| (p.0 - mean_t).powi(2)).sum();
    // events handled together carry (nearly) the same time: no basis for a slope
    if var_t < 1.0 {
        return None;
    }
    let slope = |pos: fn(&(f64, f64, f64)) -> f64| {
        let mean = points.iter().map(pos).sum::<f64>() / n;
        points
            .iter()
            .map(|p| (p.0 - mean_t) * (pos(p) - mean))
            .sum::<f64>()
            / var_t
    };
    Some((slope(|p| p.1), slope(|p| p.2)))
}

/// How far behind the frame time a pan is drawn, so that the finger's
/// position can be interpolated between two touch samples rather than taken
/// from whichever one happened to arrive last (as Android resamples touch
/// input; its default is 5 ms).
const RESAMPLE_LATENCY_MS: f64 = 5.0;
/// Past the newest sample, the position is predicted from the last two for at
/// most half their interval and at most this long, and only if they are this
/// far apart (Android's limits).
const MAX_PREDICTION_MS: f64 = 8.0;
const MIN_PREDICTION_INTERVAL_MS: f64 = 2.0;
/// Frames keep coming this long after the last touch sample, so a pan's
/// motion is drawn at every frame and not only when touch events arrive.
const PAN_FRAMES_AFTER_MS: f64 = 50.0;

/// A pan's path: the finger's total movement (CSS px, on the axes the pan may
/// move) over time, and how much of it the scroll has followed so far.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Track {
    /// (time ms, x, y), oldest first; only the recent ones are kept.
    points: std::collections::VecDeque<(f64, f64, f64)>,
    /// The movement the scroll offset reflects.
    pub(crate) applied: (f64, f64),
}

impl Track {
    pub(crate) fn new(time: f64) -> Track {
        Track {
            points: [(time, 0.0, 0.0)].into(),
            applied: (0.0, 0.0),
        }
    }

    /// The finger has moved by (dx, dy) since the last sample.
    pub(crate) fn push(&mut self, time: f64, dx: f64, dy: f64) {
        let (_, x, y) = self.points.back().copied().unwrap_or((time, 0.0, 0.0));
        self.points.push_back((time, x + dx, y + dy));
        while self.points.len() > 2 && time - self.points[1].0 > 100.0 {
            self.points.pop_front();
        }
    }

    /// The newest position.
    pub(crate) fn latest(&self) -> (f64, f64) {
        self.points.back().map_or((0.0, 0.0), |p| (p.1, p.2))
    }

    /// Where the finger was at `now` minus the resampling latency.
    pub(crate) fn resampled(&self, now: f64) -> (f64, f64) {
        let t = now - RESAMPLE_LATENCY_MS;
        let n = self.points.len();
        let Some(&(t1, x1, y1)) = self.points.back() else {
            return (0.0, 0.0);
        };
        if t >= t1 {
            // after the newest sample: predict a little, if the motion is known
            if n < 2 {
                return (x1, y1);
            }
            let (t0, x0, y0) = self.points[n - 2];
            let interval = t1 - t0;
            if interval < MIN_PREDICTION_INTERVAL_MS {
                return (x1, y1);
            }
            let ahead = (t - t1).min(interval / 2.0).min(MAX_PREDICTION_MS);
            let f = ahead / interval;
            return (x1 + (x1 - x0) * f, y1 + (y1 - y0) * f);
        }
        // between two samples: interpolate (before the oldest: the oldest)
        let i = self.points.partition_point(|p| p.0 <= t);
        if i == 0 {
            let p = self.points[0];
            return (p.1, p.2);
        }
        let (a, b) = (self.points[i - 1], self.points[i]);
        let f = if b.0 > a.0 {
            (t - a.0) / (b.0 - a.0)
        } else {
            1.0
        };
        (a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f)
    }

    /// Whether frames should keep coming: the finger moved recently, or the
    /// scroll hasn't caught up with it yet.
    pub(crate) fn needs_frames(&self, now: f64) -> bool {
        self.points
            .back()
            .is_some_and(|p| now - p.0 < PAN_FRAMES_AFTER_MS)
            || self.applied != self.latest()
    }
}

/// A fling in progress.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fling {
    /// When it started (ms, same origin as the times passed to [`Fling::offset_at`]).
    pub(crate) start: f64,
    pub(crate) duration: f64,
    /// The whole distance it travels (CSS px).
    pub(crate) distance_x: f64,
    pub(crate) distance_y: f64,
    /// How far of the distance has been scrolled so far (0..=1).
    pub(crate) done: f64,
}

impl Fling {
    /// A fling for a release velocity (CSS px per ms) on a display with the
    /// given scale (device pixels per CSS pixel). `None` if too slow to fling.
    pub(crate) fn new(start: f64, vx: f64, vy: f64, scale: f64) -> Option<Fling> {
        let speed = vx.hypot(vy) * 1000.0; // CSS px/s
        if !speed.is_finite() || speed < MIN_FLING_VELOCITY {
            return None;
        }
        let capped = speed.min(MAX_FLING_VELOCITY);
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let (distance, duration) = spline_distance_and_duration(capped * scale, scale);
        let distance = distance / scale; // device px -> CSS px
        Some(Fling {
            start,
            duration,
            distance_x: distance * vx * 1000.0 / speed,
            distance_y: distance * vy * 1000.0 / speed,
            done: 0.0,
        })
    }

    /// The fraction of the distance covered `now`, and whether the fling is over.
    pub(crate) fn progress_at(&self, now: f64) -> (f64, bool) {
        if self.duration <= 0.0 {
            return (1.0, true);
        }
        let t = (now - self.start) / self.duration;
        if t >= 1.0 {
            (1.0, true)
        } else {
            (spline_position(t.max(0.0)), false)
        }
    }
}

/// Distance (device px) and duration (ms) of a fling at `velocity` device px/s.
fn spline_distance_and_duration(velocity: f64, scale: f64) -> (f64, f64) {
    let ppi = 160.0 * scale;
    let physical_coeff = GRAVITY * INCHES_PER_METER * ppi * 0.84;
    let rate = deceleration_rate();
    let l = (INFLEXION * velocity / (FRICTION * physical_coeff)).ln();
    let distance = FRICTION * physical_coeff * (rate / (rate - 1.0) * l).exp();
    let duration = 1000.0 * (l / (rate - 1.0)).exp();
    (distance, duration)
}

/// The fraction of a fling's distance covered at time fraction `t` (0..=1):
/// a cubic Bézier in time (control points 0, 0.175, 0.35, 1) against one in
/// distance (0, 0.5, 1, 1), as Android's scroller tabulates it.
fn spline_position(t: f64) -> f64 {
    const P1: f64 = 0.5 * INFLEXION; // start tension 0.5
    const P2: f64 = 1.0 - (1.0 - INFLEXION); // end tension 1.0
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let time = |x: f64| 3.0 * x * (1.0 - x) * ((1.0 - x) * P1 + x * P2) + x * x * x;
    // time(x) increases with x: bisect for time(x) = t
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if time(mid) < t { lo = mid } else { hi = mid }
    }
    let x = (lo + hi) / 2.0;
    3.0 * x * (1.0 - x) * ((1.0 - x) * 0.5 + x) + x * x * x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_and_duration_match_android() {
        // Android's OverScroller on a 420 dpi screen (density 2.625)
        let (d, t) = spline_distance_and_duration(3000.0, 2.625);
        assert!((d - 643.0).abs() < 2.0, "{d}");
        assert!((t - 612.0).abs() < 2.0, "{t}");
        let (d, t) = spline_distance_and_duration(10000.0, 2.625);
        assert!((d - 5202.0).abs() < 10.0, "{d}");
        assert!((t - 1490.0).abs() < 5.0, "{t}");
    }

    #[test]
    fn the_curve_starts_at_the_release_velocity_and_glides_to_a_stop() {
        assert_eq!(spline_position(0.0), 0.0);
        assert!((spline_position(1.0) - 1.0).abs() < 1e-9);
        let mut last = 0.0;
        for i in 1..=100 {
            let p = spline_position(i as f64 / 100.0);
            assert!(p > last, "monotonic");
            last = p;
        }
        // speed at the end ~0, at the start = the release velocity
        let h = 1e-4;
        let end = (spline_position(1.0) - spline_position(1.0 - h)) / h;
        assert!(end < 0.01, "{end}");
        let f = Fling::new(0.0, 0.0, 3000.0 / 2.625 / 1000.0, 2.625).unwrap();
        let start = f.distance_y * spline_position(h) / (f.duration * h); // CSS px per ms
        assert!(
            (start * 2.625 * 1000.0 - 3000.0).abs() < 30.0,
            "{}",
            start * 2625.0
        );
    }

    #[test]
    fn flings_keep_the_release_direction_and_respect_the_limits() {
        let f = Fling::new(0.0, -0.6, 0.8, 1.0).unwrap();
        assert!(f.distance_x < 0.0 && f.distance_y > 0.0);
        assert!((f.distance_x / f.distance_y + 0.75).abs() < 1e-9);
        assert!(Fling::new(0.0, 0.0, 0.04, 1.0).is_none(), "below 50 px/s");
        let fast = Fling::new(0.0, 0.0, 100.0, 1.0).unwrap();
        let capped = Fling::new(0.0, 0.0, 8.0, 1.0).unwrap();
        assert_eq!(fast.distance_y, capped.distance_y);
    }

    #[test]
    fn a_track_is_resampled_between_touch_samples() {
        let mut t = Track::new(0.0);
        // moves of 10 px arriving unevenly: at 8, 9 and 24 ms
        t.push(8.0, 0.0, 10.0);
        t.push(9.0, 0.0, 10.0);
        t.push(24.0, 0.0, 10.0);
        // frames at 16 and 32 ms see the finger 5 ms earlier, interpolated
        let (_, y) = t.resampled(16.0); // 11 ms: between 9 ms (20) and 24 ms (30)
        assert!((y - (20.0 + 10.0 * 2.0 / 15.0)).abs() < 1e-9, "{y}");
        // past the newest sample: predicted at most half the last interval (7.5 ms)
        let (_, y) = t.resampled(40.0);
        assert!((y - 35.0).abs() < 1e-9, "{y}");
        // before the first sample: where the pan started
        assert_eq!(t.resampled(2.0), (0.0, 0.0));
        assert!(t.needs_frames(40.0));
        t.applied = t.latest();
        assert!(!t.needs_frames(100.0));
    }

    #[test]
    fn release_velocity_fits_the_recent_movement() {
        // 2 px per 8 ms, steadily
        let samples: Vec<Sample> = (0..20)
            .map(|i| Sample {
                time: i as f64 * 8.0,
                dx: 0.0,
                dy: 2.0,
            })
            .collect();
        let (vx, vy) = release_velocity(&samples, 152.0 + 4.0).unwrap();
        assert!(vx.abs() < 1e-9 && (vy - 0.25).abs() < 1e-9, "{vy}");
        // a pause before lifting: no fling
        assert!(release_velocity(&samples, 152.0 + 41.0).is_none());
        // a single sample, or samples all handled at once: no basis
        assert!(release_velocity(&samples[..1], 0.0).is_none());
        let burst: Vec<Sample> = (0..5)
            .map(|i| Sample {
                time: 100.0 + i as f64 * 0.01,
                dx: 0.0,
                dy: 9.0,
            })
            .collect();
        assert!(release_velocity(&burst, 100.1).is_none());
    }
}
