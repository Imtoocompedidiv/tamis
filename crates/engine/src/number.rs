//! Numbers and amounts as people write them, in French and in English.

/// What a comma followed by exactly three digits means. `1,234` is a little
/// more than one in French and more than a thousand in English; nothing in the
/// cell itself can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Comma {
    #[default]
    Grouping,
    Decimal,
}

/// What the writing of a number says about the habits of its author.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    None,
    /// The point separates decimals, or commas separate thousands.
    English,
    /// The comma separates decimals.
    French,
    /// `1,234`.
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Currency {
    Euro,
    Dollar,
    Pound,
    Franc,
}

const CURRENCIES: &[(&str, Currency)] = &[
    ("€", Currency::Euro),
    ("EUR", Currency::Euro),
    ("$", Currency::Dollar),
    ("USD", Currency::Dollar),
    ("£", Currency::Pound),
    ("GBP", Currency::Pound),
    ("CHF", Currency::Franc),
];

/// A number written in the one form that every program reads: a sign if it is
/// negative, digits, and a point before the decimals. No digit is added, lost
/// or rounded.
#[derive(Clone, Copy, Debug)]
pub struct Number {
    text: [u8; Self::LONGEST],
    len: u8,
    pub evidence: Evidence,
    pub currency: Option<Currency>,
}

impl Number {
    const LONGEST: usize = 40;

    pub fn text(&self) -> &str {
        str::from_utf8(&self.text[..self.len.into()]).expect("ASCII")
    }

    pub fn value(&self) -> f64 {
        value(self.text().as_bytes())
    }

    fn push(&mut self, byte: u8) -> Option<()> {
        *self.text.get_mut(usize::from(self.len))? = byte;
        self.len += 1;
        Some(())
    }
}

/// Value of a number in its plain form.
pub fn value(text: &[u8]) -> f64 {
    // Below 2^53 and 10^22 both operands are exact, so the division rounds once.
    const POWERS: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17,
        1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    let (negative, digits) = match text {
        [b'-', rest @ ..] => (true, rest),
        _ => (false, text),
    };
    let (mut mantissa, mut decimals, mut in_decimals) = (0u64, 0, false);
    for byte in digits {
        match byte {
            b'0'..=b'9' if mantissa < 1 << 49 => {
                mantissa = mantissa * 10 + u64::from(byte - b'0');
                decimals += usize::from(in_decimals);
            }
            b'.' => in_decimals = true,
            _ => return str::from_utf8(text).ok().and_then(|text| text.parse().ok()).unwrap_or(f64::NAN),
        }
    }
    let size = match POWERS.get(decimals) {
        Some(power) => mantissa as f64 / power,
        None => return str::from_utf8(text).ok().and_then(|text| text.parse().ok()).unwrap_or(f64::NAN),
    };
    if negative { -size } else { size }
}

/// Reads an amount: `1 234,56 €`, `$1,234.56`, `(12.50)`, `CHF 1'234.50`.
/// Exponents are left to [`plain`], since no one writes amounts with them.
pub fn read(text: &str, comma: Comma) -> Option<Number> {
    let mut rest = text.trim_matches(is_space);
    let mut negative = false;
    if let Some(inside) = rest.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        negative = true;
        rest = inside.trim_matches(is_space);
    }
    let mut currency = None;
    // The sign and the currency come in either order: -$5, $-5.
    for _ in 0..2 {
        if let Some(after) = rest.strip_prefix(['-', '\u{2212}']) {
            if negative {
                return None;
            }
            negative = true;
            rest = after.trim_start_matches(is_space);
        } else if let Some(after) = rest.strip_prefix('+') {
            rest = after.trim_start_matches(is_space);
        }
        if currency.is_none() {
            for (sign, meaning) in CURRENCIES {
                if let Some(after) = rest.strip_prefix(sign) {
                    currency = Some(*meaning);
                    rest = after.trim_start_matches(is_space);
                    break;
                }
            }
        }
    }
    if currency.is_none() {
        for (sign, meaning) in CURRENCIES {
            if let Some(before) = rest.strip_suffix(sign) {
                currency = Some(*meaning);
                rest = before.trim_end_matches(is_space);
                break;
            }
        }
    }

    let mut number = Number { text: [0; Number::LONGEST], len: 0, evidence: Evidence::None, currency };
    if negative {
        number.push(b'-')?;
    }
    read_digits(rest, comma, &mut number)?;
    Some(number)
}

