//! The table as the user sees it: decoded, and with the rules applied.

use crate::clean::Recipe;
use crate::records::{Record, content};
use crate::text::{Encoding, decode};

#[derive(Clone, Debug, Default)]
pub struct View {
    pub encoding: Encoding,
    pub recipe: Recipe,
}

/// Working space for one cell at a time.
#[derive(Default)]
pub struct Scratch {
    bytes: Vec<u8>,
    text: String,
    spare: String,
}

impl View {
    /// Text of a cell. `None` if the record has fewer fields.
    #[inline]
    pub fn cell<'a>(&self, record: &Record<'a>, column: usize, scratch: &'a mut Scratch) -> Option<&'a str> {
        let raw = record.raw(column)?;
        if !self.recipe.touches(column) {
            return Some(decode(content(raw, &mut scratch.bytes), self.encoding, &mut scratch.text));
        }
        let original = decode(content(raw, &mut scratch.bytes), self.encoding, &mut scratch.spare);
        scratch.text.clear();
        scratch.text.push_str(original);
        self.recipe.apply(column, &mut scratch.text, &mut scratch.spare, |_, _, _, _| {});
        Some(&scratch.text)
    }
}
