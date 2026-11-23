//! Generador pseudoaleatorio determinista.
//!
//! Se implementa aquí (`SplitMix64`) en lugar de depender de un crate externo para que la
//! secuencia quede congelada: una actualización de dependencias nunca puede cambiar el
//! resultado de una simulación guardada.

/// Generador `SplitMix64` (Steele, Lea y Flood, 2014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimRng {
    state: u64,
}

impl SimRng {
    pub const fn from_u64(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Deriva la semilla de un texto con FNV-1a de 64 bits, que es estable y portable.
    pub fn from_seed_str(seed: &str) -> Self {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in seed.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self::from_u64(h)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Entero uniforme en `[0, bound)` sin sesgo (método de rechazo de Lemire).
    /// Devuelve 0 si `bound` es 0.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let m = u128::from(self.next_u64()) * u128::from(bound);
            #[allow(clippy::cast_possible_truncation)]
            let low = m as u64;
            if low >= threshold {
                return (m >> 64) as u64;
            }
        }
    }

    /// Entero uniforme en `[lo, hi]`, ambos incluidos.
    pub fn range_inclusive(&mut self, lo: u64, hi: u64) -> u64 {
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        match (hi - lo).checked_add(1) {
            Some(span) => lo + self.below(span),
            None => self.next_u64(),
        }
    }

    /// Bifurca un generador independiente (por dispositivo, por ejemplo) sin alterar
    /// la secuencia de los demás consumidores salvo por esta única extracción.
    #[must_use]
    pub fn fork(&mut self) -> Self {
        Self::from_u64(self.next_u64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn matches_reference_splitmix64_vector() {
        // Primeros valores de SplitMix64 con estado inicial 0 (implementación de referencia).
        let mut r = SimRng::from_u64(0);
        assert_eq!(r.next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(r.next_u64(), 0x6e78_9e6a_a1b9_65f4);
        assert_eq!(r.next_u64(), 0x06c4_5d18_8009_454f);
    }

    #[test]
    fn seed_strings_are_stable() {
        // FNV-1a de la cadena vacía es el offset basis.
        assert_eq!(
            SimRng::from_seed_str(""),
            SimRng::from_u64(0xcbf2_9ce4_8422_2325)
        );
        assert_ne!(SimRng::from_seed_str("a"), SimRng::from_seed_str("b"));
        assert_eq!(
            SimRng::from_seed_str("lab-1"),
            SimRng::from_seed_str("lab-1")
        );
    }

    #[test]
    fn below_zero_and_one() {
        let mut r = SimRng::from_u64(7);
        assert_eq!(r.below(0), 0);
        assert_eq!(r.below(1), 0);
    }

    #[test]
    fn full_range_does_not_overflow() {
        let mut r = SimRng::from_u64(9);
        let _ = r.range_inclusive(0, u64::MAX);
        assert_eq!(r.range_inclusive(5, 5), 5);
        let v = r.range_inclusive(10, 3);
        assert!((3..=10).contains(&v));
    }

    #[test]
    fn fork_is_deterministic() {
        let mut a = SimRng::from_u64(42);
        let mut b = SimRng::from_u64(42);
        assert_eq!(a.fork().next_u64(), b.fork().next_u64());
        assert_eq!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn below_is_roughly_uniform() {
        let mut r = SimRng::from_seed_str("uniform");
        let mut buckets = [0u32; 10];
        for _ in 0..100_000 {
            #[allow(clippy::cast_possible_truncation)]
            let i = r.below(10) as usize;
            buckets[i] += 1;
        }
        for b in buckets {
            assert!((9_000..11_000).contains(&b), "cubeta fuera de rango: {b}");
        }
    }

    proptest! {
        #[test]
        fn below_stays_in_bounds(seed: u64, bound in 1u64..) {
            let mut r = SimRng::from_u64(seed);
            for _ in 0..32 {
                prop_assert!(r.below(bound) < bound);
            }
        }

        #[test]
        fn range_inclusive_stays_in_bounds(seed: u64, a: u64, b: u64) {
            let mut r = SimRng::from_u64(seed);
            let v = r.range_inclusive(a, b);
            prop_assert!(v >= a.min(b) && v <= a.max(b));
        }
    }
}