fn read_digits(text: &str, comma: Comma, number: &mut Number) -> Option<()> {
    if !text.starts_with(|c: char| c.is_ascii_digit()) || !text.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // The last point or comma separates the decimals, unless the same sign is
    // there several times, or it is a comma that groups thousands.
    let last = text.rfind(['.', ',']);
    let decimals_at = last.filter(|&at| {
        let sign = &text[at..=at];
        let alone = text.matches(sign).count() == 1;
        let after = text.len() - at - 1;
        if sign == "," {
            let could_group = after == 3 && at <= 3 && text[..at].bytes().all(|byte| byte.is_ascii_digit());
            if could_group && !text.starts_with('0') {
                number.evidence = Evidence::Either;
                return comma == Comma::Decimal;
            }
        }
        alone
    });
    let (whole, decimals) = match decimals_at {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    if decimals.is_some_and(|decimals| !decimals.bytes().all(|byte| byte.is_ascii_digit())) {
        return None;
    }

    let mut grouping = None;
    let mut group = 0;
    for c in whole.chars() {
        if c.is_ascii_digit() {
            number.push(c as u8)?;
            group += 1;
            continue;
        }
        // A separator is always the same, between groups of three digits.
        let kind = if is_space(c) {
            ' '
        } else if c == '\u{2019}' {
            '\''
        } else {
            c
        };
        let first = grouping.is_none();
        if !matches!(kind, ' ' | '\'' | '.' | ',') || *grouping.get_or_insert(kind) != kind {
            return None;
        }
        if if first { !(1..=3).contains(&group) } else { group != 3 } {
            return None;
        }
        group = 0;
    }
    if grouping.is_some() && group != 3 {
        return None;
    }
    let sign = decimals_at.map(|at| text.as_bytes()[at]);
    if grouping == sign.map(char::from) && sign.is_some() {
        return None;
    }
    if number.evidence == Evidence::None {
        number.evidence = match (grouping, sign) {
            (_, Some(b',')) | (Some('.'), _) => Evidence::French,
            (_, Some(b'.')) | (Some(','), _) => Evidence::English,
            _ => Evidence::None,
        };
    }
    if let Some(decimals) = decimals {
        number.push(b'.')?;
        for digit in decimals.bytes() {
            number.push(digit)?;
        }
    }
    Some(())
}

/// Shape of a number already in plain form, with or without an exponent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plain {
    Integer,
    Decimal,
    /// Digits that start with a zero: a postcode, an account, a telephone.
    Code,
}

/// Shape and value of a number that needs no rewriting. A code has no value.
pub fn plain(text: &[u8]) -> Option<(Plain, f64)> {
    let unsigned = text.strip_prefix(b"-").unwrap_or(text);
    let mut whole = 0u64;
    for byte in unsigned {
        let digit = byte.wrapping_sub(b'0');
        if digit > 9 {
            let shape = shape(unsigned)?;
            return Some((shape, value(text)));
        }
        whole = whole.wrapping_mul(10).wrapping_add(digit.into());
    }
    match (unsigned.len(), unsigned) {
        (0, _) => None,
        (2.., [b'0', ..]) | (19.., _) => Some((Plain::Code, f64::NAN)),
        // Below 10^18, so nothing overflowed and the conversion rounds once.
        _ => Some((Plain::Integer, if unsigned.len() < text.len() { -(whole as f64) } else { whole as f64 })),
    }
}

/// Shape of what has something else than digits.
fn shape(unsigned: &[u8]) -> Option<Plain> {
    let digits = |text: &[u8]| text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let whole = digits(unsigned);
    let mut rest = &unsigned[whole..];
    if whole == 0 {
        // `.5` is common in exports of statistics software.
        return (rest.len() > 1 && rest[0] == b'.' && digits(&rest[1..]) == rest.len() - 1)
            .then_some(Plain::Decimal);
    }
    if whole > 1 && unsigned[0] == b'0' {
        return None;
    }
    if let Some(after) = rest.strip_prefix(b".") {
        let decimals = digits(after);
        if decimals == 0 {
            return None;
        }
        rest = &after[decimals..];
    }
    if let [b'e' | b'E', exponent @ ..] = rest {
        let exponent = exponent.strip_prefix(b"-").or(exponent.strip_prefix(b"+")).unwrap_or(exponent);
        let len = digits(exponent);
        return (len > 0 && len <= 3 && len == exponent.len()).then_some(Plain::Decimal);
    }
    rest.is_empty().then_some(Plain::Decimal)
}

