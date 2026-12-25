//! What a cell holds: a number, a date, an address, a text.

use crate::date;
use crate::number::{self, Comma, Plain, is_space};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Empty = 0,
    Integer = 1,
    /// A number with a point, or with an exponent.
    Decimal = 2,
    /// A number that has to be rewritten to be read by a program: `1 234,56 €`.
    Amount = 3,
    /// Digits that start with a zero, or too many to be a quantity.
    Code = 4,
    Date = 5,
    Boolean = 6,
    Email = 7,
    Text = 8,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Empty,
        Kind::Integer,
        Kind::Decimal,
        Kind::Amount,
        Kind::Code,
        Kind::Date,
        Kind::Boolean,
        Kind::Email,
        Kind::Text,
    ];

    pub fn is_number(self) -> bool {
        matches!(self, Kind::Integer | Kind::Decimal | Kind::Amount)
    }

    pub fn name(self) -> &'static str {
        const NAMES: [&str; 9] =
            ["empty", "integer", "decimal", "amount", "code", "date", "boolean", "email", "text"];
        NAMES[self as usize]
    }

    /// Whether a cell of kind `cell` is in its place in a column of this kind.
    pub fn includes(self, cell: Kind) -> bool {
        match (self, cell) {
            (_, Kind::Empty) | (Kind::Text, _) => true,
            (Kind::Decimal, Kind::Integer) | (Kind::Code, Kind::Integer) => true,
            (Kind::Amount, _) => cell.is_number(),
            _ => self == cell,
        }
    }
}

/// How the ambiguous cells of a column are to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Habits {
    pub comma: Comma,
    pub order: date::Order,
}

/// Remarks on the way a cell is written, one bit each.
pub mod remark {
    /// Spaces around the content.
    pub const PADDED: usize = 0;
    /// A number written as in English, as in French, or in a way that could be
    /// either.
    pub const ENGLISH: usize = 1;
    pub const FRENCH: usize = 2;
    pub const EITHER_NUMBER: usize = 3;
    /// A date that is not in the form of ISO 8601.
    pub const OTHER_DATE: usize = 4;
    pub const DAY_FIRST: usize = 5;
    pub const MONTH_FIRST: usize = 6;
    pub const EITHER_DATE: usize = 7;
    /// Capital letters in an e-mail address.
    pub const CAPITALS: usize = 8;
    /// Characters beyond ASCII, in UTF-8 or not.
    pub const UTF8: usize = 9;
    pub const NOT_UTF8: usize = 10;
    pub const COUNT: usize = 11;

