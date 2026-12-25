//! Records that meet every condition of a filter.

use crate::date::Order;
use crate::message;
use crate::number::Comma;
use crate::records::{Batch, Record};
use crate::search::Needle;
use crate::value::{self, Habits, Kind};
use crate::view::{Scratch, View};

#[derive(Clone, Debug)]
pub enum Test {
    /// Regardless of capitals and accents.
    Contains(Needle),
    /// Exactly.
    Is(String),
    Empty,
    /// Numbers, or dates in seconds. Both ends are included.
    Between {
        low: f64,
        high: f64,
        dates: bool,
    },
    /// Cells out of place in a column of this kind.
    NotOf(Kind),
    /// Cells that got this remark, numbered as in [`value::remark`].
    Remark(usize),
    /// Records that do not have this number of fields.
    WidthOtherThan(usize),
}

#[derive(Clone, Debug)]
struct Condition {
    /// Without a column, one matching cell anywhere is enough.
    column: Option<usize>,
    /// Keeps the others instead.
    negated: bool,
    habits: Habits,
    test: Test,
}

#[derive(Clone, Debug, Default)]
pub struct Filter {
    conditions: Vec<Condition>,
}

impl Filter {
    /// One line per condition: `not` or nothing, the column or nothing, how to
    /// read its ambiguous numbers and dates, the name of the test, its operands.
    pub fn parse(message: &str) -> Option<Self> {
        let conditions = message::lines(message).map(|fields| parse(&fields)).collect::<Option<_>>()?;
        Some(Self { conditions })
    }

    /// Calls `each` with the number of every matching record of the batch.
    pub fn batch(&self, batch: &Batch, view: &View, scratch: &mut Scratch, mut each: impl FnMut(usize)) {
        let mut folded = Vec::new();
        for (index, record) in batch.records().enumerate() {
            let keep = |condition: &Condition| condition.holds(&record, view, scratch, &mut folded);
            if self.conditions.iter().all(keep) {
                each(index);
            }
        }
    }
}

impl Condition {
    fn holds(&self, record: &Record, view: &View, scratch: &mut Scratch, folded: &mut Vec<u8>) -> bool {
        if let Test::WidthOtherThan(width) = self.test {
            return (record.len() != width) != self.negated;
        }
        if let Test::Contains(needle) = &self.test {
            // Most records are settled by looking at them whole.
            let text = record.text();
            if view.recipe.is_empty()
                && needle.suits_raw_text()
                && text.is_ascii()
                && !needle.is_in_ascii(text)
            {
                return self.negated;
            }
        }
        let mut meets = |column| match view.cell(record, column, scratch) {
            Some(text) => self.meets(text, folded),
            // A missing cell is as good as an empty one.
            None => self.meets("", folded),
        };
        let found = match self.column {
            Some(column) => meets(column),
            None => (0..record.len()).any(meets),
        };
        found != self.negated
    }

    fn meets(&self, text: &str, folded: &mut Vec<u8>) -> bool {
        match &self.test {
            Test::Contains(needle) => needle.is_in(text, folded),
            Test::Is(expected) => text == expected,
            Test::Empty => text.trim_matches(crate::number::is_space).is_empty(),
            Test::Between { low, high, dates } => {
                let reading = value::read(text, self.habits);
                let kind = if *dates { reading.kind == Kind::Date } else { reading.kind.is_number() };
                kind && (*low..=*high).contains(&reading.number)
            }
            Test::NotOf(kind) => !kind.includes(value::read(text, self.habits).kind),
            Test::Remark(bit) => {
                *bit < value::remark::UTF8 && value::read(text, self.habits).remarks >> bit & 1 == 1
            }
            Test::WidthOtherThan(_) => false,
        }
    }
}

fn parse(fields: &[&str]) -> Option<Condition> {
    let [negated, column, habits, name, operands @ ..] = fields else { return None };
    let operand = |index: usize| operands.get(index).copied();
    let test = match *name {
        "contains" => Test::Contains(Needle::new(operand(0)?)),
        "is" => Test::Is(operand(0)?.to_owned()),
        "empty" => Test::Empty,
        "numbers" | "dates" => Test::Between {
            low: operand(0)?.parse().unwrap_or(f64::NEG_INFINITY),
            high: operand(1)?.parse().unwrap_or(f64::INFINITY),
            dates: *name == "dates",
        },
        "not-of" => Test::NotOf(Kind::ALL.into_iter().find(|kind| Some(kind.name()) == operand(0))?),
        "remark" => Test::Remark(value::remark::NAMES.iter().position(|name| Some(*name) == operand(0))?),
        "irregular" => Test::WidthOtherThan(operand(0)?.parse().ok()?),
        _ => return None,
    };
    let column = if column.is_empty() { None } else { Some(column.parse().ok()?) };
    Some(Condition { column, negated: *negated == "not", habits: parse_habits(habits), test })
}

/// `decimal` and `month`, either, both or none.
pub fn parse_habits(field: &str) -> Habits {
    Habits {
        comma: if field.contains("decimal") { Comma::Decimal } else { Comma::Grouping },
        order: if field.contains("month") { Order::MonthFirst } else { Order::DayFirst },
    }
}
