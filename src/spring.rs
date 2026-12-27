/// Second-order damped harmonic oscillator tuned for iOS-style spring feel.
/// Supports interruptible retargeting without discontinuities.
#[derive(Debug, Clone)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
}

impl Spring {
    pub fn new(initial: f32, stiffness: f32, damping: f32, mass: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            stiffness: stiffness.max(1.0),
            damping: damping.max(0.1),
            mass: mass.max(0.1),
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn set_params(&mut self, stiffness: f32, damping: f32, mass: f32) {
        self.stiffness = stiffness.max(1.0);
        self.damping = damping.max(0.1);
        self.mass = mass.max(0.1);
    }

    /// Advances the spring using sub-stepped semi-implicit Euler for stability at any refresh rate.
    /// Returns `true` if still animating, `false` once settled.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        let dt = dt_secs.clamp(0.0, 0.05);
        let substeps = 4;
        let h = dt / substeps as f32;

        for _ in 0..substeps {
            let displacement = self.value - self.target;
            let spring_force = -self.stiffness * displacement;
            let damping_force = -self.damping * self.velocity;
            let accel = (spring_force + damping_force) / self.mass;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }

        if (self.value - self.target).abs() < 0.0015 && self.velocity.abs() < 0.005 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }

    #[allow(dead_code)]
    pub fn is_moving(&self) -> bool {
        (self.value - self.target).abs() >= 0.0015 || self.velocity.abs() >= 0.005
    }
}
