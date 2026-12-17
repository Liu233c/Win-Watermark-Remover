use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub enum Curve {
    FluentEaseOut,
    Linear,
}

pub fn eval_curve(t: f32, curve: Curve) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    let (x1, y1, x2, y2) = match curve {
        Curve::Linear => return t,
        Curve::FluentEaseOut => (0.1, 0.9, 0.2, 1.0),
    };
    solve_cubic_bezier(t, x1, y1, x2, y2)
}

fn cubic(a: f32, b: f32, t: f32) -> f32 {
    let u = 1.0 - t;
    3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
}

fn solve_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..14 {
        let mid = 0.5 * (lo + hi);
        if cubic(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic(y1, y2, 0.5 * (lo + hi))
}

#[derive(Clone, Copy, Debug)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    pub start: Instant,
    pub delay_ms: u64,
    pub duration_ms: u64,
    pub curve: Curve,
}

impl Tween {
    pub fn settled(val: f32) -> Self {
        Self {
            from: val,
            to: val,
            start: Instant::now(),
            delay_ms: 0,
            duration_ms: 0,
            curve: Curve::Linear,
        }
    }

    pub fn new(from: f32, to: f32, delay_ms: u64, duration_ms: u64, curve: Curve) -> Self {
        Self {
            from,
            to,
            start: Instant::now(),
            delay_ms,
            duration_ms,
            curve,
        }
    }

    pub fn value(&self, now: Instant) -> f32 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        if elapsed <= self.delay_ms as f32 {
            return self.from;
        }
        let prog = ((elapsed - self.delay_ms as f32) / self.duration_ms as f32).clamp(0.0, 1.0);
        let eased = eval_curve(prog, self.curve);
        self.from + (self.to - self.from) * eased
    }

    pub fn is_active(&self, now: Instant) -> bool {
        if self.duration_ms == 0 || (self.from - self.to).abs() < 1e-4 {
            return false;
        }
        let total = Duration::from_millis(self.delay_ms + self.duration_ms);
        now.saturating_duration_since(self.start) < total
    }
}

/// WinUI 3 staggered vertical entrance (52px upward slide 360ms + opacity 220ms, 50ms stagger)
pub fn stagger_entrance(now: Instant, start: Instant, step: usize) -> (f32, f32) {
    let delay = (step.min(8) as f32) * 0.050;
    let elapsed = now.saturating_duration_since(start).as_secs_f32() - delay;
    if elapsed <= 0.0 {
        return (52.0, 0.0);
    }
    let tp = (elapsed / 0.36).clamp(0.0, 1.0);
    let op = (elapsed / 0.22).clamp(0.0, 1.0);
    let dy = 52.0 * (1.0 - eval_curve(tp, Curve::FluentEaseOut));
    let alpha = eval_curve(op, Curve::FluentEaseOut);
    (dy, alpha)
}

pub fn is_stagger_active(now: Instant, start: Instant) -> bool {
    now.saturating_duration_since(start) < Duration::from_millis(780)
}