    pub const NAMES: [&str; COUNT] = [
        "padded",
        "english",
        "french",
        "eitherNumber",
        "otherDate",
        "dayFirst",
        "monthFirst",
        "eitherDate",
        "capitals",
        "utf8",
        "notUtf8",
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub kind: Kind,
    /// Value of a number, or seconds since 1970 for a date.
    pub number: f64,
    /// Bits numbered by [`remark`].
    pub remarks: u16,
}

pub fn read(text: &str, habits: Habits) -> Reading {
    let inside = text.trim_matches(is_space);
    let padded = u16::from(inside.len() < text.len()) << remark::PADDED;
    let reading = |kind, number, remarks: u16| Reading { kind, number, remarks: remarks | padded };
    let bytes = inside.as_bytes();
    let Some(&first) = bytes.first() else { return reading(Kind::Empty, f64::NAN, 0) };

    // Digits, signs, a parenthesis, currencies; ASCII letters go past at once,
    // except for the initials of CHF, EUR, GBP and USD.
    let could_be_number = !first.is_ascii_alphabetic() || matches!(first, b'C' | b'E' | b'G' | b'U');
    if could_be_number {
        match number::plain(bytes) {
            Some((Plain::Integer, value)) => return reading(Kind::Integer, value, 0),
            Some((Plain::Decimal, value)) => {
                let english = u16::from(bytes.contains(&b'.')) << remark::ENGLISH;
                return reading(Kind::Decimal, value, english);
            }
            Some((Plain::Code, _)) => return reading(Kind::Code, f64::NAN, 0),
            None => {}
        }
        if let Some(amount) = number::read(inside, habits.comma) {
            let evidence = match amount.evidence {
                number::Evidence::None => 0,
                number::Evidence::English => 1 << remark::ENGLISH,
                number::Evidence::French => 1 << remark::FRENCH,
                number::Evidence::Either => 1 << remark::EITHER_NUMBER,
            };
            return reading(Kind::Amount, amount.value(), evidence);
        }
    }
    if let Some(date) = date::read(inside, habits.order) {
        let evidence = match date.evidence {
            date::Evidence::None => 0,
            date::Evidence::DayFirst => 1 << remark::DAY_FIRST,
            date::Evidence::MonthFirst => 1 << remark::MONTH_FIRST,
            date::Evidence::Either => 1 << remark::EITHER_DATE,
        };
        return reading(Kind::Date, date.seconds(), evidence | u16::from(!date.iso) << remark::OTHER_DATE);
    }
    if is_boolean(bytes) {
        return reading(Kind::Boolean, f64::NAN, 0);
    }
    if is_email(inside) {
        let capitals = bytes.iter().any(u8::is_ascii_uppercase);
        return reading(Kind::Email, f64::NAN, u16::from(capitals) << remark::CAPITALS);
    }
    reading(Kind::Text, f64::NAN, 0)
}

fn is_boolean(text: &[u8]) -> bool {
    const WORDS: [&[u8]; 8] = [b"true", b"false", b"yes", b"no", b"oui", b"non", b"vrai", b"faux"];
    text.len() <= 5 && WORDS.iter().any(|word| word.eq_ignore_ascii_case(text))
}

/// One at sign, something before it, a domain with a point inside after it, and
/// no space or quote anywhere. Whether the address exists is another matter.
pub fn is_email(text: &str) -> bool {
    const ORDINARY: u8 = 0;
    const POINT: u8 = 1;
    const SIGN: u8 = 2;
    const FORBIDDEN: u8 = 3;
    const CLASSES: [u8; 256] = {
        let mut classes = [ORDINARY; 256];
        let mut byte = 0;
        while byte <= b' ' {
            classes[byte as usize] = FORBIDDEN;
            byte += 1;
        }
        let mut forbidden: &[u8] = b"\",;<>\x7f";
        while let [byte, rest @ ..] = forbidden {
            classes[*byte as usize] = FORBIDDEN;
            forbidden = rest;
        }
        classes[b'.' as usize] = POINT;
        classes[b'@' as usize] = SIGN;
        classes
    };
    // As if a point came first, since a name does not start with one.
    let (mut previous, mut sign, mut points) = (POINT, false, 0);
    for byte in text.bytes() {
        let class = CLASSES[usize::from(byte)];
        if class != ORDINARY {
            // Neither an empty name nor an empty label.
            if previous != ORDINARY || class == FORBIDDEN || class == SIGN && sign {
                return false;
            }
            sign |= class == SIGN;
            points += u32::from(class == POINT && sign);
        }
        previous = class;
    }
    points > 0 && previous == ORDINARY && (text.is_ascii() || !text.contains(char::is_whitespace))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        for (text, kind) in [
            ("", Kind::Empty),
            (" \u{a0} ", Kind::Empty),
            ("42", Kind::Integer),
            ("-3.5", Kind::Decimal),
            ("1e-7", Kind::Decimal),
            ("1 234,56 €", Kind::Amount),
            ("CHF 12", Kind::Amount),
            ("06000", Kind::Code),
            ("2021-04-03", Kind::Date),
            ("3 avril 2021", Kind::Date),
            ("March 3, 2021", Kind::Date),
            ("Oui", Kind::Boolean),
            ("Claire@example.test", Kind::Email),
            ("claire@example", Kind::Text),
            ("claire@@example.test", Kind::Text),
            ("claire.@example.test", Kind::Text),
            ("claire@.test", Kind::Text),
            ("claire@example.test.", Kind::Text),
            ("@example.test", Kind::Text),
            ("élodie@exemple.test", Kind::Email),
            ("Claire Dubois <claire@example.test>", Kind::Text),
            ("12 rue des Lilas", Kind::Text),
            ("Carcassonne", Kind::Text),
            ("+", Kind::Text),
        ] {
            assert_eq!(read(text, Habits::default()).kind, kind, "{text:?}");
        }
    }

    #[test]
    fn remarks() {
        let remarks = |text| read(text, Habits::default()).remarks;
        assert_eq!(remarks(" 42"), 1 << remark::PADDED);
        assert_eq!(remarks("1,234"), 1 << remark::EITHER_NUMBER);
        assert_eq!(remarks("12,50"), 1 << remark::FRENCH);
        assert_eq!(remarks("12.50"), 1 << remark::ENGLISH);
        assert_eq!(remarks("13/04/2021"), 1 << remark::DAY_FIRST | 1 << remark::OTHER_DATE);
        assert_eq!(remarks("2021-04-13"), 0);
        assert_eq!(remarks("Claire@example.test"), 1 << remark::CAPITALS);
    }
}
