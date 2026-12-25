//! Sort keys: a few 64-bit words whose order is that of the cells.
//!
//! Whatever the direction, a column sorts its values first, then the cells that
//! are not of its kind, then the empty ones.

use std::collections::HashMap;

use crate::hash::{hash, seeded};
use crate::message;
use crate::number::is_space;
use crate::records::Record;
use crate::text::fold;
use crate::value::{self, Habits, Kind};
use crate::view::{Scratch, View};

/// Key of the empty cells. No other cell has it.
const LAST: u64 = u64::MAX;
/// Key of the cells of another kind, above the largest number.
const ASIDE: u64 = 0xfff8 << 48;

#[derive(Clone, Debug)]
pub enum Keying {
    /// One word, or two for whole numbers that a double cannot hold.
    Numbers {
        habits: Habits,
        exact: bool,
    },
    Dates {
        habits: Habits,
    },
    /// Folded text from the byte `skip`, which every value of the column shares
    /// up to there. The last byte tells how much is left, see [`goes_on`].
    Text {
        skip: usize,
        words: usize,
    },
    /// Rank of each value, when all of them are known. One word.
    Ranks(HashMap<u64, u64>),
    /// Two independent hashes of the content of several columns.
    Hashes(Vec<usize>),
}

/// Extracts the keys of one column, or of several for hashes.
#[derive(Clone, Debug)]
pub struct Keyer {
    column: usize,
    descending: bool,
    keying: Keying,
}

impl Keyer {
    /// The column, `down` or nothing, the kind of key, its settings.
    pub fn parse(message: &str) -> Option<Self> {
        let fields = message::lines(message).next()?;
        let [columns, direction, name, settings @ ..] = &fields[..] else { return None };
        let setting = |index: usize| settings.get(index).copied();
        let number = |index| setting(index)?.parse().ok();
        let columns = message::columns(columns)?;
        let keying = match *name {
            "numbers" | "wide-numbers" => Keying::Numbers {
                habits: crate::filter::parse_habits(setting(0)?),
                exact: *name != "numbers",
            },
            "dates" => Keying::Dates { habits: crate::filter::parse_habits(setting(0)?) },
            "text" => {
                Keying::Text { skip: number(0)?, words: number(1).filter(|words| (1..=4).contains(words))? }
            }
            "ranks" => {
                // Nothing is written for a column without values.
                let ranks = settings.iter().filter(|pair| !pair.is_empty()).map(|pair| {
                    let (hash, rank) = pair.split_once(':')?;
                    Some((u64::from_str_radix(hash, 16).ok()?, rank.parse().ok()?))
                });
                Keying::Ranks(ranks.collect::<Option<_>>()?)
            }
            "hashes" => Keying::Hashes(columns.clone()),
            _ => return None,
        };
        Some(Self { column: *columns.first()?, descending: *direction == "down", keying })
    }

    /// Words per key.
    pub fn words(&self) -> usize {
        match &self.keying {
            Keying::Numbers { exact, .. } => 1 + usize::from(*exact),
            Keying::Dates { .. } | Keying::Ranks(_) => 1,
            Keying::Text { words, .. } => *words,
            Keying::Hashes(_) => 2,
        }
    }

