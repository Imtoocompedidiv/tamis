//! Everything a pass over the file gathers about one column.
//!
//! Most columns repeat themselves. Each cell is hashed and looked up in the
//! table of frequent values; only a value that is not there is examined, once,
//! and what was found out about it counts for all its occurrences.

use crate::bytes::{Reader, Writer};
use crate::date::Order;
use crate::distinct::Distinct;
use crate::frequent::{Facts, Frequent, Item, SHOWN, most_seen};
use crate::hash::hash;
use crate::json::Json;
use crate::number::Comma;
use crate::profile::Plan;
use crate::scale::COUNTS;
use crate::text::{self, Encoding};
use crate::value::{self, Kind, remark};

/// Values shown in the detail of a column.
const TOP: usize = 12;

#[derive(Clone, Copy)]
pub struct Totals {
    pub kinds: [u64; Kind::ALL.len()],
    pub remarks: [u64; remark::COUNT],
    pub bars: [u64; COUNTS],
    pub sum: f64,
}

impl Totals {
    const NOTHING: Self = Self { kinds: [0; 9], remarks: [0; remark::COUNT], bars: [0; COUNTS], sum: 0.0 };

    fn add(&mut self, facts: Facts, times: u64) {
        self.kinds[facts.kind as usize] += times;
        let mut remarks = facts.remarks;
        while remarks != 0 {
            self.remarks[remarks.trailing_zeros() as usize] += times;
            remarks &= remarks - 1;
        }
        if facts.kind.is_number() || facts.kind == Kind::Date {
            self.bars[usize::from(facts.bar)] += times;
        }
        if facts.kind.is_number() {
            self.sum += facts.number * times as f64;
        }
    }

    pub fn of(&self, kind: Kind) -> u64 {
        self.kinds[kind as usize]
    }

    pub fn cells(&self) -> u64 {
        self.kinds.iter().sum()
    }

    /// What the column holds: the narrowest kind that covers nine cells out of
    /// ten among those that are not empty.
    pub fn kind(&self) -> Kind {
        let filled = self.cells() - self.of(Kind::Empty);
        if filled == 0 {
            return Kind::Empty;
        }
        let covers = |kinds: &[Kind]| kinds.iter().map(|kind| self.of(*kind)).sum::<u64>() * 10 >= filled * 9;
        // A quantity never starts with a zero, so a few that do are enough to
        // tell postcodes from numbers.
        if self.of(Kind::Code) * 1000 >= filled && covers(&[Kind::Code, Kind::Integer]) {
            return Kind::Code;
        }
        let choices: [(Kind, &[Kind]); 6] = [
            (Kind::Integer, &[Kind::Integer]),
            (Kind::Decimal, &[Kind::Integer, Kind::Decimal]),
            (Kind::Amount, &[Kind::Integer, Kind::Decimal, Kind::Amount]),
            (Kind::Date, &[Kind::Date]),
            (Kind::Boolean, &[Kind::Boolean]),
            (Kind::Email, &[Kind::Email]),
        ];
        choices.into_iter().find(|(_, kinds)| covers(kinds)).map_or(Kind::Text, |(kind, _)| kind)
    }

    /// Cells that are neither empty nor of the kind of the column.
    pub fn exceptions(&self) -> u64 {
        Kind::ALL.iter().filter(|kind| !self.kind().includes(**kind)).map(|kind| self.of(*kind)).sum()
    }
}

/// Lowest and highest value, with the way they are written.
struct Extremes {
    lowest: Extreme,
    highest: Extreme,
}

/// Not a number until a value is met.
struct Extreme {
    value: f64,
    text: String,
}

impl Extremes {
    fn new() -> Self {
        let nothing = || Extreme { value: f64::NAN, text: String::new() };
        Self { lowest: nothing(), highest: nothing() }
    }

    #[inline]
    fn meet(&mut self, value: f64, text: &str) {
        if self.lowest.value.is_nan() || value < self.lowest.value {
            self.lowest.set(value, text);
        }
        if self.highest.value.is_nan() || value > self.highest.value {
            self.highest.set(value, text);
        }
    }

    fn sides(&self) -> [&Extreme; 2] {
        [&self.lowest, &self.highest]
    }
}

impl Extreme {
    /// The string is used again: in a file sorted by this column, each record
    /// has the highest value so far.
    fn set(&mut self, value: f64, text: &str) {
        self.value = value;
        self.text.clear();
        self.text.push_str(&text[..text.floor_char_boundary(SHOWN)]);
    }
}

pub struct Column {
    plan: Plan,
    encoding: Encoding,
    frequent: Frequent,
    distinct: Distinct,
    /// Totals of the values that have left the table.
    gone: Totals,
    numbers: Extremes,
    dates: Extremes,
    /// Beginning common to all the texts once folded, `None` before the first.
    /// It is useless to sort them by.
    shared: Option<Vec<u8>>,
    /// Bytes of the longest cell.
    longest: usize,
}

