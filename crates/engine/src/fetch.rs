//! Text of a few records, to be shown.

use crate::json::Json;
use crate::records::{Batch, Record, content};
use crate::text::decode;
use crate::view::View;

/// Which records of a stretch are shown, and how much of each cell.
pub struct Fetch {
    /// Numbers in the stretch, in increasing order.
    wanted: Vec<u32>,
    next: usize,
    seen: u32,
    longest: usize,
    json: Json,
}

impl Fetch {
    pub fn new(wanted: Vec<u32>, longest: usize) -> Self {
        Self { wanted, next: 0, seen: 0, longest, json: Json::default() }
    }

    /// Writes one JSON array per wanted record. A cell is a string, or an
    /// object when there is something to say about it: the text it had before
    /// the rules, or the length of what is not shown.
    pub fn batch(&mut self, batch: &Batch, view: &View) {
        while let Some(&number) = self.wanted.get(self.next) {
            let index = (number - self.seen) as usize;
            if index >= batch.len() {
                break;
            }
            self.write(&batch.record(index), view);
            self.next += 1;
        }
        self.seen += batch.len() as u32;
    }

    fn write(&mut self, record: &Record, view: &View) {
        let (mut bytes, mut decoded, mut spare) = (Vec::new(), String::new(), String::new());
        let longest = self.longest;
        let shorten = |text: &str| text[..text.floor_char_boundary(longest)].to_owned();
        self.json.array(|json| {
            for (column, raw) in record.raws().enumerate() {
                let original = decode(content(raw, &mut bytes), view.encoding, &mut decoded);
                let mut text = original.to_owned();
                view.recipe.apply(column, &mut text, &mut spare, |_, _, _, _| {});
                let changed = text != original;
                if !changed && text.len() <= longest {
                    json.string(&text);
                    continue;
                }
                json.object(|json| {
                    json.key("text").string(&shorten(&text));
                    if changed {
                        json.key("was").string(&shorten(original));
                    }
                    if text.len() > longest {
                        json.key("length").count(text.chars().count() as u64);
                    }
                });
            }
        });
    }

    /// The arrays, separated by commas.
    pub fn finish(self) -> String {
        self.json.finish()
    }
}
