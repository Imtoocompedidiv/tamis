//! Turns a stretch of the file, received in pieces, into batches of records.
//!
//! A stretch owns the records that start inside it. The one under way when it
//! begins belongs to the stretch before, and is skipped. The last one may go on
//! past the end, so the reader keeps asking for bytes until it is complete.
//! Stretches read separately therefore give each record once, provided that the
//! state at their first byte is known.

use crate::masks::{BLOCK, Masks};
use crate::quotes::{State, Tracker};

/// Longest record kept whole. A quote that is never closed turns the rest of
/// the file into a single field, which must not end up in memory. Past this
/// length the record is cut and the reader looks for its end without keeping
/// anything.
pub const LONGEST: usize = 16 << 20;

/// Records handed over at once: enough to work column by column, few enough
/// for their text to stay in the caches.
const BATCH_RECORDS: usize = 1024;
const BATCH_BYTES: usize = 128 << 10;

pub struct Reader {
    delimiter: u8,
    longest: usize,
    /// Bytes at hand: `filled` of them, of which `seen` have been indexed. The
    /// vector always extends one block further.
    buffer: Vec<u8>,
    filled: usize,
    seen: usize,
    /// Offset of the first byte of the buffer in the stretch, and offset where
    /// the records of the next stretch start.
    origin: u64,
    owned: u64,
    tracker: Tracker,
    /// 1 if the last byte seen is a line end between records.
    after_newline: u64,
    /// The record under way belongs to someone else, or was cut.
    skipping: bool,
    finished: bool,
    /// Offset of each record; index in `ends` after its last field; offset of
    /// the end of each field.
    starts: Vec<u32>,
    closes: Vec<u32>,
    ends: Vec<u32>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::with_longest(LONGEST)
    }
}

impl Reader {
    pub fn with_longest(longest: usize) -> Self {
        Self {
            delimiter: b',',
            longest,
            buffer: vec![0; BLOCK],
            filled: 0,
            seen: 0,
            origin: 0,
            owned: 0,
            tracker: Tracker::new(State::Between),
            after_newline: 1,
            skipping: false,
            finished: true,
            starts: Vec::new(),
            closes: Vec::new(),
            ends: Vec::new(),
        }
    }

    /// Prepares for a stretch that owns the records starting in its first
    /// `owned` bytes.
    pub fn begin(&mut self, delimiter: u8, entry: State, owned: u64) {
        self.delimiter = delimiter;
        (self.filled, self.seen, self.origin, self.owned) = (0, 0, 0, owned);
        self.tracker = Tracker::new(entry);
        self.after_newline = u64::from(entry == State::Between);
        self.skipping = entry != State::Between;
        self.finished = false;
        self.starts.clear();
        self.closes.clear();
        self.ends.clear();
    }

    /// Room for the next `len` bytes of the stretch. They count once
    /// [`Reader::advance`] is told about them.
    pub fn room(&mut self, len: usize) -> &mut [u8] {
        let needed = self.filled + len + BLOCK;
        if self.buffer.len() < needed {
            // Without the usual doubling: most of the memory of a worker is
            // here. The margin is for the end of the last record.
            let len = needed + needed / 32;
            self.buffer.reserve_exact(len - self.buffer.len());
            self.buffer.resize(len, 0);
        }
        &mut self.buffer[self.filled..][..len]
    }

    /// The bytes written in the room, before they are taken into account.
    pub fn written(&self, len: usize) -> &[u8] {
        &self.buffer[self.filled..][..len]
    }

