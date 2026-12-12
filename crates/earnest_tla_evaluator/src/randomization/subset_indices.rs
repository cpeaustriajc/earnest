use std::sync::OnceLock;

use super::ElementRandom;

pub(super) struct SubsetIndices {
    size: u64,
    index: u64,
    modulus: u64,
    multiplier: u64,
    increment: u64,
}

fn radical(mut value: u64) -> u64 {
    let mut product = 1;
    let mut factor = 2;
    while factor * factor <= value {
        if value.is_multiple_of(factor) {
            product *= factor;
            while value.is_multiple_of(factor) {
                value /= factor;
            }
        }
        factor += 1;
    }
    product * value
}

pub(super) fn increments() -> &'static [u64] {
    static PRIMES: OnceLock<Vec<u64>> = OnceLock::new();
    PRIMES.get_or_init(|| {
        (1_277_011_u64..=1_295_953)
            .step_by(2)
            .filter(|value| {
                (3..=value.isqrt())
                    .step_by(2)
                    .all(|divisor| !value.is_multiple_of(divisor))
            })
            .collect()
    })
}

impl SubsetIndices {
    pub(super) fn new(generator: &mut ElementRandom, size: u64) -> Self {
        let mut modulus = size.max(9);
        let multiplier = loop {
            if !modulus.is_multiple_of(4) {
                let product = radical(modulus);
                if product < modulus {
                    break product + 1;
                }
            }
            modulus += 1;
        };
        let index = generator.bounded(size);
        let primes = increments();
        let start = generator.index(primes.len());
        let increment = primes
            .iter()
            .cycle()
            .skip(start)
            .copied()
            .find(|prime| !modulus.is_multiple_of(*prime))
            .expect("a 32-bit modulus cannot contain every prime factor");
        Self {
            size,
            index,
            modulus,
            multiplier,
            increment,
        }
    }

    pub(super) fn draw(&mut self) -> usize {
        loop {
            self.index = (self.multiplier * self.index + self.increment) % self.modulus;
            if self.index < self.size {
                return usize::try_from(self.index).expect("domain size fits usize");
            }
        }
    }
}
