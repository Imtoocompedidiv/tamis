//! Number of distinct values, estimated by HyperLogLog (Flajolet, Fusy,
//! Gandouet and Meunier, 2007) with the estimator of Ertl (2017), which needs
//! neither empirical corrections nor a switch between ranges.

const PRECISION: u32 = 14;
const REGISTERS: usize = 1 << PRECISION;
/// Largest value of a register: the bits left after the index, plus one.
const HIGHEST: usize = 64 - PRECISION as usize + 1;

/// Standard error of the estimate, as a share of the true number.
pub const ERROR: f64 = 0.0081;

#[derive(Clone)]
pub struct Distinct(Box<[u8; REGISTERS]>);

impl Default for Distinct {
    fn default() -> Self {
        Self(vec![0; REGISTERS].try_into().expect("this many registers"))
    }
}

impl Distinct {
    #[inline]
    pub fn insert(&mut self, hash: u64) {
        let register = &mut self.0[(hash >> (64 - PRECISION)) as usize];
        // The bit added below the hash stops the count of zeros.
        let rank = ((hash << PRECISION | 1 << (PRECISION - 1)).leading_zeros() + 1) as u8;
        *register = rank.max(*register);
    }

    pub fn merge(&mut self, other: &Self) {
        for (mine, theirs) in self.0.iter_mut().zip(other.0.iter()) {
            *mine = (*mine).max(*theirs);
        }
    }

    pub fn estimate(&self) -> f64 {
        let mut multiplicity = [0u32; HIGHEST + 1];
        for register in self.0.iter() {
            multiplicity[usize::from(*register)] += 1;
        }
        let m = REGISTERS as f64;
        let mut z = m * tau(1.0 - f64::from(multiplicity[HIGHEST]) / m);
        for count in multiplicity[1..HIGHEST].iter().rev() {
            z = 0.5 * (z + f64::from(*count));
        }
        z += m * sigma(f64::from(multiplicity[0]) / m);
        m * m / (2.0 * core::f64::consts::LN_2 * z)
    }

    pub fn registers(&self) -> &[u8] {
        &self.0[..]
    }

    pub fn from_registers(registers: &[u8]) -> Option<Self> {
        let valid = registers.iter().all(|register| usize::from(*register) <= HIGHEST);
        valid.then(|| registers.to_vec().try_into().ok().map(Self)).flatten()
    }
}

fn sigma(mut x: f64) -> f64 {
    if x == 1.0 {
        return f64::INFINITY;
    }
    let (mut y, mut z) = (1.0, x);
    loop {
        x *= x;
        let previous = z;
        z += x * y;
        y += y;
        if z == previous {
            return z;
        }
    }
}

fn tau(mut x: f64) -> f64 {
    if x == 0.0 || x == 1.0 {
        return 0.0;
    }
    let (mut y, mut z) = (1.0, 1.0 - x);
    loop {
        x = x.sqrt();
        let previous = z;
        y *= 0.5;
        z -= (1.0 - x) * (1.0 - x) * y;
        if z == previous {
            return z / 3.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::hash;

    /// The spread of the estimates over many sets is the one announced.
    #[test]
    fn error_is_the_one_stated() {
        for size in [100u64, 5_000, 40_000, 300_000] {
            let rounds = 60;
            let mut sum_of_squares = 0.0;
            for round in 0..rounds {
                let mut distinct = Distinct::default();
                for value in 0..size {
                    // Successive numbers in decimal, the least random of identifiers.
                    distinct.insert(hash((round * size + value).to_string().as_bytes()));
                }
                sum_of_squares += (distinct.estimate() / size as f64 - 1.0).powi(2);
            }
            let spread = (sum_of_squares / rounds as f64).sqrt();
            assert!(spread < 1.3 * ERROR, "{size} values: {spread}");
        }
    }

    #[test]
    fn small_sets_are_almost_exact() {
        let mut distinct = Distinct::default();
        assert_eq!(distinct.estimate(), 0.0);
        for value in 0..10u8 {
            distinct.insert(hash(&[value]));
            assert_eq!(distinct.estimate().round(), f64::from(value) + 1.0);
        }
    }
}
