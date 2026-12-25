//! What a look at a few places of the file is enough to decide: how it is
//! written, and which histogram suits each column. Everything decided here can
//! be wrong without harm to the counts, since these come from the full pass.

use crate::date::Order;
use crate::number::Comma;
use crate::profile::Plan;
use crate::quotes::State;
use crate::records::{Reader, Record, content};
use crate::scale::Scale;
use crate::text::{Encoding, decode};
use crate::value::{self, Habits, Kind, remark};

pub const DELIMITERS: [u8; 4] = *b",;\t|";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect {
    pub delimiter: u8,
    pub encoding: Encoding,
    /// Bytes of the mark that some programs write at the start of UTF-8 files.
    pub mark: usize,
    pub header: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Two bytes per character, as in "Unicode text" exports of Excel.
    Utf16,
    /// Null bytes: an image, an archive, a workbook.
    Binary,
}

/// Records examined to choose a delimiter.
const EXAMINED: usize = 400;

/// Guesses the dialect from the first bytes of the file.
pub fn dialect(head: &[u8]) -> Result<Dialect, Refusal> {
    if head.starts_with(b"\xff\xfe") || head.starts_with(b"\xfe\xff") {
        return Err(Refusal::Utf16);
    }
    let nulls = |parity: usize| head.iter().skip(parity).step_by(2).filter(|byte| **byte == 0).count();
    let (even, odd) = (nulls(0), nulls(1));
    if (even + odd) * 100 > head.len() {
        let lopsided = even.max(odd) > 8 * even.min(odd) + 2;
        return Err(if lopsided { Refusal::Utf16 } else { Refusal::Binary });
    }
    let mark = if head.starts_with(b"\xef\xbb\xbf") { 3 } else { 0 };
    let text = &head[mark..];
    let encoding = if mark > 0 { Encoding::Utf8 } else { encoding(text) };
    let scored = DELIMITERS.map(|delimiter| (score(text, delimiter, encoding), delimiter));
    // The first one wins ties, so a file of one column is said to have commas.
    let best = scored.into_iter().reduce(|best, next| if next.0 > best.0 { next } else { best });
    let delimiter = best.map_or(b',', |(_, delimiter)| delimiter);
    Ok(Dialect { delimiter, encoding, mark, header: has_header(text, delimiter, encoding) })
}

fn encoding(text: &[u8]) -> Encoding {
    let (mut multibyte, mut invalid) = (0, 0);
    for chunk in text.utf8_chunks() {
        multibyte += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        invalid += usize::from(!chunk.invalid().is_empty());
    }
    // The sample may end in the middle of a character.
    if invalid > multibyte + 1 || (invalid == 1 && multibyte == 0 && !ends_in_character(text)) {
        Encoding::Windows1252
    } else {
        Encoding::Utf8
    }
}

fn ends_in_character(text: &[u8]) -> bool {
    str::from_utf8(text).is_err_and(|error| error.error_len().is_none())
}

/// First records of a text, up to `most`. The last one is left out, because the
/// text may stop in the middle of it, unless it is the only one.
fn for_first_records(text: &[u8], delimiter: u8, entry: State, most: usize, mut each: impl FnMut(Record)) {
    let mut reader = Reader::default();
    reader.begin(delimiter, entry, text.len() as u64);
    reader.room(text.len()).copy_from_slice(text);
    let mut given = 0;
    reader.advance(text.len(), true, |batch| {
        for (index, record) in batch.records().enumerate() {
            let last = batch.offset(index) as usize + record.text().len() == text.len();
            if given < most && (!last || given == 0) {
                each(record);
                given += 1;
            }
        }
    });
}

/// How well a delimiter explains the text, after the measure of van den Burg,
/// Nazabal and Sutton (2019): records of the same width, more of it being
/// better, times the share of cells that make sense.
fn score(text: &[u8], delimiter: u8, encoding: Encoding) -> f64 {
    let mut widths: Vec<usize> = Vec::new();
    let (mut cells, mut sensible) = (0u32, 0u32);
    for_first_records(text, delimiter, State::Between, EXAMINED, |record| {
        widths.push(record.len());
        for raw in record.raws() {
            cells += 1;
            sensible += u32::from(is_sensible(raw, encoding));
        }
    });
    let records = widths.len();
    widths.sort_unstable();
    let (most, width) = widths.chunk_by(|a, b| a == b).map(|run| (run.len(), run[0])).max().unwrap_or((0, 1));
    let regular = most as f64 / records.max(1) as f64;
    regular * (1.0 - 1.0 / width as f64) * f64::from(sensible) / f64::from(cells.max(1))
}