impl From<(&Plan, Encoding)> for Column {
    fn from((plan, encoding): (&Plan, Encoding)) -> Self {
        Self {
            plan: plan.clone(),
            encoding,
            frequent: Frequent::default(),
            distinct: Distinct::default(),
            gone: Totals::NOTHING,
            numbers: Extremes::new(),
            dates: Extremes::new(),
            shared: None,
            longest: 0,
        }
    }
}

impl Column {
    /// `cell` is the content of a cell, once its quotes have been read.
    #[inline]
    pub fn add(&mut self, cell: &[u8]) {
        let hash = hash(cell);
        if !self.frequent.count(hash) {
            self.examine(hash, cell);
        }
    }

    fn examine(&mut self, hash: u64, cell: &[u8]) {
        let mut scratch = String::new();
        let text = text::decode(cell, self.encoding, &mut scratch);
        let mut reading = value::read(text, self.plan.habits);
        if !cell.is_ascii() {
            let bit = if str::from_utf8(cell).is_ok() { remark::UTF8 } else { remark::NOT_UTF8 };
            reading.remarks |= 1 << bit;
        }
        if reading.kind.is_number() {
            self.numbers.meet(reading.number, text);
        } else if reading.kind == Kind::Date {
            self.dates.meet(reading.number, text);
        }
        if reading.kind != Kind::Empty && self.shared.as_ref().is_none_or(|shared| !shared.is_empty()) {
            self.share(text);
        }
        let bar = self.plan.scale.as_ref().map_or(0, |scale| scale.place(reading.number));
        let facts = Facts { kind: reading.kind, remarks: reading.remarks, bar, number: reading.number };
        self.longest = self.longest.max(cell.len());
        if reading.kind != Kind::Empty {
            self.distinct.insert(hash);
        }
        self.frequent.insert(hash, cell, facts, |facts, times| self.gone.add(facts, times));
    }

    /// Shortens the shared beginning to what this text has too. In most columns
    /// nothing is left of it after a few values.
    fn share(&mut self, text: &str) {
        if self.shared.as_ref().is_some_and(|shared| text.as_bytes().starts_with(shared)) {
            return;
        }
        let mut folded = Vec::new();
        text::fold(text, &mut folded);
        match &mut self.shared {
            None => self.shared = Some(folded),
            Some(shared) => {
                let mut same = shared.iter().zip(&folded).take_while(|(a, b)| a == b).count();
                // Not in the middle of a character.
                while shared.get(same).is_some_and(|byte| byte & 0xc0 == 0x80) {
                    same -= 1;
                }
                shared.truncate(same);
            }
        }
    }

    pub fn totals(&self) -> Totals {
        let mut totals = self.gone;
        for item in self.frequent.items() {
            totals.add(item.facts, item.seen);
        }
        totals
    }

    pub fn write(&self, out: &mut Writer) {
        // Sent as totals, so that the receiver has nothing left to evaluate.
        let totals = self.totals();
        for count in totals.kinds.iter().chain(&totals.remarks).chain(&totals.bars) {
            out.number(*count);
        }
        out.float(totals.sum);
        out.number(self.longest as u64);
        out.number(self.shared.is_some().into());
        out.bytes(self.shared.as_deref().unwrap_or(&[]));
        out.bytes(self.distinct.registers());
        for side in self.numbers.sides().into_iter().chain(self.dates.sides()) {
            out.float(side.value);
            out.bytes(side.text.as_bytes());
        }
        self.frequent.write(out);
    }

    fn absorb(&mut self, input: &mut Reader) -> Option<()> {
        let gone = &mut self.gone;
        for count in gone.kinds.iter_mut().chain(&mut gone.remarks).chain(&mut gone.bars) {
            *count += input.number()?;
        }
        gone.sum += input.float()?;
        self.longest = self.longest.max(input.size()?);
        if input.number()? == 1 {
            self.share(str::from_utf8(input.bytes()?).ok()?);
        } else {
            input.bytes()?;
        }
        self.distinct.merge(&Distinct::from_registers(input.bytes()?)?);
        for extremes in [&mut self.numbers, &mut self.dates] {
            for _ in 0..2 {
                let value = input.float()?;
                let text = str::from_utf8(input.bytes()?).ok()?;
                if !value.is_nan() {
                    extremes.meet(value, text);
                }
            }
        }
        self.frequent.absorb(input)
    }
}

/// Reports of several workers put together.
pub struct Summary {
    column: Column,
}

