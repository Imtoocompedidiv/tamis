//! What the tests share: a reference parser, a way to read in chunks, and
//! random files that can be produced again from their seed.

#![allow(dead_code)]

use tamis::quotes::{State, survey};
use tamis::records::{self, Reader};

pub type Table = Vec<Vec<Vec<u8>>>;

/// The cells according to the `csv` crate.
pub fn reference(file: &[u8], delimiter: u8) -> Table {
    csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(file)
        .into_byte_records()
        .map(|record| record.expect("reading from memory").iter().map(<[u8]>::to_vec).collect())
        .collect()
}

/// The cells read by Tamis in one stretch per pair of successive cuts. Each
/// stretch only knows what the surveys of the stretches before it say.
pub fn cells_in_chunks(file: &[u8], delimiter: u8, cuts: &[usize], piece: usize) -> Table {
    cells_up_to(file, delimiter, cuts, piece, usize::MAX)
}

/// The same with records cut past `longest` bytes.
pub fn cells_up_to(file: &[u8], delimiter: u8, cuts: &[usize], piece: usize, longest: usize) -> Table {
    let bounds: Vec<usize> = [0].into_iter().chain(cuts.iter().copied()).chain([file.len()]).collect();
    let mut table = Table::new();
    let mut entry = State::Between;
    for pair in bounds.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        table.extend(cells_of_stretch(file, delimiter, entry, start, end, piece, longest));
        entry = survey(&file[start..end], delimiter).passage.exit(entry);
    }
    table
}

fn cells_of_stretch(
    file: &[u8],
    delimiter: u8,
    entry: State,
    start: usize,
    end: usize,
    piece: usize,
    longest: usize,
) -> Table {
    let mut table = Table::new();
    let mut reader = Reader::with_longest(longest);
    reader.begin(delimiter, entry, (end - start) as u64);
    let mut at = start;
    loop {
        let len = piece.min(file.len() - at);
        reader.room(len).copy_from_slice(&file[at..at + len]);
        at += len;
        let more = reader.advance(len, at == file.len(), |batch| {
            for record in batch.records() {
                let mut scratch = Vec::new();
                table.push(record.raws().map(|raw| records::content(raw, &mut scratch).to_vec()).collect());
            }
        });
        if !more {
            // No stretch reads more than its own bytes and one record.
            assert!(at <= longest.saturating_add(end + 2 * piece), "{at} bytes read for {start}..{end}");
            return table;
        }
    }
}

/// Calls `each` with every text of `len` bytes made from `alphabet`.
pub fn for_each_text(alphabet: &[u8], len: usize, mut each: impl FnMut(&[u8])) {
    let mut text = vec![alphabet[0]; len];
    for mut number in 0..alphabet.len().pow(len as u32) {
        for byte in &mut text {
            *byte = alphabet[number % alphabet.len()];
            number /= alphabet.len();
        }
        each(&text);
    }
}

/// SplitMix64. The seed comes from `SEED` or from the clock, and is printed so
/// that a failure can be played again.
pub struct Random(u64);

impl Random {
    pub fn from_environment(test: &str) -> Self {
        let seed = std::env::var("SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or_else(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            now.expect("a clock after 1970").as_nanos() as u64
        });
        println!("{test}: SEED={seed}");
        Self(seed)
    }

    /// Number of rounds, multiplied by `ROUNDS` for long campaigns.
    pub fn rounds(&self, usual: usize) -> usize {
        usual * std::env::var("ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ bits >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ bits >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ bits >> 31
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }

    pub fn pick<'a, T: ?Sized>(&mut self, choices: &[&'a T]) -> &'a T {
        choices[self.below(choices.len())]
    }

    /// About `len` bytes of CSV, more or less well formed.
    pub fn csv(&mut self, len: usize) -> Vec<u8> {
        const TIDY: &[&[u8]] = &[
            b"1",
            b"abc",
            b"a longer cell",
            b"\"quoted\"",
            b"\"with, comma\"",
            b"\"two\nlines\"",
            b"\"\"",
            b"",
        ];
        const WILD: &[&[u8]] = &[
            b"\"",
            b"\"\"",
            b"\"\"\"",
            b"6\" pipe",
            b"\"a\"b",
            b"\"a\"\"b\"",
            b" \"x\"",
            b"\"\"x\"",
            b",",
            b"\n",
            b"\r",
            b"\r\n",
        ];
        let line_end = self.pick::<[u8]>(&[b"\n", b"\r\n", b"\r"]);
        let wild = self.below(4);
        let mut file = Vec::new();
        while file.len() < len {
            let cell = if self.below(4) < wild { self.pick(WILD) } else { self.pick(TIDY) };
            file.extend_from_slice(cell);
            file.extend_from_slice(if self.below(5) == 0 { line_end } else { b"," });
        }
        file
    }
}