    /// Appends the key of a record. For hashes, a record without anything in
    /// the columns has no key: two unknowns are not a repetition. Returns
    /// whether a key was added.
    pub fn push(&self, record: &Record, view: &View, scratch: &mut Work, keys: &mut Vec<u64>) -> bool {
        if let Keying::Hashes(columns) = &self.keying {
            return push_hashes(columns, record, view, scratch, keys);
        }
        let text = view.cell(record, self.column, &mut scratch.cell).unwrap_or("");
        let from = keys.len();
        if text.trim_matches(is_space).is_empty() {
            keys.resize(from + self.words(), LAST);
            return true;
        }
        match &self.keying {
            Keying::Numbers { habits, exact } => {
                let reading = value::read(text, *habits);
                let in_place = reading.kind.is_number();
                keys.push(if in_place { self.directed(reading.number) } else { ASIDE });
                if *exact {
                    keys.push(if reading.kind == Kind::Integer {
                        self.remainder(text, reading.number)
                    } else {
                        0
                    });
                }
            }
            Keying::Dates { habits } => {
                let reading = value::read(text, *habits);
                keys.push(if reading.kind == Kind::Date { self.directed(reading.number) } else { ASIDE });
            }
            Keying::Text { skip, words } => {
                scratch.folded.clear();
                fold(text, &mut scratch.folded);
                let rest = scratch.folded.get(*skip..).unwrap_or(&[]);
                push_text(rest, *words, keys);
                if self.descending {
                    keys[from..].iter_mut().for_each(|word| *word = !*word);
                }
            }
            Keying::Ranks(ranks) => {
                let rank = ranks.get(&hash(text.as_bytes())).copied().unwrap_or(ASIDE);
                keys.push(if self.descending && rank != ASIDE { ASIDE - 1 - rank } else { rank });
            }
            Keying::Hashes(_) => unreachable!("handled above"),
        }
        true
    }

    /// Doubles in the order of their bits: the sign is flipped, and negative
    /// numbers are reversed. Their images leave the top of the range free.
    fn directed(&self, number: f64) -> u64 {
        // Both zeros are the same number.
        let bits = (number + 0.0).to_bits();
        let ascending = if bits >> 63 == 1 { !bits } else { bits | 1 << 63 };
        if self.descending { !ascending } else { ascending }
    }

    /// What was lost when a whole number became a double.
    fn remainder(&self, text: &str, rounded: f64) -> u64 {
        let exact: i64 = text.trim_matches(is_space).parse().unwrap_or(0);
        let lost = exact.wrapping_sub(rounded as i64).wrapping_add(1 << 32) as u64;
        if self.descending { !lost } else { lost }
    }

    pub fn is_text(&self) -> bool {
        matches!(self.keying, Keying::Text { .. })
    }

    /// Whether two equal keys may hide different texts.
    pub fn goes_on(&self, last_word: u64) -> bool {
        let code = if self.descending { !last_word } else { last_word } as u8;
        self.is_text() && last_word != LAST && code == GOES_ON
    }

    /// The same keys, taken further in the text.
    pub fn deeper(&self, words: usize) -> Self {
        let mut deeper = self.clone();
        if let Keying::Text { skip, words: width } = &mut deeper.keying {
            *skip += *width * 8 - 1;
            *width = words;
        }
        deeper
    }
}

/// Working space for keys.
#[derive(Default)]
pub struct Work {
    pub cell: Scratch,
    folded: Vec<u8>,
}

const GOES_ON: u8 = 0xff;

/// Bytes of the text in the order of the words, completed with zeros, then one
/// byte: one more than the number of bytes left, or [`GOES_ON`] when there are
/// more than the key holds. A text thus comes before those that it begins, and
/// one with nothing left does not become [`LAST`] when the order is reversed.
fn push_text(rest: &[u8], words: usize, keys: &mut Vec<u64>) {
    let room = words * 8 - 1;
    let mut bytes = [0; 32];
    let held = rest.len().min(room);
    bytes[..held].copy_from_slice(&rest[..held]);
    bytes[room] = if rest.len() > room { GOES_ON } else { rest.len() as u8 + 1 };
    keys.extend(bytes.as_chunks().0[..words].iter().map(|word| u64::from_be_bytes(*word)));
}