/// Spaces met in files: ordinary, tabulation, no-break, thin and narrow.
pub fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{a0}' | '\u{2009}' | '\u{202f}' | '\u{feff}' | '\u{200b}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewritten(text: &str, comma: Comma) -> Option<String> {
        read(text, comma).map(|number| number.text().to_owned())
    }

    #[test]
    fn amounts_in_both_habits() {
        for (text, expected, evidence) in [
            ("1 234,56 €", "1234.56", Evidence::French),
            ("1\u{202f}234\u{202f}567,8", "1234567.8", Evidence::French),
            ("1.234.567,80", "1234567.80", Evidence::French),
            ("12,5", "12.5", Evidence::French),
            ("0,125", "0.125", Evidence::French),
            ("$1,234.56", "1234.56", Evidence::English),
            ("1,234,567", "1234567", Evidence::English),
            ("-£12.5", "-12.5", Evidence::English),
            ("£ -12", "-12", Evidence::None),
            ("(1,234.50)", "-1234.50", Evidence::English),
            ("CHF 1'234.50", "1234.50", Evidence::English),
            ("\u{2212}3 EUR", "-3", Evidence::None),
            ("1 200", "1200", Evidence::None),
            ("850", "850", Evidence::None),
        ] {
            for comma in [Comma::Decimal, Comma::Grouping] {
                let number = read(text, comma).unwrap_or_else(|| panic!("{text}"));
                assert_eq!((number.text(), number.evidence), (expected, evidence), "{text}");
            }
        }
    }

    #[test]
    fn three_digits_after_a_comma_depend_on_the_habit() {
        assert_eq!(rewritten("1,234", Comma::Decimal).as_deref(), Some("1.234"));
        assert_eq!(rewritten("1,234", Comma::Grouping).as_deref(), Some("1234"));
        assert_eq!(read("€1,234", Comma::Decimal).map(|number| number.evidence), Some(Evidence::Either));
    }

    #[test]
    fn other_texts_are_not_amounts() {
        for text in [
            "",
            "-",
            "€",
            "1,23,456",
            "12 34",
            "1 2345",
            "1,234 567",
            "1.2.3",
            "1..2",
            "12a",
            "à confirmer",
            "1,",
            ",5",
            "--5",
            "(-5)",
            "5-",
            "1 234.567.890",
            "$5€",
            "2021-03-04",
            "10:30",
        ] {
            assert_eq!(rewritten(text, Comma::Decimal), None, "{text}");
            assert_eq!(rewritten(text, Comma::Grouping), None, "{text}");
        }
    }

    #[test]
    fn values_are_those_of_the_standard_library() {
        for text in [
            "0",
            "-0",
            "1234.56",
            "-0.1",
            "9007199254740993",
            "123456789012345678901234567890",
            "0.3",
            "179769313486231570000000000000000",
            "1.7976931348623157",
            "0.00000000000000000000000012345",
            "4503599627370497.5",
        ] {
            assert_eq!(value(text.as_bytes()).to_bits(), text.parse::<f64>().unwrap().to_bits(), "{text}");
        }
    }

    #[test]
    fn plain_numbers_and_codes() {
        for (text, expected) in [
            ("42", Some(Plain::Integer)),
            ("-7", Some(Plain::Integer)),
            ("0", Some(Plain::Integer)),
            ("06000", Some(Plain::Code)),
            ("12345678901234567890", Some(Plain::Code)),
            ("3.14", Some(Plain::Decimal)),
            (".5", Some(Plain::Decimal)),
            ("1e-5", Some(Plain::Decimal)),
            ("6.02E+23", Some(Plain::Decimal)),
            ("1.", None),
            ("1e", None),
            ("e5", None),
            ("", None),
            ("-", None),
            ("1 2", None),
            ("00.5", None),
            ("999999999999999999", Some(Plain::Integer)),
            ("-9007199254740993", Some(Plain::Integer)),
        ] {
            let read = plain(text.as_bytes());
            assert_eq!(read.map(|(shape, _)| shape), expected, "{text}");
            if let Some((Plain::Integer | Plain::Decimal, value)) = read {
                assert_eq!(value.to_bits(), text.parse::<f64>().unwrap().to_bits(), "{text}");
            }
        }
    }
}
