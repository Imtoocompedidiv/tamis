//! Profile of a table: one [`Column`] per field of the header.

use crate::bytes::{Reader, Writer};
use crate::column::{Column, Summary};
use crate::date::Order;
use crate::json::Json;
use crate::number::Comma;
use crate::records::{Batch, content};
use crate::scale::Scale;
use crate::text::Encoding;
use crate::value::{Habits, Kind};
use crate::view::{Scratch, View};

/// What the sample decided for a column.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plan {
    pub scale: Option<Scale>,
    pub habits: Habits,
}

impl Plan {
    /// Plans travel from the thread that sampled the file to the others.
    pub fn write_all(plans: &[Plan]) -> Vec<u8> {
        let mut out = Writer::default();
        for plan in plans {
            out.number(u64::from(plan.habits.comma == Comma::Decimal));
            out.number(u64::from(plan.habits.order == Order::MonthFirst));
            let scale = plan.scale.unwrap_or(Scale { low: 0.0, step: 0.0, bars: 0 });
            out.float(scale.low);
            out.float(scale.step);
            out.number(scale.bars.into());
        }
        out.0
    }

    pub fn read_all(message: &[u8]) -> Option<Vec<Plan>> {
        let mut input = Reader(message);
        let mut plans = Vec::new();
        while !input.0.is_empty() {
            let comma = if input.number()? == 1 { Comma::Decimal } else { Comma::Grouping };
            let order = if input.number()? == 1 { Order::MonthFirst } else { Order::DayFirst };
            let scale =
                Scale { low: input.float()?, step: input.float()?, bars: input.number()?.try_into().ok()? };
            plans.push(Plan { scale: (scale.bars > 0).then_some(scale), habits: Habits { comma, order } });
        }
        Some(plans)
    }
}

#[derive(Default)]
pub struct Profile {
    columns: Vec<Column>,
    shape: Shape,
}

/// Records whose number of fields is not that of the header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub records: u64,
    pub short: u64,
    pub long: u64,
}

impl Profile {
    pub fn new(plans: &[Plan], view: &View) -> Self {
        Self {
            columns: plans.iter().zip(encodings(view)).map(Column::from).collect(),
            shape: Shape::default(),
        }
    }

    /// Goes through the batch column by column, which keeps a single table of
    /// frequent values in the cache and meets similar cells in a row. `kept`
    /// tells which records count.
    pub fn batch(&mut self, batch: &Batch, view: &View, kept: impl Fn(usize) -> bool) {
        let (mut bytes, mut scratch) = (Vec::new(), Scratch::default());
        for (index, column) in self.columns.iter_mut().enumerate() {
            let cleaned = view.recipe.touches(index);
            for (number, record) in batch.records().enumerate() {
                if !kept(number) {
                    continue;
                }
                if cleaned {
                    if let Some(text) = view.cell(&record, index, &mut scratch) {
                        column.add(text.as_bytes());
                    }
                } else if let Some(raw) = record.raw(index) {
                    column.add(content(raw, &mut bytes));
                }
            }
        }
        for (_, record) in batch.records().enumerate().filter(|(number, _)| kept(*number)) {
            self.shape.records += 1;
            self.shape.short += u64::from(record.len() < self.columns.len());
            self.shape.long += u64::from(record.len() > self.columns.len());
        }
    }

    /// Counts so far, for a page that shows them while the file is read.
    pub fn progress(&self) -> Vec<f64> {
        let mut out = vec![self.shape.records as f64];
        for column in &self.columns {
            let totals = column.totals();
            out.push(totals.of(Kind::Empty) as f64);
            out.extend(totals.bars.iter().map(|count| *count as f64));
        }
        out
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Writer::default();
        for count in [self.shape.records, self.shape.short, self.shape.long] {
            out.number(count);
        }
        self.columns.iter().for_each(|column| column.write(&mut out));
        out.0
    }
}

/// Encoding of the cells of each column: what the rules give is always UTF-8.
fn encodings(view: &View) -> impl Iterator<Item = Encoding> {
    (0..).map(|column| if view.recipe.touches(column) { Encoding::Utf8 } else { view.encoding })
}

/// Profiles of several workers put together.
pub struct Overview {
    columns: Vec<Summary>,
    shape: Shape,
}

impl Overview {
    pub fn new(plans: &[Plan], view: &View) -> Self {
        Self {
            columns: plans.iter().zip(encodings(view)).map(Summary::from).collect(),
            shape: Shape::default(),
        }
    }

    /// Adds what [`Profile::write`] gave, with the same plans. `None` if the
    /// message is damaged.
    pub fn absorb(&mut self, message: &[u8]) -> Option<()> {
        let mut input = Reader(message);
        self.shape.records += input.number()?;
        self.shape.short += input.number()?;
        self.shape.long += input.number()?;
        self.columns.iter_mut().try_for_each(|column| column.absorb(&mut input))
    }

    pub fn columns(&self) -> &[Summary] {
        &self.columns
    }

    pub fn describe(&self) -> String {
        let mut json = Json::default();
        json.object(|json| {
            json.key("records").count(self.shape.records);
            json.key("short").count(self.shape.short);
            json.key("long").count(self.shape.long);
            json.key("columns").array(|json| {
                self.columns.iter().for_each(|column| column.describe(json));
            });
        });
        json.finish()
    }
}
