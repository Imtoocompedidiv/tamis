//! Where the structural bytes are in a block of sixty-four: one bit per byte,
//! lowest bit first. WebAssembly and x86-64 use the same 128-bit operations.

pub const BLOCK: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Masks {
    pub quote: u64,
    pub delimiter: u64,
    /// Line feeds and carriage returns alike.
    pub newline: u64,
}

impl Masks {
    #[inline(always)]
    pub fn of(block: &[u8; BLOCK], delimiter: u8) -> Self {
        let quotes = lanes::splat(b'"');
        let delimiters = lanes::splat(delimiter);
        let (feeds, returns) = (lanes::splat(b'\n'), lanes::splat(b'\r'));
        let mut masks = Masks { quote: 0, delimiter: 0, newline: 0 };
        for part in 0..4 {
            let bytes = lanes::load(block, part);
            let newline = lanes::or(lanes::equal(bytes, feeds), lanes::equal(bytes, returns));
            masks.quote |= lanes::bits(lanes::equal(bytes, quotes)) << (16 * part);
            masks.delimiter |= lanes::bits(lanes::equal(bytes, delimiters)) << (16 * part);
            masks.newline |= lanes::bits(newline) << (16 * part);
        }
        masks
    }

    /// The same masks for the first `len` bytes alone.
    #[inline(always)]
    pub fn first(self, len: usize) -> Self {
        let kept = u64::MAX >> (BLOCK - len);
        Masks { quote: self.quote & kept, delimiter: self.delimiter & kept, newline: self.newline & kept }
    }

    /// Bytes after which a quote opens a quoted field.
    #[inline(always)]
    pub fn separator(&self) -> u64 {
        self.delimiter | self.newline
    }
}

/// Mask of a single byte.
#[inline(always)]
fn positions(block: &[u8; BLOCK], byte: u8) -> u64 {
    let wanted = lanes::splat(byte);
    (0..4).fold(0, |mask, part| {
        mask | lanes::bits(lanes::equal(lanes::load(block, part), wanted)) << (16 * part)
    })
}

/// Mask of the bytes that are `byte`, in capitals or not. Some signs come with
/// the letters, such as `[` with `{`, so what is found has to be checked.
#[inline(always)]
pub fn matches_ignoring_case(block: &[u8; BLOCK], byte: u8) -> u64 {
    const CASE: u8 = 0x20;
    let (wanted, case) = (lanes::splat(byte | CASE), lanes::splat(CASE));
    (0..4).fold(0, |mask, part| {
        let bytes = lanes::or(lanes::load(block, part), case);
        mask | lanes::bits(lanes::equal(bytes, wanted)) << (16 * part)
    })
}

/// Offsets of `byte` in `bytes`, in order.
#[inline]
pub fn occurrences(bytes: &[u8], byte: u8) -> impl Iterator<Item = usize> {
    let (blocks, rest) = bytes.as_chunks::<BLOCK>();
    let mut last = [0; BLOCK];
    last[..rest.len()].copy_from_slice(rest);
    let last = positions(&last, byte) & !(u64::MAX << rest.len());
    let masks = blocks.iter().map(move |block| positions(block, byte)).chain([last]);
    masks.enumerate().filter(|(_, mask)| *mask != 0).flat_map(|(block, mut mask)| {
        core::iter::from_fn(move || {
            let at = mask.trailing_zeros() as usize;
            mask &= mask.wrapping_sub(1);
            (at < BLOCK).then_some(block * BLOCK + at)
        })
    })
}

/// Calls `each` with every block of `bytes`, its offset and its length. The
/// last block is completed with zeros.
#[inline(always)]
pub fn for_each_block(bytes: &[u8], mut each: impl FnMut(&[u8; BLOCK], usize, usize)) {
    let (blocks, rest) = bytes.as_chunks::<BLOCK>();
    for (index, block) in blocks.iter().enumerate() {
        each(block, index * BLOCK, BLOCK);
    }
    if !rest.is_empty() {
        let mut block = [0; BLOCK];
        block[..rest.len()].copy_from_slice(rest);
        each(&block, blocks.len() * BLOCK, rest.len());
    }
}

/// Bit `i` of the result is the parity of the bits of `mask` up to and
/// including `i`. Neither WebAssembly nor SSE2 multiplies without carry, so
/// the six shifts are written out.
#[inline(always)]
pub fn prefix_xor(mut mask: u64) -> u64 {
    mask ^= mask << 1;
    mask ^= mask << 2;
    mask ^= mask << 4;
    mask ^= mask << 8;
    mask ^= mask << 16;
    mask ^ mask << 32
}

