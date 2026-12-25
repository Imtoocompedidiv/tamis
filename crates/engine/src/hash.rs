//! Hash of the content of a cell: 64 bits, of which every one depends on every
//! byte. The two operands are read from both ends, so short cells take the
//! same path whatever their length.

const FIRST: u64 = 0x9e37_79b9_7f4a_7c15;
const SECOND: u64 = 0xd6e8_feb8_6659_fd93;

#[inline]
pub fn hash(bytes: &[u8]) -> u64 {
    seeded(bytes, 0)
}

/// Different seeds give independent hashes.
#[inline]
pub fn seeded(bytes: &[u8], seed: u64) -> u64 {
    let len = bytes.len();
    let mut state = seed ^ (len as u64).wrapping_mul(SECOND);
    let (a, b) = match len {
        0 => (0, 0),
        1..=3 => (u64::from(bytes[0]) << 16 | u64::from(bytes[len / 2]) << 8 | u64::from(bytes[len - 1]), 0),
        4..=7 => (four(bytes, 0), four(bytes, len - 4)),
        8..=16 => (eight(bytes, 0), eight(bytes, len - 8)),
        _ => {
            let mut at = 0;
            while at + 16 < len {
                state = mix(state ^ eight(bytes, at), eight(bytes, at + 8));
                at += 16;
            }
            (eight(bytes, len - 16), eight(bytes, len - 8))
        }
    };
    mix(state ^ a, b)
}

/// One multiplication and folding per operand, then two to spread the last
/// bits read, which a single product would only send upwards.
#[inline(always)]
fn mix(a: u64, b: u64) -> u64 {
    let mut hash = a.wrapping_mul(FIRST);
    hash = (hash ^ hash >> 32 ^ b).wrapping_mul(SECOND);
    hash = (hash ^ hash >> 29).wrapping_mul(FIRST);
    hash = (hash ^ hash >> 32).wrapping_mul(SECOND);
    hash ^ hash >> 32
}

#[inline(always)]
fn four(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(*bytes[at..].first_chunk().expect("within bounds")).into()
}

#[inline(always)]
fn eight(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(*bytes[at..].first_chunk().expect("within bounds"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changing one input bit changes each output bit about half of the time.
    #[test]
    fn each_bit_of_the_input_reaches_each_bit_of_the_output() {
        const ROUNDS: u32 = 4096;
        for len in [3, 4, 7, 8, 12, 16, 17, 40] {
            for bit in 0..8 * len {
                let mut flips = [0u32; 64];
                for round in 0..ROUNDS {
                    let mut bytes: Vec<u8> = (0..len)
                        .map(|i| (hash(&[round as u8, (round >> 8) as u8, i as u8]) >> 56) as u8)
                        .collect();
                    let before = hash(&bytes);
                    bytes[bit / 8] ^= 1 << (bit % 8);
                    let change = before ^ hash(&bytes);
                    for (i, flips) in flips.iter_mut().enumerate() {
                        *flips += (change >> i & 1) as u32;
                    }
                }
                for (i, flips) in flips.iter().enumerate() {
                    let share = f64::from(*flips) / f64::from(ROUNDS);
                    assert!((0.44..0.56).contains(&share), "length {len}, bit {bit} to {i}: {share}");
                }
            }
        }
    }
}
