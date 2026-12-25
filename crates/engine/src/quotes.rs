//! Which bytes are between quotes, and how to find out from the middle of a
//! file.
//!
//! The grammar is the one shared by Python's `csv` module and the Rust crate
//! of the same name: RFC 4180, plus a meaning for every malformed file. A quote
//! opens a field only as its first byte. Elsewhere in a field without quotes it
//! is an ordinary character. After a closing quote, a second quote stands for
//! one quote and the field goes on; any other text is added to the field as is.
//!
//! For the structure of the file, this grammar is an automaton with three
//! states: a quote opens a field (`Between` and `Open`), a quote is a character
//! (`Plain`), a quote closes a field (`Quoted`). The byte after a closing quote
//! is in the same situation as the first byte of a field, because a quote there
//! opens the field again.

use crate::masks::{self, Masks};

/// What precedes a byte, as far as the structure is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum State {
    /// The start of the file or a line end. The next byte that is not a line
    /// end starts a record.
    Between = 0,
    /// A delimiter or a closing quote.
    Open = 1,
    /// A field without quotes, or text after a closing quote.
    Plain = 2,
    /// The inside of a quoted field.
    Quoted = 3,
}

impl State {
    pub const ALL: [State; 4] = [State::Between, State::Open, State::Plain, State::Quoted];

    pub fn from_index(index: u8) -> Option<Self> {
        Self::ALL.get(usize::from(index)).copied()
    }
}

/// Follows the state block after block.
#[derive(Clone, Copy, Debug)]
pub struct Tracker {
    /// 1 between quotes, otherwise 0.
    inside: u64,
    /// 1 if a quote coming next would open a field, otherwise 0.
    opens: u64,
}

impl Tracker {
    pub fn new(state: State) -> Self {
        Self {
            inside: u64::from(state == State::Quoted),
            opens: u64::from(matches!(state, State::Between | State::Open)),
        }
    }

    pub fn is_inside(&self) -> bool {
        self.inside == 1
    }

    /// Mask of the bytes between quotes, among the first `len` of a block.
    /// The opening quote is in the mask, the closing one is not.
    #[inline(always)]
    pub fn step(&mut self, masks: &Masks, len: usize) -> u64 {
        let separator = masks.separator();
        let mut inside = self.inside.wrapping_neg();
        let mut marks = separator;
        if masks.quote != 0 {
            // As long as each opening quote follows a separator or a closing
            // quote, quotes simply alternate and a parity tells where they lead.
            let alternating = masks::prefix_xor(masks.quote) ^ inside;
            let openings = masks.quote & alternating;
            let allowed = (separator | masks.quote) << 1 | self.opens;
            if openings & !allowed == 0 {
                inside = alternating;
                marks |= masks.quote;
            } else {
                let stray;
                (inside, stray) = self.walk(masks.quote, separator);
                marks |= masks.quote & !stray;
            }
        }
        self.inside = inside >> (len - 1) & 1;
        self.opens = (marks & !inside) >> (len - 1) & 1;
        inside
    }

    /// The same mask, one quote at a time, with the mask of the quotes that are
    /// ordinary characters. Only blocks with such a quote come here.
    #[cold]
    fn walk(&self, quote: u64, separator: u64) -> (u64, u64) {
        let mut inside = self.inside.wrapping_neg();
        let mut stray = 0;
        let mut quotes = quote;
        while quotes != 0 {
            let bit = quotes & quotes.wrapping_neg();
            quotes ^= bit;
            let from_here = bit.wrapping_neg();
            if inside & bit != 0 {
                inside &= !from_here;
            } else if ((separator | quote & !stray) << 1 | self.opens) & bit != 0 {
                inside |= from_here;
            } else {
                stray |= bit;
            }
        }
        (inside, stray)
    }
}

/// Where a stretch of the file leads, for each state it may start in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Passage([State; 4]);

impl Passage {
    pub fn exit(&self, entry: State) -> State {
        self.0[entry as usize]
    }

    /// The exit, if it is the same from everywhere.
    pub fn certain(&self) -> Option<State> {
        self.0.iter().all(|exit| *exit == self.0[0]).then_some(self.0[0])
    }

    pub fn to_bits(self) -> u8 {
        self.0.iter().rev().fold(0, |bits, exit| bits << 2 | *exit as u8)
    }
}

/// Result of [`survey`].
#[derive(Clone, Copy, Debug)]
pub struct Survey {
    pub passage: Passage,
    /// Offset from which the state no longer depends on what came before.
    pub certain_from: Option<usize>,
}

