//! One worker: reads stretches of the file and does the task at hand on their
//! records. Everything it returns fits in a message.

use crate::clean::Recipe;
use crate::export::{Cleaner, Format, Names, Tally};
use crate::fetch::Fetch;
use crate::filter::Filter;
use crate::json::Json;
use crate::key::{Keyer, Work};
use crate::marks::Marks;
use crate::order;
use crate::profile::{Plan, Profile};
use crate::quotes::{State, Survey, survey};
use crate::records::{Batch, Reader};
use crate::text::Encoding;
use crate::view::{Scratch, View};

/// Records of a stretch that a task leaves out, or the only ones that it takes:
/// one bit each. An empty mask leaves nothing out.
#[derive(Clone, Debug, Default)]
pub struct Mask {
    pub bits: Vec<u8>,
    pub only: bool,
}

impl Mask {
    #[inline]
    fn keeps(&self, record: usize) -> bool {
        self.bits.get(record / 8).is_some_and(|byte| byte >> (record % 8) & 1 == 1) == self.only
    }
}

/// Part of the keys wanted in a pass: above `floor` and up to `ceiling`. The
/// words of a key are followed by the number of its record, so no two are equal.
#[derive(Clone, Debug, Default)]
pub struct Range {
    pub floor: Option<Vec<u64>>,
    pub ceiling: Option<Vec<u64>>,
}

impl Range {
    fn holds(&self, key: &[u64], record: u32) -> bool {
        let compare =
            |bound: &Vec<u64>| key.iter().copied().chain([record.into()]).cmp(bound.iter().copied());
        self.floor.as_ref().is_none_or(|floor| compare(floor).is_gt())
            && self.ceiling.as_ref().is_none_or(|ceiling| compare(ceiling).is_le())
    }
}

/// Part of a new file that is a copy of the old one: a record too long to go
/// through the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    /// Its place among the records written, whose text is empty.
    pub index: usize,
    /// Where it is in the stretch.
    pub from: u64,
    pub to: u64,
}

enum Task {
    None,
    /// Index and profile.
    Profile(Profile),
    Filter {
        filter: Filter,
        found: Vec<u8>,
        count: u32,
    },
    /// Keys, sorted or in the order of the records.
    Keys {
        keyer: Keyer,
        sorted: bool,
        range: Range,
        keys: Vec<u64>,
        records: Vec<u32>,
    },
    /// Records to show.
    Show(Fetch),
    /// What the rules would do, and what they do.
    Clean {
        cleaner: Cleaner,
        format: Option<Format>,
        journal: Option<Names>,
        out: Vec<u8>,
        log: Vec<u8>,
        copies: Vec<Copy>,
        /// End of each record in `out`.
        ends: Vec<u32>,
    },
}

pub struct Worker {
    delimiter: u8,
    view: View,
    pub reader: Reader,
    marks: Marks,
    task: Task,
    stretch: Stretch,
    space: Space,
}

/// The stretch being read.
#[derive(Default)]
struct Stretch {
    /// Number of its first record in the whole file.
    base: u32,
    length: u64,
    mask: Mask,
}

/// Working space for cells.
#[derive(Default)]
struct Space {
    scratch: Scratch,
    work: Work,
}

impl Default for Worker {
    fn default() -> Self {
        Self::new(b',', View::default())
    }
}

impl Worker {
    pub fn new(delimiter: u8, view: View) -> Self {
        Self {
            delimiter,
            view,
            reader: Reader::default(),
            marks: Marks::default(),
            task: Task::None,
            stretch: Stretch::default(),
            space: Space::default(),
        }
    }

