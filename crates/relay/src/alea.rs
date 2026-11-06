//! Port of Piped's Alea PRNG (Alea.java), line by line.
//!
//! Java semantics: doubles are f64, `n` is an i64 starting at `0xefc8249d`
//! and shared across every `mash` call, `c` is an i32 starting at 1, and
//! every cast truncates toward zero like a Java cast. `mash` runs over
//! UTF-16 code units (Java chars).

/// First `next()` value of the Alea seeded with `seed` (Piped randomTime).
pub fn alea(seed: &str) -> f64 {
    let mut state = Alea::new(seed);
    state.next()
}

struct Alea {
    s0: f64,
    s1: f64,
    s2: f64,
    c: i32,
    n: i64,
}

impl Alea {
    fn new(seed: &str) -> Self {
        let mut state = Self {
            s0: 0.0,
            s1: 0.0,
            s2: 0.0,
            c: 1,
            n: 0xefc8249d,
        };
        state.s0 = state.mash(" ");
        state.s1 = state.mash(" ");
        state.s2 = state.mash(" ");
        state.s0 -= state.mash(seed);
        if state.s0 < 0.0 {
            state.s0 += 1.0;
        }
        state.s1 -= state.mash(seed);
        if state.s1 < 0.0 {
            state.s1 += 1.0;
        }
        state.s2 -= state.mash(seed);
        if state.s2 < 0.0 {
            state.s2 += 1.0;
        }
        state
    }

    fn next(&mut self) -> f64 {
        let t = 2091639.0 * self.s0 + (self.c as f64) * NORM32;
        self.s0 = self.s1;
        self.s1 = self.s2;
        self.c = t as i32;
        self.s2 = t - (self.c as f64);
        self.s2
    }

    fn mash(&mut self, x: &str) -> f64 {
        for ch in x.encode_utf16() {
            self.n += ch as i64;
            let mut h = 0.02519603282416938 * (self.n as f64);
            self.n = h as i64;
            h -= self.n as f64;
            h *= self.n as f64;
            self.n = h as i64;
            h -= self.n as f64;
            self.n = ((self.n as f64) + h * 4294967296.0) as i64;
        }
        (self.n as f64) * NORM32
    }
}

const NORM32: f64 = 2.3283064365386963e-10;

#[cfg(test)]
mod tests {
    use super::alea;

    #[test]
    fn alea_reference_values() {
        // Computed with the original Java implementation.
        assert_eq!(
            alea("dQw4w9WgXcQ"),
            0.5678500605281442,
            "alea of dQw4w9WgXcQ matches the Java reference"
        );
        assert_eq!(
            alea("jNQXAC9IVRw"),
            0.8537647312041372,
            "alea of jNQXAC9IVRw matches the Java reference"
        );
    }

    #[test]
    fn alea_range_and_determinism() {
        let a = alea("dQw4w9WgXcQ");
        let b = alea("dQw4w9WgXcQ");
        assert_eq!(a, b, "same seed gives the same value");
        assert!((0.0..1.0).contains(&a), "value {a} is in [0, 1)");
    }
}