/// A quoted field that ends with its quote, a value of a known kind, or a text
/// without anything that could be a delimiter.
fn is_sensible(raw: &[u8], encoding: Encoding) -> bool {
    if let [b'"', inside @ .., b'"'] = raw {
        return inside.split(|byte| *byte == b'"').skip(1).step_by(2).all(<[u8]>::is_empty);
    }
    let mut scratch = String::new();
    value::read(decode(raw, encoding, &mut scratch), Habits::default()).kind != Kind::Text
        || !raw.iter().any(|byte| DELIMITERS.contains(byte) || *byte == b'"')
}

/// The first record is a header unless one of its cells is a value of the same
/// kind as those below it.
fn has_header(text: &[u8], delimiter: u8, encoding: Encoding) -> bool {
    let mut rows: Vec<Vec<Kind>> = Vec::new();
    for_first_records(text, delimiter, State::Between, 50, |record| {
        rows.push(record.raws().map(|raw| kind_of(raw, encoding)).collect());
    });
    let Some((first, below)) = rows.split_first() else { return true };
    !first.iter().enumerate().any(|(column, kind)| {
        let same = below.iter().filter(|row| row.get(column) == Some(kind)).count();
        !matches!(kind, Kind::Text | Kind::Empty) && (below.is_empty() || same * 2 > below.len())
    })
}

fn kind_of(raw: &[u8], encoding: Encoding) -> Kind {
    let (mut bytes, mut scratch) = (Vec::new(), String::new());
    value::read(decode(content(raw, &mut bytes), encoding, &mut scratch), Habits::default()).kind
}

/// Cells of a few places of the file, from which the plans are drawn.
pub struct Sample {
    dialect: Dialect,
    cells: Vec<Vec<String>>,
}

impl Sample {
    pub fn new(dialect: Dialect, columns: usize) -> Self {
        Self { dialect, cells: vec![Vec::new(); columns] }
    }

    /// Adds the records of an excerpt cut anywhere. It starts between quotes or
    /// not; the right guess is the one that gives records of the right width.
    pub fn add(&mut self, excerpt: &[u8]) {
        let columns = self.cells.len();
        let regular = |entry| {
            let mut count = 0;
            for_first_records(excerpt, self.dialect.delimiter, entry, usize::MAX, |record| {
                count += usize::from(record.len() == columns);
            });
            count
        };
        let entry =
            if regular(State::Plain) >= regular(State::Quoted) { State::Plain } else { State::Quoted };
        let (mut bytes, mut scratch) = (Vec::new(), String::new());
        for_first_records(excerpt, self.dialect.delimiter, entry, usize::MAX, |record| {
            if record.len() == columns {
                for (raw, cells) in record.raws().zip(&mut self.cells) {
                    let text = decode(content(raw, &mut bytes), self.dialect.encoding, &mut scratch);
                    cells.push(text.to_owned());
                }
            }
        });
    }

    pub fn plans(&self) -> Vec<Plan> {
        self.cells.iter().map(|cells| plan(cells)).collect()
    }
}