    pub fn configure(&mut self, delimiter: u8, encoding: Encoding, recipe: Recipe) {
        self.delimiter = delimiter;
        self.view = View { encoding, recipe };
        self.task = Task::None;
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn delimiter(&self) -> u8 {
        self.delimiter
    }

    pub fn profile(&mut self, plans: &[Plan]) {
        self.task = Task::Profile(Profile::new(plans, &self.view));
    }

    pub fn filter(&mut self, filter: Filter) {
        self.task = Task::Filter { filter, found: Vec::new(), count: 0 };
    }

    pub fn keys(&mut self, keyer: Keyer, sorted: bool) {
        let (keys, records) = (Vec::new(), Vec::new());
        self.task = Task::Keys { keyer, sorted, range: Range::default(), keys, records };
    }

    /// Restricts the keys taken from the next stretches.
    pub fn restrict(&mut self, wanted: Range) {
        if let Task::Keys { range, .. } = &mut self.task {
            *range = wanted;
        }
    }

    /// Shows records of the next stretch, given by their numbers in it, with at
    /// most `longest` bytes of each cell.
    pub fn show(&mut self, wanted: Vec<u32>, longest: usize) {
        self.task = Task::Show(Fetch::new(wanted, longest));
    }

    pub fn clean(&mut self, format: Option<Format>, journal: Option<Names>) {
        self.task = Task::Clean {
            cleaner: Cleaner::new(&self.view.recipe),
            format,
            journal,
            out: Vec::new(),
            log: Vec::new(),
            copies: Vec::new(),
            ends: Vec::new(),
        };
    }

    /// Where the next `len` bytes of a new stretch go.
    pub fn first_room(&mut self, len: usize) -> &mut [u8] {
        self.reader.begin(self.delimiter, State::Between, 0);
        self.reader.room(len)
    }

    /// Follows the quotes in the first `len` bytes of the stretch, before the
    /// state at its start is known.
    pub fn survey(&self, len: usize) -> Survey {
        survey(self.reader.written(len), self.delimiter)
    }

    /// Starts on the stretch whose first bytes are in the room. `owned` bytes
    /// of it are ours. `base` is the number of its first record.
    pub fn begin(&mut self, entry: State, owned: u64, base: u32, mask: Mask) {
        self.reader.begin(self.delimiter, entry, owned);
        self.marks.clear();
        self.stretch = Stretch { base, length: owned, mask };
        match &mut self.task {
            Task::None | Task::Profile(_) | Task::Show(_) => {}
            Task::Filter { found, count, .. } => {
                found.clear();
                *count = 0;
            }
            Task::Keys { keys, records, .. } => {
                keys.clear();
                records.clear();
            }
            Task::Clean { out, log, copies, ends, .. } => {
                out.clear();
                log.clear();
                copies.clear();
                ends.clear();
            }
        }
    }

    /// Reads the `len` bytes written in the room. Returns whether the stretch
    /// needs more.
    pub fn advance(&mut self, len: usize, last: bool) -> bool {
        let Self { reader, marks, task, view, stretch, space, .. } = self;
        let more = reader.advance(len, last, |batch| {
            let first = marks.records();
            marks.batch(&batch);
            task.batch(&batch, first, view, stretch, space);
        });
        if !more {
            self.finish();
        }
        more
    }

    fn finish(&mut self) {
        match &mut self.task {
            Task::Keys { keyer, sorted: true, keys, records, .. } => sort_run(keyer.words(), keys, records),
            Task::Filter { found, .. } => found.resize((self.marks.records() as usize).div_ceil(8), 0),
            Task::Clean { copies, .. } => {
                if let Some(copy) = copies.last_mut()
                    && copy.to == u64::MAX
                {
                    copy.to = self.stretch.length;
                }
            }
            _ => {}
        }
    }

    /// Records of the stretch, hidden ones included.
    pub fn records(&self) -> u32 {
        self.marks.records()
    }

    /// Index of the stretch, see [`Marks::pairs`].
    pub fn marks(&self) -> &[u32] {
        self.marks.pairs()
    }

    /// What was gathered on all the stretches since [`Worker::profile`].
    pub fn profiled(&self) -> Vec<u8> {
        match &self.task {
            Task::Profile(profile) => profile.write(),
            _ => Vec::new(),
        }
    }

    pub fn profile_so_far(&self) -> Option<&Profile> {
        match &self.task {
            Task::Profile(profile) => Some(profile),
            _ => None,
        }
    }

    /// Records of the stretch that match, one bit each, and their number.
    pub fn found(&self) -> (&[u8], u32) {
        match &self.task {
            Task::Filter { found, count, .. } => (found, *count),
            _ => (&[], 0),
        }
    }

    /// Keys of the stretch, and the number of the record of each.
    pub fn keyed(&self) -> (&[u64], &[u32]) {
        match &self.task {
            Task::Keys { keys, records, .. } => (keys, records),
            _ => (&[], &[]),
        }
    }

    /// The new text of the stretch, with the end of each record in it.
    pub fn cleaned(&self) -> (&[u8], &[u32]) {
        match &self.task {
            Task::Clean { out, ends, .. } => (out, ends),
            _ => (&[], &[]),
        }
    }

    /// The lines of the journal, and the parts to copy.
    pub fn logged(&self) -> (&[u8], &[Copy]) {
        match &self.task {
            Task::Clean { log, copies, .. } => (log, copies),
            _ => (&[], &[]),
        }
    }

    /// The records asked for, as JSON arrays. Ends the task.
    pub fn shown(&mut self) -> String {
        match core::mem::replace(&mut self.task, Task::None) {
            Task::Show(fetch) => fetch.finish(),
            _ => String::new(),
        }
    }

    /// What each rule did since [`Worker::clean`], as JSON.
    pub fn tallies(&self) -> String {
        let mut json = Json::default();
        json.array(|json| {
            if let Task::Clean { cleaner, .. } = &self.task {
                cleaner.tallies.iter().for_each(|tally| describe_tally(tally, json));
            }
        });
        json.finish()
    }
}

impl Task {
    /// `first` is the number of the first record of the batch in the stretch.
    fn batch(&mut self, batch: &Batch, first: u32, view: &View, stretch: &Stretch, space: &mut Space) {
        let kept = |index: usize| stretch.mask.keeps(first as usize + index);
        match self {
            Task::None => {}
            Task::Show(fetch) => fetch.batch(batch, view),
            Task::Profile(profile) => profile.batch(batch, view, kept),
            Task::Filter { filter, found, count } => {
                filter.batch(batch, view, &mut space.scratch, |index| {
                    if kept(index) {
                        let record = first as usize + index;
                        if found.len() <= record / 8 {
                            found.resize(record / 8 + 1, 0);
                        }
                        found[record / 8] |= 1 << (record % 8);
                        *count += 1;
                    }
                });
            }
            Task::Keys { keyer, range, keys, records, .. } => {
                for (index, record) in batch.records().enumerate() {
                    let number = stretch.base + first + index as u32;
                    let from = keys.len();
                    if kept(index) && keyer.push(&record, view, &mut space.work, keys) {
                        if range.holds(&keys[from..], number) {
                            records.push(number);
                        } else {
                            keys.truncate(from);
                        }
                    }
                }
            }
            Task::Clean { cleaner, format, journal, out, log, copies, ends } => {
                for (index, record) in batch.records().enumerate() {
                    let start = batch.offset(index);
                    if let Some(copy) = copies.last_mut()
                        && copy.to == u64::MAX
                    {
                        copy.to = start;
                    }
                    if !kept(index) {
                        continue;
                    }
                    if batch.is_cut() && index + 1 == batch.len() {
                        copies.push(Copy { index: ends.len(), from: start, to: u64::MAX });
                        ends.push(out.len() as u32);
                        continue;
                    }
                    let number = stretch.base + first + index as u32;
                    let target = format.as_ref().map(|format| (&mut *out, format));
                    let journal = journal.as_ref().map(|names| (&mut *log, names));
                    cleaner.record(&record, number, view, target, journal);
                    ends.push(out.len() as u32);
                }
            }
        }
    }
}

fn sort_run(words: usize, keys: &mut Vec<u64>, records: &mut Vec<u32>) {
    let (mut sorted_keys, mut sorted_records) =
        (Vec::with_capacity(keys.len()), Vec::with_capacity(records.len()));
    order::sort(words, keys.iter().copied(), records.iter().copied(), None, |record, key, _| {
        sorted_keys.extend_from_slice(key);
        sorted_records.push(record);
    });
    (*keys, *records) = (sorted_keys, sorted_records);
}

fn describe_tally(tally: &Tally, json: &mut Json) {
    json.object(|json| {
        json.key("changed").count(tally.changed);
        json.key("unreadable").count(tally.unreadable);
        json.key("examples").array(|json| {
            for example in &tally.examples {
                json.object(|json| {
                    json.key("record").count(example.record.into());
                    json.key("column").count(example.column as u64);
                    json.key("before").string(&example.before);
                    match &example.after {
                        Some(after) => json.key("after").string(after),
                        None => json.key("after").null(),
                    }
                });
            }
        });
    });
}