fn push_hashes(
    columns: &[usize],
    record: &Record,
    view: &View,
    scratch: &mut Work,
    keys: &mut Vec<u64>,
) -> bool {
    let (mut first, mut second, mut anything) = (0, 0x5851_f42d_4c95_7f2d, false);
    for column in columns {
        let text = view.cell(record, *column, &mut scratch.cell).unwrap_or("");
        anything |= !text.trim_matches(is_space).is_empty();
        // The hash so far is the seed of the next one, so order matters.
        first = seeded(text.as_bytes(), first);
        second = seeded(text.as_bytes(), second);
    }
    if anything {
        keys.extend([first, second]);
    }
    anything
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quotes::State;
    use crate::records::Reader;

    /// Order of the cells of a one-column file, by their keys.
    fn sorted(keyer: &str, cells: &[&str]) -> Vec<String> {
        let keyer = Keyer::parse(keyer).unwrap();
        let file: String = cells.iter().map(|cell| format!("\"{cell}\"\n")).collect();
        let mut reader = Reader::default();
        reader.begin(b',', State::Between, file.len() as u64);
        reader.room(file.len()).copy_from_slice(file.as_bytes());
        let mut keyed = Vec::new();
        reader.advance(file.len(), true, |batch| {
            for (record, cell) in batch.records().zip(cells) {
                let mut key = Vec::new();
                keyer.push(&record, &View::default(), &mut Work::default(), &mut key);
                assert_eq!(key.len(), keyer.words());
                keyed.push((key, (*cell).to_owned()));
            }
        });
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        keyed.into_iter().map(|(_, cell)| cell).collect()
    }

    #[test]
    fn numbers_then_the_rest_then_nothing() {
        let cells = ["10", "", "9", "x", "-1", "-20", "1 000,5", "0.5", "1e300", "-1e300", "0"];
        assert_eq!(
            sorted("0\u{1f}\u{1f}numbers\u{1f}", &cells),
            ["-1e300", "-20", "-1", "0", "0.5", "9", "10", "1 000,5", "1e300", "x", ""]
        );
        assert_eq!(
            sorted("0\u{1f}down\u{1f}numbers\u{1f}", &cells),
            ["1e300", "1 000,5", "10", "9", "0.5", "0", "-1", "-20", "-1e300", "x", ""]
        );
    }

    #[test]
    fn large_whole_numbers_are_told_apart() {
        let cells = ["9007199254740993", "9007199254740992", "-9007199254740993", "5", "-9007199254740992"];
        assert_eq!(
            sorted("0\u{1f}\u{1f}wide-numbers\u{1f}", &cells),
            ["-9007199254740993", "-9007199254740992", "5", "9007199254740992", "9007199254740993"]
        );
        assert_eq!(sorted("0\u{1f}down\u{1f}wide-numbers\u{1f}", &cells)[0], "9007199254740993");
    }

    #[test]
    fn texts_as_in_a_dictionary() {
        let cells = ["Zoé", "", "évreux", "Eve", "even", "Évreux-sur-Eure", "a", "ab"];
        for words in ["1", "2", "4"] {
            assert_eq!(
                sorted(&format!("0\u{1f}\u{1f}text\u{1f}0\u{1f}{words}"), &cells),
                ["a", "ab", "Eve", "even", "évreux", "Évreux-sur-Eure", "Zoé", ""]
            );
            assert_eq!(
                sorted(&format!("0\u{1f}down\u{1f}text\u{1f}0\u{1f}{words}"), &cells),
                ["Zoé", "Évreux-sur-Eure", "évreux", "even", "Eve", "ab", "a", ""]
            );
        }
    }

    #[test]
    fn a_text_that_begins_all_the_others() {
        // The three first bytes are skipped, which leaves nothing of the first.
        for words in ["1", "2", "4"] {
            let cells = ["", "abc", "", "abcd"];
            assert_eq!(
                sorted(&format!("0\u{1f}\u{1f}text\u{1f}3\u{1f}{words}"), &cells),
                ["abc", "abcd", "", ""]
            );
            assert_eq!(
                sorted(&format!("0\u{1f}down\u{1f}text\u{1f}3\u{1f}{words}"), &cells),
                ["abcd", "abc", "", ""]
            );
        }
    }
}