#[cfg(target_arch = "wasm32")]
mod lanes {
    use core::arch::wasm32::*;

    pub type Lane = v128;

    #[inline(always)]
    pub fn load(block: &[u8; 64], part: usize) -> Lane {
        assert!(part < 4);
        // SAFETY: four parts of sixteen bytes fit in a block, and the load has
        // no alignment requirement.
        unsafe { v128_load(block.as_ptr().add(16 * part).cast()) }
    }

    #[inline(always)]
    pub fn splat(byte: u8) -> Lane {
        u8x16_splat(byte)
    }

    #[inline(always)]
    pub fn equal(a: Lane, b: Lane) -> Lane {
        u8x16_eq(a, b)
    }

    #[inline(always)]
    pub fn or(a: Lane, b: Lane) -> Lane {
        v128_or(a, b)
    }

    #[inline(always)]
    pub fn bits(lane: Lane) -> u64 {
        u8x16_bitmask(lane).into()
    }
}

#[cfg(target_arch = "x86_64")]
mod lanes {
    use core::arch::x86_64::*;

    pub type Lane = __m128i;

    // SAFETY, for the whole module: SSE2 belongs to the x86-64 baseline.

    #[inline(always)]
    pub fn load(block: &[u8; 64], part: usize) -> Lane {
        assert!(part < 4);
        unsafe { _mm_loadu_si128(block.as_ptr().add(16 * part).cast()) }
    }

    #[inline(always)]
    pub fn splat(byte: u8) -> Lane {
        unsafe { _mm_set1_epi8(byte as i8) }
    }

    #[inline(always)]
    pub fn equal(a: Lane, b: Lane) -> Lane {
        unsafe { _mm_cmpeq_epi8(a, b) }
    }

    #[inline(always)]
    pub fn or(a: Lane, b: Lane) -> Lane {
        unsafe { _mm_or_si128(a, b) }
    }

    #[inline(always)]
    pub fn bits(lane: Lane) -> u64 {
        unsafe { _mm_movemask_epi8(lane) as u32 as u64 }
    }
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "x86_64")))]
mod lanes {
    pub type Lane = [u8; 16];

    pub fn load(block: &[u8; 64], part: usize) -> Lane {
        core::array::from_fn(|i| block[16 * part + i])
    }

    pub fn splat(byte: u8) -> Lane {
        [byte; 16]
    }

    pub fn equal(a: Lane, b: Lane) -> Lane {
        core::array::from_fn(|i| if a[i] == b[i] { 0xff } else { 0 })
    }

    pub fn or(a: Lane, b: Lane) -> Lane {
        core::array::from_fn(|i| a[i] | b[i])
    }

    pub fn bits(lane: Lane) -> u64 {
        lane.iter().enumerate().fold(0, |bits, (i, byte)| bits | u64::from(byte >> 7) << i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_agree_with_a_look_at_each_byte() {
        // Every byte value, at shifting places.
        for shift in 0..64 {
            let bytes: Vec<u8> = (0..=255u8).cycle().skip(shift).take(320).collect();
            for_each_block(&bytes, |block, at, len| {
                let masks = Masks::of(block, b';');
                for i in 0..len {
                    let byte = bytes[at + i];
                    assert_eq!(masks.quote >> i & 1 == 1, byte == b'"');
                    assert_eq!(masks.delimiter >> i & 1 == 1, byte == b';');
                    assert_eq!(masks.newline >> i & 1 == 1, byte == b'\n' || byte == b'\r');
                }
            });
        }
    }

    #[test]
    fn occurrences_are_found_wherever_they_are() {
        for len in 0..200 {
            let bytes: Vec<u8> = (0..len).map(|i| if i * i % 7 == 1 { 0 } else { 1 }).collect();
            let expected: Vec<usize> = (0..len).filter(|i| bytes[*i] == 0).collect();
            assert_eq!(occurrences(&bytes, 0).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn prefix_xor_is_a_running_parity() {
        for mask in [0, 1, 1 << 63, 0b1001_0110, u64::MAX, 0x8421_0000_1111_0003] {
            for i in 0..64 {
                let below = mask & (u64::MAX >> (63 - i));
                assert_eq!(prefix_xor(mask) >> i & 1, u64::from(below.count_ones() & 1));
            }
        }
    }
}
