//! Sparse index of the records of a stretch.
//!
//! One mark every 32 KiB is enough to reach any record by reading that much
//! and one record more, whatever their size. It costs eight bytes per mark: a
//! megabyte for four gigabytes of file.

use crate::records::Batch;

pub const SPACING: u64 = 32 << 10;

#[derive(Default)]
pub struct Marks {
    /// Records seen so far.
    records: u32,
    next: u64,
    /// Number of a record in the stretch, then its offset in the stretch.
    marks: Vec<u32>,
}

impl Marks {
    pub fn clear(&mut self) {
        (self.records, self.next) = (0, 0);
        self.marks.clear();
    }

    /// A record that starts in the stretch has an offset below its length, and
    /// no stretch is four gigabytes long.
    pub fn batch(&mut self, batch: &Batch) {
        for index in 0..batch.len() {
            let offset = batch.offset(index);
            if offset >= self.next {
                self.marks.extend([self.records + index as u32, offset as u32]);
                self.next = offset + SPACING;
            }
        }
        self.records += batch.len() as u32;
    }

    pub fn records(&self) -> u32 {
        self.records
    }

    pub fn pairs(&self) -> &[u32] {
        &self.marks
    }
}