impl From<(&Plan, Encoding)> for Summary {
    fn from(plan: (&Plan, Encoding)) -> Self {
        Self { column: plan.into() }
    }
}

impl Summary {
    pub fn absorb(&mut self, input: &mut Reader) -> Option<()> {
        self.column.absorb(input)
    }

    pub fn totals(&self) -> &Totals {
        &self.column.gone
    }

    /// The values known, without the empty ones.
    fn values(&self) -> impl Iterator<Item = Item<'_>> {
        self.column.frequent.items().filter(|item| item.facts.kind != Kind::Empty)
    }

    /// Number of distinct values, and whether it is exact.
    pub fn distinct(&self) -> (f64, bool) {
        match self.column.frequent.is_exact() {
            true => (self.values().count() as f64, true),
            false => {
                // The estimate may exceed the number of cells there are.
                let filled = self.totals().cells() - self.totals().of(Kind::Empty);
                (self.column.distinct.estimate().round().min(filled as f64), false)
            }
        }
    }

    /// Bytes that all the texts have in common at their beginning.
    pub fn shared(&self) -> usize {
        self.column.shared.as_ref().map_or(0, Vec::len)
    }

    /// Rank of every value in the order of texts, by the hash of its content,
    /// if they are all known. Texts that differ only by capitals or accents
    /// have the same rank.
    pub fn ranks(&self) -> Option<Vec<(u64, u64)>> {
        let frequent = &self.column.frequent;
        if !frequent.is_exact() || self.column.longest > SHOWN {
            return None;
        }
        let mut scratch = String::new();
        let mut values: Vec<(Vec<u8>, u64)> = frequent
            .items()
            .map(|item| {
                let mut folded = Vec::new();
                text::fold(text::decode(item.text, self.column.encoding, &mut scratch), &mut folded);
                // The sort looks at the decoded text.
                (folded, hash(text::decode(item.text, self.column.encoding, &mut scratch).as_bytes()))
            })
            .collect();
        values.sort_unstable();
        let mut rank = 0;
        let mut ranks = Vec::with_capacity(values.len());
        for index in 0..values.len() {
            rank += u64::from(index > 0 && values[index].0 != values[index - 1].0);
            ranks.push((values[index].1, rank));
        }
        Some(ranks)
    }

    pub fn describe(&self, json: &mut Json) {
        let totals = self.totals();
        let kind = totals.kind();
        json.object(|json| {
            json.key("kind").string(kind.name());
            json.key("decimalComma").boolean(self.column.plan.habits.comma == Comma::Decimal);
            json.key("monthFirst").boolean(self.column.plan.habits.order == Order::MonthFirst);
            json.key("cells").count(totals.cells());
            json.key("empty").count(totals.of(Kind::Empty));
            json.key("exceptions").count(totals.exceptions());
            json.key("kinds").object(|json| {
                for kind in Kind::ALL {
                    json.key(kind.name()).count(totals.of(kind));
                }
            });
            json.key("remarks").object(|json| {
                for (name, count) in remark::NAMES.iter().zip(totals.remarks) {
                    json.key(name).count(count);
                }
            });
            let (distinct, exact) = self.distinct();
            json.key("distinct").number(distinct);
            json.key("exact").boolean(exact);
            json.key("longest").count(self.column.longest as u64);
            let extremes = if kind == Kind::Date { &self.column.dates } else { &self.column.numbers };
            for (name, side) in ["lowest", "highest"].into_iter().zip(extremes.sides()) {
                let json = json.key(name);
                if !side.value.is_nan() && (kind.is_number() || kind == Kind::Date) {
                    json.object(|json| {
                        json.key("value").number(side.value);
                        json.key("text").string(&side.text);
                    });
                } else {
                    json.null();
                }
            }
            let numbers: u64 =
                Kind::ALL.iter().filter(|kind| kind.is_number()).map(|kind| totals.of(*kind)).sum();
            json.key("mean").number(if kind.is_number() { totals.sum / numbers as f64 } else { f64::NAN });
            let json = json.key("histogram");
            match &self.column.plan.scale {
                Some(scale) => json.object(|json| {
                    json.key("bounds")
                        .array(|json| scale.bounds.iter().for_each(|bound| json.number(*bound)));
                    json.key("counts").array(|json| {
                        totals.bars[..scale.counts()].iter().for_each(|count| json.count(*count));
                    });
                }),
                None => json.null(),
            }
            json.key("top").array(|json| {
                for item in most_seen(self.values(), TOP) {
                    let mut scratch = String::new();
                    json.object(|json| {
                        json.key("text").string(text::decode(item.text, self.column.encoding, &mut scratch));
                        json.key("seen").count(item.seen);
                        json.key("atMost").count(item.at_most);
                    });
                }
            });
        });
    }
}
