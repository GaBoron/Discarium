// SPDX-License-Identifier: AGPL-3.0-only
// Adapted from GaBoron's AMLL into SPW, native/core/src/time (ef66cb7).
// Discarium replaces the JNI entry points with WebAssembly bindings.
pub(super) fn curve([ax, ay, bx, by]: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x == 0. || x == 1. {
        return x;
    }
    let axis = |t: f32, a: f32, b: f32| {
        let r = 1. - t;
        3. * r * r * t * a + 3. * r * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..15 {
        let t = (low + high) * 0.5;
        if axis(t, ax, bx) < x {
            low = t
        } else {
            high = t
        }
    }
    axis((low + high) * 0.5, ay, by)
}
#[derive(Clone, Copy)]
struct Spring {
    x: f32,
    v: f32,
    stiffness: f64,
    damping: f64,
}
impl Spring {
    fn advance(&mut self, target: f32, seconds: f32) {
        if seconds <= 0. || (self.x == target && self.v == 0.) {
            return;
        }
        let t = seconds as f64;
        let x = (self.x - target) as f64;
        let v = self.v as f64;
        let k = self.stiffness;
        let decay = self.damping * 0.5;
        let w2 = k - decay * decay;
        let (position, velocity) = if w2.abs() < k * 1e-6 {
            let envelope = (-decay * t).exp();
            let slope = v + decay * x;
            (
                envelope * (x + slope * t),
                envelope * (v - decay * slope * t),
            )
        } else if w2 > 0. {
            let w = w2.sqrt();
            let envelope = (-decay * t).exp();
            let (sin, cos) = (w * t).sin_cos();
            (
                envelope * (x * cos + (v + decay * x) * (sin / w)),
                envelope * (v * cos - (decay * v + k * x) * (sin / w)),
            )
        } else {
            let fast = -decay - (-w2).sqrt();
            let slow = k / fast;
            let a = (v - fast * x) / (slow - fast);
            let m = a * (slow * t).exp();
            let n = (x - a) * (fast * t).exp();
            (m + n, slow * m + fast * n)
        };
        self.x = (target as f64 + position) as f32;
        self.v = velocity as f32;
    }
    fn pack(self) -> i64 {
        ((self.x.to_bits() as i64) << 32) | self.v.to_bits() as i64
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn spring(
    x: f32,
    v: f32,
    target: f32,
    dt: f32,
    stiffness: f64,
    damping: f64,
) -> i64 {
    let mut s = Spring {
        x,
        v,
        stiffness,
        damping,
    };
    s.advance(target, dt.clamp(0., 0.064));
    s.pack()
}
