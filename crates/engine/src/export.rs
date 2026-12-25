//! Writes the table back, rules applied.

use crate::clean::{Outcome, Recipe};
use crate::records::{Record, content};
use crate::text::{Encoding, decode};
use crate::view::View;

/// How the new file is written. The encoding is always UTF-8.
#[derive(Clone, Copy, Debug)]
pub struct Format {
    /// Delimiter of the file that is read.
    pub from: u8,
    pub to: u8,
    pub windows_line_ends: bool,
}

impl Format {
    pub fn end_line(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(if self.windows_line_ends { b"\r\n" } else { b"\n" });
    }
}

/// How the journal names rows and columns.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub columns: Vec<String>,
    /// Number of the first record of the file: a header is not a row.
    pub first_row: u32,
}

/// Counts and examples of what each rule did.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub changed: u64,
    pub unreadable: u64,
    /// A few cells, with the number of their record.
    pub examples: Vec<Example>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub record: u32,
    pub column: usize,
    pub before: String,
    /// `None` for a cell that the rule could not read.
    pub after: Option<String>,
}

/// Examples kept for each rule, changed and unreadable cells apart.
const EXAMPLES: usize = 5;

impl Tally {
    fn note(&mut self, outcome: Outcome, record: u32, column: usize, before: &str, after: &str) {
        let after = match outcome {
            Outcome::Same => return,
            Outcome::Changed => {
                self.changed += 1;
                Some(after)
            }
            Outcome::Unreadable => {
                self.unreadable += 1;
                None
            }
        };
        let alike = |example: &&Example| example.after.is_some() == after.is_some();
        // Different texts, otherwise the examples are all the same defect.
        if self.examples.iter().filter(alike).count() < EXAMPLES
            && !self.examples.iter().any(|example| example.before == before)
        {
            self.examples.push(Example {
                record,
                column,
                before: before.to_owned(),
                after: after.map(str::to_owned),
            });
        }
    }
}

/// Goes through records with the rules and writes them if asked to.
#[derive(Default)]
pub struct Cleaner {
    pub tallies: Vec<Tally>,
    bytes: Vec<u8>,
    decoded: String,
    text: String,
    spare: String,
}

impl Cleaner {
    pub fn new(recipe: &Recipe) -> Self {
        Self { tallies: vec![Tally::default(); recipe.len()], ..Self::default() }
    }

    /// Applies the rules to a record. With `out`, writes the new record and its
    /// line end there. With `journal`, writes one line per changed cell: number
    /// of the row, name of the column, text before, text after.
    pub fn record(
        &mut self,
        record: &Record,
        number: u32,
        view: &View,
        mut out: Option<(&mut Vec<u8>, &Format)>,
        mut journal: Option<(&mut Vec<u8>, &Names)>,
    ) {
        let line = out.as_ref().map_or(0, |(out, _)| out.len());
        for (column, raw) in record.raws().enumerate() {
            if let Some((out, format)) = &mut out
                && column > 0
            {
                out.push(format.to);
            }
            if !view.recipe.touches(column) {
                if let Some((out, format)) = &mut out {
                    self.copy(raw, view.encoding, format, out);
                }
                continue;
            }
            let original = decode(content(raw, &mut self.bytes), view.encoding, &mut self.decoded);
            self.text.clear();
            self.text.push_str(original);
            let mut changed = false;
            view.recipe.apply(column, &mut self.text, &mut self.spare, |rule, outcome, before, after| {
                changed |= outcome == Outcome::Changed;
                self.tallies[rule].note(outcome, number, column, before, after);
            });
            // A rule can undo what another one did.
            changed = changed && self.text != original;
            if let Some((journal, names)) = &mut journal
                && changed
            {
                journal.extend_from_slice(format!("{},", number + names.first_row).as_bytes());
                write_cell(names.columns.get(column).map_or("", String::as_str), b',', journal);
                journal.push(b',');
                write_cell(original, b',', journal);
                journal.push(b',');
                write_cell(&self.text, b',', journal);
                journal.push(b'\n');
            }
            if let Some((out, format)) = &mut out {
                if changed {
                    write_cell(&self.text, format.to, out);
                } else {
                    self.copy(raw, view.encoding, format, out);
                }
            }
        }
        if let Some((out, format)) = &mut out {
            // An empty line would not be read back as a record.
            if out.len() == line {
                out.extend_from_slice(b"\"\"");
            }
            format.end_line(out);
        }
    }

    /// Writes a cell that did not change, as it was whenever it can be.
    fn copy(&mut self, raw: &[u8], encoding: Encoding, format: &Format, out: &mut Vec<u8>) {
        let is_utf8 = raw.is_ascii() || (encoding == Encoding::Utf8 && str::from_utf8(raw).is_ok());
        if is_utf8 && (format.from == format.to || raw.is_empty()) && !is_unclosed(raw) {
            out.extend_from_slice(raw);
        } else {
            write_cell(decode(content(raw, &mut self.bytes), encoding, &mut self.spare), format.to, out);
        }
    }
}

/// Whether the file ends before the closing quote of this cell. Written as is,
/// it would swallow the line end added after it.
fn is_unclosed(raw: &[u8]) -> bool {
    let Some(mut rest) = raw.strip_prefix(b"\"") else { return false };
    loop {
        match rest.iter().position(|byte| *byte == b'"') {
            None => return true,
            Some(at) if rest.get(at + 1) == Some(&b'"') => rest = &rest[at + 2..],
            Some(_) => return false,
        }
    }
}

/// Quotes a text only if it needs it: a delimiter, a quote, a line end.
pub fn write_cell(text: &str, delimiter: u8, out: &mut Vec<u8>) {
    if !text.bytes().any(|byte| byte == delimiter || matches!(byte, b'"' | b'\n' | b'\r')) {
        out.extend_from_slice(text.as_bytes());
        return;
    }
    out.push(b'"');
    for byte in text.bytes() {
        if byte == b'"' {
            out.push(b'"');
        }
        out.push(byte);
    }
    out.push(b'"');
}