fn plan(cells: &[String]) -> Plan {
    let mut remarks = [0usize; remark::COUNT];
    let (mut numbers, mut dates) = (0, 0);
    for cell in cells {
        let reading = value::read(cell, Habits::default());
        numbers += usize::from(reading.kind.is_number());
        dates += usize::from(reading.kind == Kind::Date);
        for (bit, count) in remarks.iter_mut().enumerate() {
            *count += usize::from(reading.remarks >> bit & 1);
        }
    }
    let habits = Habits {
        comma: if remarks[remark::FRENCH] > remarks[remark::ENGLISH] {
            Comma::Decimal
        } else {
            Comma::Grouping
        },
        order: if remarks[remark::MONTH_FIRST] > remarks[remark::DAY_FIRST] {
            Order::MonthFirst
        } else {
            Order::DayFirst
        },
    };
    let of_dates = dates > numbers;
    let mut values: Vec<f64> = cells
        .iter()
        .map(|cell| value::read(cell, habits))
        .filter(|reading| if of_dates { reading.kind == Kind::Date } else { reading.kind.is_number() })
        .map(|reading| reading.number)
        .collect();
    Plan { scale: Scale::from_sample(&mut values, of_dates), habits }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess(text: &[u8]) -> Dialect {
        dialect(text).unwrap()
    }

    #[test]
    fn delimiters() {
        for (text, delimiter) in [
            ("a,b,c\n1,2,3\n4,5,6\n", b','),
            ("a;b\n1,5;2,5\n3,5;4,5\n0,1;0,2\n", b';'),
            ("nom;ville\n\"Dupont, Jean\";Paris\nDurand;Lyon\n", b';'),
            ("a\tb\n1,000\tx, y\n2,000\tz\n", b'\t'),
            ("a|b|c\n1|2,3|x;y\n1|2|x\n", b'|'),
            ("date,time\n2021-01-01,10:30\n2021-01-02,11:00\n", b','),
            ("one\ntwo\nthree\n", b','),
            ("", b','),
        ] {
            assert_eq!(guess(text.as_bytes()).delimiter, delimiter, "{text:?}");
        }
    }

    #[test]
    fn encodings() {
        assert_eq!(guess(b"\xef\xbb\xbfa,b\n").mark, 3);
        assert_eq!(guess("nom\nÉvreux\n".as_bytes()).encoding, Encoding::Utf8);
        assert_eq!(guess(&"nom\nÉvreux".as_bytes()[..5]).encoding, Encoding::Utf8);
        assert_eq!(guess(b"nom\n\xc9vreux\n").encoding, Encoding::Windows1252);
        assert_eq!(dialect(b"\xff\xfea\0,\0b\0"), Err(Refusal::Utf16));
        assert_eq!(dialect(b"a\0,\0b\0\n\0c\0,\0d\0"), Err(Refusal::Utf16));
        assert_eq!(dialect(b"PK\x03\x04\0\0\0\0\0\0!\0abc\0\0"), Err(Refusal::Binary));
    }

    #[test]
    fn headers() {
        assert!(guess(b"name,age\nAda,36\nAlan,41\n").header);
        assert!(!guess(b"Ada,36\nAlan,41\n").header);
        assert!(guess(b"a,b\nc,d\n").header);
        assert!(guess(b"country,2019,2020\nFR,1.5,1.7\nBE,2.5,2.1\n").header);
        assert!(!guess(b"1,2,3\n").header);
    }

    #[test]
    fn plans_follow_the_habits_of_each_column() {
        let mut text = String::new();
        for i in 0..200 {
            text += &format!("\"{},{:03}\";{:02}/{:02}/2021;x\n", i % 7, i * 5, 1 + i % 28, 1 + i % 12);
            text += &format!("\"{} 000,5\";2021-03-01;x\n", 1 + i % 3);
        }
        let mut sample = Sample::new(Dialect { header: false, ..guess(text.as_bytes()) }, 3);
        sample.add(&text.as_bytes()[100..]);
        let plans = sample.plans();
        assert_eq!(plans[0].habits.comma, Comma::Decimal);
        assert_eq!(plans[1].habits.order, Order::DayFirst);
        assert!(plans[1].scale.as_ref().is_some_and(|scale| scale.bounds[1] - scale.bounds[0] >= 86_400.0));
        assert_eq!(plans[2].scale, None);
    }

    #[test]
    fn an_excerpt_may_start_between_quotes() {
        let text = "\"one, two\nthree\",\"four, five\"\n".repeat(20);
        for from in 0..60 {
            let mut sample = Sample::new(guess(text.as_bytes()), 2);
            sample.add(&text.as_bytes()[from..]);
            // The record in which the excerpt starts can be misread, no other.
            let right = sample.cells[0].iter().filter(|cell| *cell == "one, two\nthree").count();
            assert!(right >= 17 && right + 1 >= sample.cells[0].len(), "from {from}");
        }
    }
}
