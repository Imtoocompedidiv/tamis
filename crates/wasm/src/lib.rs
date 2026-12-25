//! What the scripts call. Functions exchange numbers. Longer data goes through
//! two places in memory: the caller writes in the room given by [`input`],
//! [`first_room`] or [`room`], and reads what was last shown, between
//! [`pointer`] and [`length`].

use std::cell::RefCell;

use tamis::clean::Recipe;
use tamis::export::{Format, Names};
use tamis::filter::Filter;
use tamis::key::Keyer;
use tamis::message;
use tamis::order;
use tamis::profile::{Overview, Plan};
use tamis::quotes::State;
use tamis::sample::{self, Dialect, Refusal, Sample};
use tamis::synth::Ledger;
use tamis::text::Encoding;
use tamis::worker::{Mask, Range, Worker};

#[derive(Default)]
struct Session {
    input: Vec<u8>,
    output: Vec<u8>,
    worker: Worker,
    keyer: Option<Keyer>,
    sample: Option<Sample>,
    /// Of the whole table, then of the records that a filter keeps.
    overviews: [Option<Overview>; 2],
    block: Vec<u8>,
}

thread_local! {
    static SESSION: RefCell<Session> = RefCell::default();
}

fn with<T>(action: impl FnOnce(&mut Session) -> T) -> T {
    SESSION.with(|session| action(&mut session.borrow_mut()))
}

impl Session {
    fn text(&self, len: usize) -> Option<&str> {
        str::from_utf8(self.input.get(..len)?).ok()
    }

    fn words(&self, from: usize, count: usize) -> impl Iterator<Item = u64> {
        let bytes = &self.input[from..][..count * 8];
        bytes.as_chunks().0.iter().map(|word| u64::from_le_bytes(*word))
    }

    fn numbers(&self, from: usize, count: usize) -> impl Iterator<Item = u32> {
        let bytes = &self.input[from..][..count * 4];
        bytes.as_chunks().0.iter().map(|number| u32::from_le_bytes(*number))
    }

    fn show(&mut self, bytes: impl Into<Vec<u8>>) {
        self.output = bytes.into();
    }
}

/// Words of the keys that settle ties between texts.
const DEEPER_WORDS: usize = 4;

fn encoding(number: u32) -> Encoding {
    if number == 1 { Encoding::Windows1252 } else { Encoding::Utf8 }
}

