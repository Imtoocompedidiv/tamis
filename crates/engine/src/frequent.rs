//! The most frequent values of a column, in a fixed amount of memory.
//!
//! The table counts every value it holds. When it is full, the median count is
//! subtracted from all of them and the values that reach zero leave: this is
//! the algorithm of Misra and Gries (1982) with the purge by median described
//! by Anderson et al. (2017). What has been subtracted bounds the error: a
//! value with count `c` appeared at least `c` times and at most `c + error`.
//! As long as nothing was purged the counts are exact, and the table is the set
//! of all the values.

use crate::bytes::{Reader, Writer};
use crate::value::Kind;

const SLOTS: usize = 8192;
/// Three quarters: beyond that, runs of occupied slots get long.
const MOST: usize = SLOTS / 4 * 3;
/// Texts are kept to be shown; their hash is what identifies them.
pub const SHOWN: usize = 200;

/// What was found out about a value when it entered the table.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub kind: Kind,
    pub remarks: u16,
    /// Bar of the histogram.
    pub bar: u8,
    pub number: f64,
}

#[derive(Clone, Copy)]
struct Entry {
    facts: Facts,
    /// Error of the table when the value came in.
    error_before: u64,
    text_at: u32,
    text_len: u16,
}

const NO_ENTRY: Entry = Entry {
    facts: Facts { kind: Kind::Empty, remarks: 0, bar: 0, number: 0.0 },
    error_before: 0,
    text_at: 0,
    text_len: 0,
};

pub struct Frequent {
    /// Zero marks a free slot. Hashes and counts are apart from the rest, since
    /// most lookups need nothing else.
    hashes: Vec<u64>,
    counts: Vec<u64>,
    entries: Vec<Entry>,
    texts: Vec<u8>,
    len: usize,
    error: u64,
}

impl Default for Frequent {
    fn default() -> Self {
        Self {
            hashes: vec![0; SLOTS],
            counts: vec![0; SLOTS],
            entries: vec![NO_ENTRY; SLOTS],
            texts: Vec::new(),
            len: 0,
            error: 0,
        }
    }
}

/// A value of the table, seen from outside.
pub struct Item<'a> {
    pub text: &'a [u8],
    pub facts: Facts,
    /// Occurrences counted since the value came in: at least this many.
    pub seen: u64,
    /// At most this many.
    pub at_most: u64,
}

impl Frequent {
    pub fn is_exact(&self) -> bool {
        self.error == 0
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline(always)]
    fn slot(&self, hash: u64) -> usize {
        let mut slot = hash as usize % SLOTS;
        while self.hashes[slot] != hash && self.hashes[slot] != 0 {
            slot = (slot + 1) % SLOTS;
        }
        slot
    }

    /// Counts a value if the table has it.
    #[inline(always)]
    pub fn count(&mut self, hash: u64) -> bool {
        let hash = hash.max(1);
        let slot = self.slot(hash);
        let known = self.hashes[slot] == hash;
        self.counts[slot] += u64::from(known);
        known
    }

    /// Adds a value that the table does not have. The values that leave to make
    /// room are given to `evicted`, with their number of occurrences.
    pub fn insert(&mut self, hash: u64, text: &[u8], facts: Facts, evicted: impl FnMut(Facts, u64)) {
        if self.len == MOST {
            self.purge(evicted);
        }
        let error = self.error;
        self.place(hash.max(1), 1, text, facts, error);
    }

    fn place(&mut self, hash: u64, count: u64, text: &[u8], facts: Facts, error_before: u64) {
        let slot = self.slot(hash);
        let shown = &text[..text.len().min(SHOWN)];
        self.hashes[slot] = hash;
        self.counts[slot] = count;
        self.entries[slot] =
            Entry { facts, error_before, text_at: self.texts.len() as u32, text_len: shown.len() as u16 };
        self.texts.extend_from_slice(shown);
        self.len += 1;
    }

    fn purge(&mut self, mut evicted: impl FnMut(Facts, u64)) {
        let median = self.median();

        let mut kept = Vec::new();
        for slot in 0..SLOTS {
            let (hash, count, entry) = (self.hashes[slot], self.counts[slot], self.entries[slot]);
            if count > median {
                kept.push((hash, count - median, entry));
            } else if count > 0 {
                evicted(entry.facts, count + self.error - entry.error_before);
            }
        }
        self.error += median;
        self.hashes.fill(0);
        self.counts.fill(0);
        self.len = 0;
        let texts = core::mem::take(&mut self.texts);
        for (hash, count, entry) in kept {
            let text = &texts[entry.text_at as usize..][..entry.text_len as usize];
            self.place(hash, count, text, entry.facts, entry.error_before);
        }
    }

    fn median(&self) -> u64 {
        // Most often the table is full of values met once.
        let middle = self.len / 2;
        if self.counts.iter().filter(|count| **count == 1).count() > middle {
            return 1;
        }
        let mut counts: Vec<u64> = self.counts.iter().copied().filter(|count| *count > 0).collect();
        *counts.select_nth_unstable(middle).1
    }

    fn text(&self, entry: &Entry) -> &[u8] {
        &self.texts[entry.text_at as usize..][..entry.text_len as usize]
    }

    pub fn items(&self) -> impl Iterator<Item = Item<'_>> {
        (0..SLOTS).filter(|slot| self.hashes[*slot] != 0).map(|slot| {
            let entry = &self.entries[slot];
            let at_most = self.counts[slot] + self.error;
            Item { text: self.text(entry), facts: entry.facts, seen: at_most - entry.error_before, at_most }
        })
    }

    pub fn write(&self, out: &mut Writer) {
        out.number(self.error);
        out.number(self.len as u64);
        for slot in (0..SLOTS).filter(|slot| self.hashes[*slot] != 0) {
            let entry = &self.entries[slot];
            out.number(self.hashes[slot]);
            out.number(self.counts[slot]);
            out.number(entry.error_before);
            out.number(entry.facts.kind as u64 | u64::from(entry.facts.remarks) << 8);
            out.float(entry.facts.number);
            out.bytes(self.text(entry));
        }
    }

    /// Adds the table of another worker. Counts add up, and so do errors. What
    /// each side saw of a value, `count + error - error_before`, adds up too.
    pub fn absorb(&mut self, other: &mut Reader) -> Option<()> {
        let their_error = other.number()?;
        let my_error = self.error;
        self.error += their_error;
        for entry in &mut self.entries {
            entry.error_before += their_error;
        }
        for _ in 0..other.size()? {
            let (hash, count, error_before) = (other.number()?, other.number()?, other.number()?);
            let bits = other.number()?;
            let kind = *Kind::ALL.get(usize::from(bits as u8))?;
            let facts = Facts { kind, remarks: (bits >> 8) as u16, bar: 0, number: other.float()? };
            let text = other.bytes()?;
            let slot = self.slot(hash);
            if self.hashes[slot] == hash {
                self.counts[slot] += count;
                let entry = &mut self.entries[slot];
                entry.error_before = entry.error_before - their_error + error_before;
            } else {
                if self.len == MOST {
                    self.purge(|_, _| {});
                }
                let purged = self.error - my_error - their_error;
                self.place(hash, count, text, facts, error_before + my_error + purged);
            }
        }
        Some(())
    }
}

/// The `most` values seen the most often, in a stable order.
pub fn most_seen<'a>(items: impl Iterator<Item = Item<'a>>, most: usize) -> Vec<Item<'a>> {
    let mut items: Vec<Item> = items.collect();
    items.sort_unstable_by(|a, b| b.seen.cmp(&a.seen).then(a.text.cmp(b.text)));
    items.truncate(most);
    items
}