/// Follows the automaton through `bytes` from all its states at once.
///
/// The states usually meet after two quoted fields: in `,"a",`, whoever thought
/// to be outside quotes at the start is right, and whoever thought to be inside
/// finds a closing quote followed by a letter, then an ordinary quote, then a
/// comma. Both end up outside. From there on a single state is followed. Text
/// made only of quotes and separators, such as `","","`, never lets them meet.
/// The answer is then a function that must be applied to the state at the end
/// of the previous stretch.
pub fn survey(bytes: &[u8], delimiter: u8) -> Survey {
    let mut tracks = [State::Open, State::Plain, State::Quoted];
    let mut past = 0;
    for quote in masks::occurrences(bytes, b'"') {
        tracks = tracks.map(|state| after_quote(after_run(state, &bytes[past..quote], delimiter)));
        past = quote + 1;
        if tracks[0] == tracks[1] && tracks[1] == tracks[2] {
            let exit = follow(tracks[0], &bytes[past..], delimiter);
            return Survey { passage: Passage([exit; 4]), certain_from: Some(past) };
        }
    }
    if bytes.is_empty() {
        return Survey { passage: Passage(State::ALL), certain_from: None };
    }
    let [open, plain, quoted] = tracks.map(|state| after_run(state, &bytes[past..], delimiter));
    let passage = Passage([open, open, plain, quoted]);
    Survey { passage, certain_from: passage.certain().map(|_| bytes.len()) }
}

/// State at the end of `bytes`, from a known one.
pub fn follow(state: State, bytes: &[u8], delimiter: u8) -> State {
    let mut tracker = Tracker::new(state);
    masks::for_each_block(bytes, |block, _, len| {
        tracker.step(&Masks::of(block, delimiter), len);
    });
    match bytes.last() {
        None => state,
        _ if tracker.is_inside() => State::Quoted,
        Some(b'\n' | b'\r') => State::Between,
        _ if tracker.opens == 1 => State::Open,
        _ => State::Plain,
    }
}

/// State after a run of bytes without quotes.
fn after_run(state: State, run: &[u8], delimiter: u8) -> State {
    match run.last() {
        None => state,
        _ if state == State::Quoted => State::Quoted,
        Some(b'\n' | b'\r') => State::Between,
        Some(&last) if last == delimiter => State::Open,
        Some(_) => State::Plain,
    }
}

fn after_quote(state: State) -> State {
    match state {
        State::Between | State::Open => State::Quoted,
        State::Plain => State::Plain,
        State::Quoted => State::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The automaton, one byte at a time.
    fn next(state: State, byte: u8) -> State {
        match (state, byte) {
            (State::Quoted, b'"') => State::Open,
            (State::Quoted, _) => State::Quoted,
            (State::Plain, b'"') => State::Plain,
            (_, b'"') => State::Quoted,
            (_, b',') => State::Open,
            (_, b'\n' | b'\r') => State::Between,
            _ => State::Plain,
        }
    }

    /// Calls `each` with every text of `len` bytes made from `alphabet`.
    fn for_each_text(alphabet: &[u8], len: usize, mut each: impl FnMut(&[u8])) {
        let mut text = vec![alphabet[0]; len];
        for mut number in 0..alphabet.len().pow(len as u32) {
            for byte in &mut text {
                *byte = alphabet[number % alphabet.len()];
                number /= alphabet.len();
            }
            each(&text);
        }
    }

    #[test]
    fn survey_is_the_automaton_from_every_state() {
        for len in 0..=9 {
            for_each_text(b"a\",\n", len, |text| {
                let survey = survey(text, b',');
                for entry in State::ALL {
                    let exit = text.iter().fold(entry, |state, byte| next(state, *byte));
                    assert_eq!(survey.passage.exit(entry), exit, "{:?} from {entry:?}", text.escape_ascii());
                }
                assert_eq!(survey.certain_from.is_some(), survey.passage.certain().is_some());
            });
        }
    }

    #[test]
    fn tracker_is_the_automaton_across_blocks() {
        // Short patterns pushed against the end of a block, where the carries are.
        for shift in 50..64 {
            for_each_text(b"a\",\n", 7, |pattern| {
                let text = [&vec![b'a'; shift][..], pattern, b"a"].concat();
                for entry in State::ALL {
                    let mut tracker = Tracker::new(entry);
                    let mut state = entry;
                    masks::for_each_block(&text, |block, at, len| {
                        let inside = tracker.step(&Masks::of(block, b','), len);
                        for (i, byte) in text[at..at + len].iter().enumerate() {
                            state = next(state, *byte);
                            assert_eq!(inside >> i & 1 == 1, state == State::Quoted);
                        }
                    });
                }
            });
        }
    }

    #[test]
    fn two_ordinary_quoted_fields_settle_the_state() {
        assert_eq!(survey(b"x,\"a b\",\"c d\",", b',').certain_from, Some(9));
        assert_eq!(survey(b"height 6\" x", b',').passage.certain(), Some(State::Plain));
        assert_eq!(survey(b"\",\"\",\"", b',').certain_from, None);
        assert_eq!(survey(b"no quote at all, nothing", b',').certain_from, None);
    }
}