/// Room for a message of `len` bytes.
#[unsafe(no_mangle)]
pub extern "C" fn input(len: usize) -> *mut u8 {
    with(|session| {
        if session.input.len() < len {
            session.input.resize(len, 0);
        }
        session.input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pointer() -> *const u8 {
    with(|session| session.output.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn length() -> usize {
    with(|session| session.output.len())
}

// Opening a file.

/// Guesses the dialect from the first bytes of the file, given as input. The
/// result holds the delimiter in its first byte, then three bits for the
/// encoding, the header and the mark. -1 for UTF-16, -2 for a binary file.
#[unsafe(no_mangle)]
pub extern "C" fn guess(len: usize) -> i32 {
    with(|session| match sample::dialect(&session.input[..len]) {
        Ok(Dialect { delimiter, encoding, mark, header }) => {
            i32::from(delimiter) | (encoding as i32) << 8 | i32::from(header) << 9 | i32::from(mark > 0) << 10
        }
        Err(Refusal::Utf16) => -1,
        Err(Refusal::Binary) => -2,
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn sample_start(delimiter: u8, windows: u32, columns: usize) {
    let dialect = Dialect { delimiter, encoding: encoding(windows), mark: 0, header: false };
    with(|session| session.sample = Some(Sample::new(dialect, columns)));
}

/// Adds an excerpt of the file, given as input.
#[unsafe(no_mangle)]
pub extern "C" fn sample_add(len: usize) {
    with(|session| {
        if let Some(sample) = &mut session.sample {
            sample.add(&session.input[..len]);
        }
    });
}

/// Shows the plans drawn from the sample, and forgets it.
#[unsafe(no_mangle)]
pub extern "C" fn show_plans() {
    with(|session| {
        let plans = session.sample.take().map_or_else(Vec::new, |sample| sample.plans());
        session.show(Plan::write_all(&plans));
    });
}

// Tasks. The functions that read a message return 0 when it makes no sense.

/// The input holds the rules.
#[unsafe(no_mangle)]
pub extern "C" fn configure(len: usize, delimiter: u8, windows: u32) -> u32 {
    with(|session| {
        let recipe = session.text(len).and_then(Recipe::parse);
        let valid = recipe.is_some();
        session.worker.configure(delimiter, encoding(windows), recipe.unwrap_or_default());
        valid.into()
    })
}

/// The input holds the plans.
#[unsafe(no_mangle)]
pub extern "C" fn task_profile(len: usize) -> u32 {
    with(|session| {
        let plans = Plan::read_all(&session.input[..len]);
        session.worker.profile(plans.as_deref().unwrap_or(&[]));
        plans.is_some().into()
    })
}

/// The input holds the conditions.
#[unsafe(no_mangle)]
pub extern "C" fn task_filter(len: usize) -> u32 {
    with(|session| {
        let filter = session.text(len).and_then(Filter::parse);
        let valid = filter.is_some();
        session.worker.filter(filter.unwrap_or_default());
        valid.into()
    })
}

/// The input holds the description of the keys. Texts are taken from `depth`
/// keys further. Returns the number of words per key.
#[unsafe(no_mangle)]
pub extern "C" fn task_keys(len: usize, depth: usize, sorted: u32) -> usize {
    with(|session| {
        let Some(mut keyer) = session.text(len).and_then(Keyer::parse) else { return 0 };
        for _ in 0..depth {
            keyer = keyer.deeper(DEEPER_WORDS);
        }
        let words = keyer.words();
        session.keyer = Some(keyer.clone());
        session.worker.keys(keyer, sorted == 1);
        words
    })
}

/// Bounds of the keys wanted from the next stretches, as words: those of the
/// key, then the number of the record. Zero words is no bound.
#[unsafe(no_mangle)]
pub extern "C" fn restrict(floor: usize, ceiling: usize) {
    with(|session| {
        let bound = |from, words| (words > 0).then(|| session.words(from, words).collect());
        let range = Range { floor: bound(0, floor), ceiling: bound(8 * floor, ceiling) };
        session.worker.restrict(range);
    });
}

/// Counts what the rules would change. Writes the new file as well if `to` is
/// a delimiter, and the journal if the input holds the names of the columns.
#[unsafe(no_mangle)]
pub extern "C" fn task_clean(len: usize, to: u8, windows_line_ends: u32, first_row: u32) {
    with(|session| {
        let from = session.worker.delimiter();
        let names = session.text(len).filter(|names| !names.is_empty());
        let journal = names.map(|names| Names {
            columns: names.split(message::FIELD).map(str::to_owned).collect(),
            first_row,
        });
        let format = (to != 0).then_some(Format { from, to, windows_line_ends: windows_line_ends == 1 });
        session.worker.clean(format, journal);
    });
}

/// The input holds the numbers of the records to show, in increasing order.
#[unsafe(no_mangle)]
pub extern "C" fn task_show(count: usize, longest: usize) {
    with(|session| {
        let wanted = session.numbers(0, count).collect();
        session.worker.show(wanted, longest);
    });
}

// Reading a stretch.

/// Room for the first `len` bytes of a stretch.
#[unsafe(no_mangle)]
pub extern "C" fn first_room(len: usize) -> *mut u8 {
    with(|session| session.worker.first_room(len).as_mut_ptr())
}

/// Room for `len` more bytes.
#[unsafe(no_mangle)]
pub extern "C" fn room(len: usize) -> *mut u8 {
    with(|session| session.worker.reader.room(len).as_mut_ptr())
}

/// Where the first `len` bytes lead: two bits for each of the four states they
/// may start in. Above these eight bits, one more than the number of bytes
/// after which the state is certain, or zero if it never is.
#[unsafe(no_mangle)]
pub extern "C" fn survey(len: usize) -> f64 {
    with(|session| {
        let survey = session.worker.survey(len);
        let certain = survey.certain_from.map_or(0.0, |from| from as f64 + 1.0);
        f64::from(survey.passage.to_bits()) + 256.0 * certain
    })
}

/// Starts on the stretch in the room. The input holds a mask of `mask` bytes:
/// the only records to take if `only` is 1, otherwise those to leave out.
/// Returns 0 if `entry` is not a state.
#[unsafe(no_mangle)]
pub extern "C" fn begin(entry: u8, owned: f64, base: u32, mask: usize, only: u32) -> u32 {
    with(|session| {
        let Some(entry) = State::from_index(entry) else { return 0 };
        let mask = Mask { bits: session.input[..mask].to_vec(), only: only == 1 };
        session.worker.begin(entry, owned as u64, base, mask);
        1
    })
}

/// Reads the `len` bytes written in the room. Returns 1 if more are needed.
#[unsafe(no_mangle)]
pub extern "C" fn advance(len: usize, last: u32) -> u32 {
    with(|session| session.worker.advance(len, last == 1).into())
}

#[unsafe(no_mangle)]
pub extern "C" fn in_quotes() -> u32 {
    with(|session| session.worker.reader.in_quotes().into())
}

#[unsafe(no_mangle)]
pub extern "C" fn records() -> u32 {
    with(|session| session.worker.records())
}

// Results.

fn little_endian(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

fn little_endian_words(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn show_marks() {
    with(|session| {
        let marks = little_endian(session.worker.marks());
        session.show(marks);
    });
}

/// Shows the mask of the records found, and returns their number.
#[unsafe(no_mangle)]
pub extern "C" fn show_found() -> u32 {
    with(|session| {
        let (found, count) = session.worker.found();
        let found = found.to_vec();
        session.show(found);
        count
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn show_keys() {
    with(|session| {
        let keys = little_endian_words(session.worker.keyed().0);
        session.show(keys);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn show_key_records() {
    with(|session| {
        let records = little_endian(session.worker.keyed().1);
        session.show(records);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn show_cleaned() {
    with(|session| {
        let text = session.worker.cleaned().0.to_vec();
        session.show(text);
    });
}

/// End of each record in the new text.
#[unsafe(no_mangle)]
pub extern "C" fn show_ends() {
    with(|session| {
        let ends = little_endian(session.worker.cleaned().1);
        session.show(ends);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn show_journal() {
    with(|session| {
        let journal = session.worker.logged().0.to_vec();
        session.show(journal);
    });
}

/// Three doubles per record to copy: its place among those written, its start
/// and its end in the stretch.
#[unsafe(no_mangle)]
pub extern "C" fn show_copies() {
    with(|session| {
        let copies = session.worker.logged().1;
        let numbers = copies.iter().flat_map(|copy| [copy.index as f64, copy.from as f64, copy.to as f64]);
        let bytes: Vec<u8> = numbers.flat_map(f64::to_le_bytes).collect();
        session.show(bytes);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn show_tallies() {
    with(|session| {
        let tallies = session.worker.tallies();
        session.show(tallies);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn show_records() {
    with(|session| {
        let records = session.worker.shown();
        session.show(records);
    });
}

/// What this worker gathered, for [`absorb`].
#[unsafe(no_mangle)]
pub extern "C" fn show_profile() {
    with(|session| {
        let profile = session.worker.profiled();
        session.show(profile);
    });
}

/// Counts so far, as doubles: records, then for each column the empty cells and
/// the bars of its histogram.
#[unsafe(no_mangle)]
pub extern "C" fn show_progress() {
    with(|session| {
        let progress = session.worker.profile_so_far().map_or_else(Vec::new, |profile| profile.progress());
        let bytes: Vec<u8> = progress.into_iter().flat_map(f64::to_le_bytes).collect();
        session.show(bytes);
    });
}

// Putting together what the workers gathered.

/// The input holds the plans. There is room for two overviews.
#[unsafe(no_mangle)]
pub extern "C" fn overview(which: usize, len: usize) -> u32 {
    with(|session| {
        let plans = Plan::read_all(&session.input[..len]);
        session.overviews[which] = plans.as_ref().map(|plans| Overview::new(plans, session.worker.view()));
        plans.is_some().into()
    })
}

/// The input holds what [`show_profile`] gave in another module.
#[unsafe(no_mangle)]
pub extern "C" fn absorb(which: usize, len: usize) -> u32 {
    with(|session| {
        let absorbed =
            session.overviews[which].as_mut().and_then(|overview| overview.absorb(&session.input[..len]));
        absorbed.is_some().into()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn show_overview(which: usize) {
    with(|session| {
        let description = session.overviews[which].as_ref().map_or_else(String::new, Overview::describe);
        session.show(description);
    });
}

/// Shows the ranks of the values of a column as `hash:rank`, separated by unit
/// separators, which is what a [`Keyer`] reads. Returns 0 if its values are not
/// all known.
#[unsafe(no_mangle)]
pub extern "C" fn show_ranks(column: usize) -> u32 {
    with(|session| {
        let summary = session.overviews[0].as_ref().and_then(|overview| overview.columns().get(column));
        let Some(ranks) = summary.and_then(|summary| summary.ranks()) else { return 0 };
        let text: Vec<String> = ranks.iter().map(|(hash, rank)| format!("{hash:x}:{rank}")).collect();
        session.show(text.join("\u{1f}"));
        1
    })
}

/// Bytes shared by all the texts of a column at their beginning.
#[unsafe(no_mangle)]
pub extern "C" fn shared(column: usize) -> usize {
    with(|session| {
        let summary = session.overviews[0].as_ref().and_then(|overview| overview.columns().get(column));
        summary.map_or(0, |summary| summary.shared())
    })
}

/// Sorts `count` records by their keys. The input holds the key that comes
/// before them if `after` is 1, then the keys, then the numbers of the records.
/// Shows the numbers in order, then one bit per record that has the same key as
/// the one before it, and for texts that go on past their key.
#[unsafe(no_mangle)]
pub extern "C" fn sort(words: usize, count: usize, after: u32) {
    with(|session| {
        let before = (after == 1).then(|| session.words(0, words).collect::<Vec<_>>());
        let from = if after == 1 { words * 8 } else { 0 };
        let keys = session.words(from, words * count);
        let records = session.numbers(from + words * count * 8, count);
        let keyer = session.keyer.as_ref();
        let mut sorted = Vec::with_capacity(count * 4 + count.div_ceil(8));
        let mut ties = vec![0u8; count.div_ceil(8)];
        order::sort(words, keys, records, before.as_deref(), |record, key, same| {
            let index = sorted.len() / 4;
            sorted.extend_from_slice(&record.to_le_bytes());
            let open = keyer.is_none_or(|keyer| !keyer.is_text() || keyer.goes_on(key[words - 1]));
            ties[index / 8] |= u8::from(same && open) << (index % 8);
        });
        sorted.extend_from_slice(&ties);
        session.show(sorted);
    });
}

// The file that does not exist.

/// Size of the ledger closest to the one asked for.
#[unsafe(no_mangle)]
pub extern "C" fn ledger_size(size: f64) -> f64 {
    Ledger::new(size as u64).size() as f64
}

/// Writes a part of the ledger at `place`, which is a room given for `len`
/// bytes or more.
///
/// # Safety
///
/// `place` must come from [`input`], [`first_room`] or [`room`], with no other
/// call in between.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ledger_write(size: f64, offset: f64, place: *mut u8, len: usize) {
    // SAFETY: the caller has just received this room from the module. The
    // session is not borrowed while the slice is alive, except for `block`,
    // which is another allocation.
    let out = unsafe { core::slice::from_raw_parts_mut(place, len) };
    with(|session| Ledger::new(size as u64).read(offset as u64, out, &mut session.block));
}