    /// Reads the `len` bytes written in the room and passes their records on.
    /// `last` says that nothing follows them. Returns whether the reader needs
    /// more bytes.
    pub fn advance(&mut self, len: usize, last: bool, mut each: impl FnMut(Batch)) -> bool {
        self.filled += len;
        assert!(self.filled + BLOCK <= self.buffer.len());
        while !self.finished && self.seen < self.filled {
            self.index();
            self.hand_over(false, &mut each);
        }
        if !self.finished {
            if last {
                self.close();
                self.finished = true;
                self.hand_over(false, &mut each);
            } else if self.starts.first().is_some_and(|start| self.filled - *start as usize > self.longest) {
                self.close();
                self.skipping = true;
                self.hand_over(true, &mut each);
            }
            // Nothing of ours is under way: the rest belongs to someone else,
            // or to a record that was cut.
            self.finished |= self.starts.is_empty() && self.origin + self.filled as u64 >= self.owned;
        }
        self.discard();
        !self.finished
    }

    /// Whether the last byte seen is between quotes.
    pub fn in_quotes(&self) -> bool {
        self.tracker.is_inside()
    }

    /// Finds the ends of fields and records in the next bytes, until there is
    /// enough for a batch.
    fn index(&mut self) {
        let until = self.filled.min(self.seen + BATCH_BYTES);
        while self.seen < until && self.closes.len() < BATCH_RECORDS {
            let len = BLOCK.min(until - self.seen);
            let block = self.buffer[self.seen..].first_chunk().expect("one block of margin");
            let masks = Masks::of(block, self.delimiter).first(len);
            let outside = !self.tracker.step(&masks, len);

            // Line ends in a row count as one, which settles CRLF and blank
            // lines without telling them apart.
            let newline = masks.newline & outside;
            let after = newline << 1 | self.after_newline;
            self.after_newline = newline >> (len - 1) & 1;
            let mut closing = newline & !after;
            let mut fields = masks.delimiter & outside | closing;
            let mut starting = after & !newline & (u64::MAX >> (BLOCK - len));

            if self.skipping {
                let through_first = closing ^ closing.wrapping_sub(1);
                self.skipping = closing == 0;
                closing &= !through_first;
                fields &= !through_first;
            }

            let base = self.seen as u32;
            let known = self.ends.len() as u32;
            while closing != 0 {
                let through = closing ^ (closing - 1);
                self.closes.push(known + (fields & through).count_ones());
                closing &= closing - 1;
            }
            push_places(&mut self.ends, base, fields);
            self.seen += len;
            while starting != 0 {
                let start = base + starting.trailing_zeros();
                starting &= starting - 1;
                if self.origin + u64::from(start) >= self.owned {
                    self.finished = true;
                    return;
                }
                self.starts.push(start);
            }
        }
    }

    /// Ends the record under way, if there is one, after the last byte.
    fn close(&mut self) {
        if self.starts.len() > self.closes.len() {
            self.ends.push(self.filled as u32);
            self.closes.push(self.ends.len() as u32);
        }
    }

    fn hand_over(&mut self, cut: bool, each: &mut impl FnMut(Batch)) {
        let records = self.starts.len().min(self.closes.len());
        if records == 0 {
            return;
        }
        let used = self.closes[records - 1] as usize;
        each(Batch {
            bytes: &self.buffer[..self.filled],
            origin: self.origin,
            starts: &self.starts[..records],
            closes: &self.closes[..records],
            ends: &self.ends[..used],
            cut,
        });
        self.starts.drain(..records);
        self.closes.clear();
        self.ends.drain(..used);
    }

    /// Forgets the bytes that no longer serve.
    fn discard(&mut self) {
        if self.finished {
            // What was indexed beyond the last record belongs to the next stretch.
            self.starts.clear();
            self.ends.clear();
        }
        let from = self.starts.first().map_or(self.filled, |start| *start as usize);
        self.buffer.copy_within(from..self.filled, 0);
        self.origin += from as u64;
        self.filled -= from;
        self.seen = self.filled;
        for offset in self.starts.iter_mut().chain(&mut self.ends) {
            *offset -= from as u32;
        }
    }
}

