/// Motion primitives: cubic-bezier(0.22, 1, 0.36, 1) easing and critically damped follow spring.

/// Exact unslop easing curve: cubic-bezier(0.22, 1.0, 0.36, 1.0)
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    // Solve B_x(u) = t using Newton-Raphson then bisect fallback
    let x1 = 0.22_f64;
    let x2 = 0.36_f64;
    let y1 = 1.0_f64;
    let y2 = 1.0_f64;

    let mut u = t;
    for _ in 0..8 {
        let inv = 1.0 - u;
        let bx = 3.0 * inv * inv * u * x1 + 3.0 * inv * u * u * x2 + u * u * u;
        let dbx = 3.0 * inv * inv * x1
            + 6.0 * inv * u * (x2 - x1)
            + 3.0 * u * u * (1.0 - x2);
        let err = bx - t;
        if err.abs() < 1e-6 || dbx.abs() < 1e-7 {
            break;
        }
        u = (u - err / dbx).clamp(0.0, 1.0);
    }

    let inv = 1.0 - u;
    3.0 * inv * inv * u * y1 + 3.0 * inv * u * u * y2 + u * u * u
}

/// Critically damped spring: stiffness 120, damping 22, mass 1 (Section 7.2)
#[derive(Debug, Clone, Copy)]
pub struct FollowSpring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
}

impl FollowSpring {
    pub fn new(initial: f64) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    pub fn set_target(&mut self, target: f64) {
        self.target = target;
    }

    /// Semi-implicit Euler sub-stepped for stability at variable refresh rates.
    pub fn step(&mut self, dt_sec: f64) -> bool {
        let dt = dt_sec.clamp(0.0, 0.05);
        if (self.value - self.target).abs() < 1e-4 && self.velocity.abs() < 1e-4 {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let stiffness = 120.0;
        let damping = 22.0;
        let substeps = 2;
        let h = dt / substeps as f64;
        for _ in 0..substeps {
            let force = -stiffness * (self.value - self.target) - damping * self.velocity;
            self.velocity += force * h;
            self.value += self.velocity * h;
        }
        true
    }
}

/// Interruptible eased scalar transition that preserves continuity on retarget.
#[derive(Debug, Clone, Copy)]
pub struct Tween {
    pub start_val: f64,
    pub target_val: f64,
    pub current: f64,
    pub elapsed_ms: f64,
    pub duration_ms: f64,
    pub active: bool,
}

impl Tween {
    pub fn new(initial: f64) -> Self {
        Self {
            start_val: initial,
            target_val: initial,
            current: initial,
            elapsed_ms: 0.0,
            duration_ms: 0.0,
            active: false,
        }
    }

    pub fn snap(&mut self, v: f64) {
        self.start_val = v;
        self.target_val = v;
        self.current = v;
        self.elapsed_ms = 0.0;
        self.duration_ms = 0.0;
        self.active = false;
    }

    pub fn to(&mut self, target: f64, duration_ms: f64) {
        if (self.target_val - target).abs() < 1e-6 && (self.active || (self.current - target).abs() < 1e-6) {
            return;
        }
        if duration_ms <= 1.0 {
            self.snap(target);
            return;
        }
        self.start_val = self.current;
        self.target_val = target;
        self.elapsed_ms = 0.0;
        self.duration_ms = duration_ms;
        self.active = true;
    }

    pub fn step(&mut self, dt_ms: f64) -> bool {
        if !self.active {
            return false;
        }
        self.elapsed_ms += dt_ms;
        let t = (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        let e = ease(t);
        self.current = self.start_val + (self.target_val - self.start_val) * e;
        if t >= 1.0 {
            self.current = self.target_val;
            self.active = false;
        }
        true
    }
}
