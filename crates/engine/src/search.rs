//! Search of a few characters, without regard to capitals or accents.

use crate::masks::{BLOCK, matches_ignoring_case};
use crate::text::fold;

/// What is looked for, already folded.
#[derive(Clone, Debug)]
pub struct Needle(Vec<u8>);

impl Needle {
    pub fn new(text: &str) -> Self {
        let mut folded = Vec::new();
        fold(text, &mut folded);
        Self(folded)
    }

    /// Whether raw text, quotes included, can be searched as it is: the needle
    /// must not hold a character that the file writes in another way.
    pub fn suits_raw_text(&self) -> bool {
        self.0.is_ascii() && !self.0.contains(&b'"')
    }

    pub fn is_in(&self, text: &str, folded: &mut Vec<u8>) -> bool {
        if text.is_ascii() {
            return self.is_in_ascii(text.as_bytes());
        }
        folded.clear();
        fold(text, folded);
        self.is_in_ascii(folded)
    }

    /// Compares the first and the last byte of the needle with sixty-four places
    /// at once, and the rest only where both are right.
    pub fn is_in_ascii(&self, text: &[u8]) -> bool {
        let needle = &self.0[..];
        let (Some(&first), Some(&last)) = (needle.first(), needle.last()) else { return true };
        let Some(places) = (text.len() + 1).checked_sub(needle.len()) else { return false };
        let mut at = 0;
        while at < places {
            let ends = at + needle.len() - 1;
            let mut candidates = matches_ignoring_case(&block(text, at), first)
                & matches_ignoring_case(&block(text, ends), last);
            while candidates != 0 {
                let place = at + candidates.trailing_zeros() as usize;
                if text.get(place..place + needle.len()).is_some_and(|part| part.eq_ignore_ascii_case(needle))
                {
                    return true;
                }
                candidates &= candidates - 1;
            }
            at += BLOCK;
        }
        false
    }
}

/// Sixty-four bytes from `at`, completed with zeros.
#[inline(always)]
fn block(text: &[u8], at: usize) -> [u8; BLOCK] {
    match text[at..].first_chunk() {
        Some(block) => *block,
        None => {
            let mut block = [0; BLOCK];
            block[..text.len() - at].copy_from_slice(&text[at..]);
            block
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_plain_search_finds() {
        let text: Vec<u8> = (0..500u32).map(|i| b'a' + (i * i % 23 % 3) as u8).collect();
        for from in (0..480).step_by(7) {
            for len in 1..20 {
                let part = &text[from..from + len];
                for end in [from + len - 1, from + len, 500] {
                    let expected = text[..end].windows(len).any(|window| window == part);
                    let needle = Needle::new(str::from_utf8(part).unwrap());
                    assert_eq!(needle.is_in_ascii(&text[..end]), expected, "{from}, {len}, {end}");
                }
            }
        }
    }

    #[test]
    fn capitals_and_accents_do_not_count() {
        let found = |needle, text| Needle::new(needle).is_in(text, &mut Vec::new());
        assert!(found("évr", "Rue d'EVREUX") && found("evr", "Évreux") && found("", "x"));
        assert!(found("NOËL", "noel") && found("[", "a[b") && !found("[", "a{b"));
        assert!(!found("abc", "ab"));
    }
}