/// Appends the places of the set bits, counted from `base`. They are written
/// eight at a time, and those written in excess are taken back: a loop that
/// goes round once or twice is easier to predict than one per bit.
#[inline(always)]
fn push_places(places: &mut Vec<u32>, base: u32, mut mask: u64) {
    let count = mask.count_ones() as usize;
    let len = places.len();
    for _ in 0..count.div_ceil(8) {
        let mut eight = [0; 8];
        for place in &mut eight {
            *place = base.wrapping_add(mask.trailing_zeros());
            mask &= mask.wrapping_sub(1);
        }
        places.extend_from_slice(&eight);
    }
    places.truncate(len + count);
}

/// Complete records, next to each other in memory.
#[derive(Clone, Copy)]
pub struct Batch<'a> {
    bytes: &'a [u8],
    origin: u64,
    starts: &'a [u32],
    closes: &'a [u32],
    ends: &'a [u32],
    cut: bool,
}

impl<'a> Batch<'a> {
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// Whether the last record is only the beginning of one too long to keep.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    #[inline]
    pub fn record(&self, index: usize) -> Record<'a> {
        let from = if index == 0 { 0 } else { self.closes[index - 1] };
        Record {
            bytes: self.bytes,
            start: self.starts[index],
            ends: &self.ends[from as usize..self.closes[index] as usize],
        }
    }

    pub fn records(&self) -> impl Iterator<Item = Record<'a>> {
        let batch = *self;
        (0..self.len()).map(move |index| batch.record(index))
    }

    /// Offset of a record from the start of the stretch.
    pub fn offset(&self, index: usize) -> u64 {
        self.origin + u64::from(self.starts[index])
    }

    /// Text of all the records, line ends included.
    pub fn text(&self) -> &'a [u8] {
        match (self.starts.first(), self.ends.last()) {
            (Some(&start), Some(&end)) => &self.bytes[start as usize..end as usize],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Record<'a> {
    bytes: &'a [u8],
    start: u32,
    ends: &'a [u32],
}

impl<'a> Record<'a> {
    /// Number of fields, one at least.
    #[inline]
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// A field as it is in the file, quotes included. `None` when the record
    /// has fewer fields.
    #[inline]
    pub fn raw(&self, field: usize) -> Option<&'a [u8]> {
        let end = *self.ends.get(field)? as usize;
        let start = if field == 0 { self.start } else { self.ends[field - 1] + 1 };
        Some(&self.bytes[start as usize..end])
    }

    #[inline]
    pub fn raws(&self) -> impl Iterator<Item = &'a [u8]> {
        let bytes = self.bytes;
        let mut start = self.start as usize;
        self.ends.iter().map(move |end| {
            let raw = &bytes[start..*end as usize];
            start = *end as usize + 1;
            raw
        })
    }

    /// The record as it is in the file, without its line end.
    pub fn text(&self) -> &'a [u8] {
        let end = self.ends.last().copied().unwrap_or(self.start);
        &self.bytes[self.start as usize..end as usize]
    }
}

/// Content of a field: what is left once its quotes have been read. `scratch`
/// holds it when it is not a part of the file as is.
#[inline]
pub fn content<'a>(raw: &'a [u8], scratch: &'a mut Vec<u8>) -> &'a [u8] {
    match raw {
        [b'"', body @ ..] => match body.iter().position(|byte| *byte == b'"') {
            None => body,
            Some(at) if at + 1 == body.len() => &body[..at],
            Some(at) => {
                unquote(body, at, scratch);
                scratch
            }
        },
        _ => raw,
    }
}

/// `at` is the first quote of `body`, which follows an opening quote.
fn unquote(mut body: &[u8], mut at: usize, content: &mut Vec<u8>) {
    content.clear();
    loop {
        content.extend_from_slice(&body[..at]);
        body = &body[at + 1..];
        if body.first() != Some(&b'"') {
            // The quoted part is over. What may follow is ordinary text.
            content.extend_from_slice(body);
            return;
        }
        // Two quotes are one, and it is the first byte of what comes next.
        at = body[1..].iter().position(|byte| *byte == b'"').map_or(body.len(), |next| next + 1);
        if at == body.len() {
            // The file ends before the closing quote.
            content.extend_from_slice(body);
            return;
        }
    }
}
