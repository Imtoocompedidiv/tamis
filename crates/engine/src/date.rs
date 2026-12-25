//! Dates as people write them.

/// Which of the first two numbers of `03/04/2021` is the day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    DayFirst,
    MonthFirst,
}

/// What the writing of a date says about the habits of its author.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    None,
    DayFirst,
    MonthFirst,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    /// Seconds since midnight, when the hour is written.
    pub time: Option<u32>,
    pub evidence: Evidence,
    /// `2021-04-03`, `2021-04-03 10:30:00` or `2021-04-03T10:30:00Z`.
    pub iso: bool,
}

impl Date {
    /// Seconds since the first of January 1970, in the time zone of the file.
    pub fn seconds(&self) -> f64 {
        days(self.year, self.month, self.day) as f64 * 86400.0 + f64::from(self.time.unwrap_or(0))
    }

    /// `2021-04-03` or `2021-04-03 10:30:00`.
    pub fn write(&self, out: &mut String) {
        let mut number = |mut value: u32, width: u32, before: &str| {
            out.push_str(before);
            for place in (0..width).rev() {
                let power = 10u32.pow(place);
                out.push(char::from(b'0' + (value / power) as u8));
                value %= power;
            }
        };
        number(self.year.unsigned_abs(), 4, "");
        number(self.month.into(), 2, "-");
        number(self.day.into(), 2, "-");
        if let Some(time) = self.time {
            number(time / 3600, 2, " ");
            number(time / 60 % 60, 2, ":");
            number(time % 60, 2, ":");
        }
    }
}

/// Days since the first of January 1970, in the Gregorian calendar. Years are
/// counted from March, so that the leap day is the last of the year.
pub fn days(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let month = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month + 2) / 5 + i64::from(day) - 1;
    365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + day_of_year - 719_468
}

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Reads `2021-04-03`, `03/04/2021`, `3.4.21`, `3 avril 2021`, `April 3, 2021`
/// or `03-Apr-2021`, each followed or not by an hour.
pub fn read(text: &str, order: Order) -> Option<Date> {
    let bytes = text.as_bytes();
    // Ten characters at most precede the first digit, as in "September 3, 2021".
    if bytes.len() < 6 || bytes.len() > 40 || !bytes.iter().take(10).any(u8::is_ascii_digit) {
        return None;
    }
    let mut cursor = Cursor(bytes);
    let date = if bytes[0].is_ascii_digit() { cursor.date(order) } else { cursor.month_name_first() }?;
    let time = cursor.time()?;
    Some(Date {
        time: time.map(|(seconds, _)| seconds),
        iso: date.iso && time.is_none_or(|(_, iso)| iso),
        ..date
    })
}

struct Cursor<'a>(&'a [u8]);

impl Cursor<'_> {
    fn number(&mut self, longest: usize) -> Option<(i32, usize)> {
        let len = self.0.iter().take(longest).take_while(|byte| byte.is_ascii_digit()).count();
        let (digits, rest) = self.0.split_at(len);
        self.0 = rest;
        (len > 0).then(|| (digits.iter().fold(0, |value, byte| value * 10 + i32::from(byte - b'0')), len))
    }

    fn skip(&mut self, wanted: impl Fn(u8) -> bool) -> Option<u8> {
        let (&first, rest) = self.0.split_first()?;
        wanted(first).then(|| self.0 = rest).map(|()| first)
    }

    fn date(&mut self, order: Order) -> Option<Date> {
        let (first, len) = self.number(4)?;
        let separator = self.skip(|byte| matches!(byte, b'-' | b'/' | b'.' | b' '))?;
        if len == 4 {
            let (month, month_len) = self.number(2)?;
            self.skip(|byte| byte == separator)?;
            let (day, day_len) = self.number(2)?;
            let iso = separator == b'-' && month_len == 2 && day_len == 2;
            return valid(first, month, day, Evidence::None, iso);
        }
        if len > 2 {
            return None;
        }
        if self.0.first().is_some_and(|byte| !byte.is_ascii_digit()) {
            let month = self.month_name()?;
            self.skip(|byte| byte == separator)?;
            let year = self.year()?;
            return valid(year, month, first, Evidence::None, false);
        }
        let (second, _) = self.number(2)?;
        self.skip(|byte| byte == separator && separator != b' ')?;
        let year = self.year()?;
        let evidence = match (first > 12, second > 12) {
            (true, false) => Evidence::DayFirst,
            (false, true) => Evidence::MonthFirst,
            // Both readings give the same day.
            _ if first == second => Evidence::None,
            _ => Evidence::Either,
        };
        let day_first = match evidence {
            Evidence::DayFirst => true,
            Evidence::MonthFirst => false,
            _ => order == Order::DayFirst,
        };
        let (day, month) = if day_first { (first, second) } else { (second, first) };
        valid(year, month, day, evidence, false)
    }

    fn month_name_first(&mut self) -> Option<Date> {
        let month = self.month_name()?;
        self.skip(|byte| byte == b' ')?;
        let (day, _) = self.number(2)?;
        self.skip(|byte| byte == b',');
        self.skip(|byte| byte == b' ')?;
        let year = self.year()?;
        valid(year, month, day, Evidence::None, false)
    }

    /// Two digits belong to the hundred years that end in 2068, as in POSIX.
    fn year(&mut self) -> Option<i32> {
        match self.number(4)? {
            (year, 4) => Some(year),
            (year, 2) => Some(if year < 69 { 2000 + year } else { 1900 + year }),
            _ => None,
        }
    }

    fn month_name(&mut self) -> Option<i32> {
        const NAMES: [&[&str]; 12] = [
            &["january", "janvier", "janv", "jan"],
            &["february", "février", "fevrier", "févr", "fevr", "feb"],
            &["march", "mars", "mar"],
            &["april", "avril", "apr", "avr"],
            &["may", "mai"],
            &["june", "juin", "jun"],
            &["july", "juillet", "juil", "jul"],
            &["august", "août", "aout", "aug"],
            &["september", "septembre", "sept", "sep"],
            &["october", "octobre", "oct"],
            &["november", "novembre", "nov"],
            &["december", "décembre", "decembre", "déc", "dec"],
        ];
        let len = self.0.iter().take_while(|byte| byte.is_ascii_alphabetic() || !byte.is_ascii()).count();
        // Names and addresses come here in number; few go past this line.
        let followed = match &self.0[len..] {
            [b'.', next, ..] | [next, ..] => matches!(next, b' ' | b'-' | b'/' | b'.'),
            [] => false,
        };
        if !followed || !(3..=10).contains(&len) {
            return None;
        }
        let word = str::from_utf8(&self.0[..len]).ok()?.to_lowercase();
        self.0 = &self.0[len..];
        self.skip(|byte| byte == b'.');
        NAMES.iter().position(|names| names.contains(&word.as_str())).map(|month| month as i32 + 1)
    }

    /// Reads the hour to the end of the text. `None` if something else is
    /// there, `Some(None)` if nothing is. The boolean says whether it is
    /// written as in ISO 8601.
    #[allow(clippy::option_option)]
    fn time(&mut self) -> Option<Option<(u32, bool)>> {
        if self.0.is_empty() {
            return Some(None);
        }
        self.skip(|byte| matches!(byte, b' ' | b'T'))?;
        let (mut hour, hour_len) = self.number(2)?;
        self.skip(|byte| byte == b':')?;
        let (minute, minute_len) = self.number(2)?;
        let mut second = 0;
        let mut iso = hour_len == 2;
        if self.skip(|byte| byte == b':').is_some() {
            let len;
            (second, len) = self.number(2)?;
            iso &= len == 2;
            if self.skip(|byte| byte == b'.' || byte == b',').is_some() {
                self.number(9)?;
            }
        }
        // Hours on twelve, then a time zone.
        let half = match self.0 {
            [b' ', rest @ ..] => rest,
            rest => rest,
        };
        if half.len() >= 2 && half[1].eq_ignore_ascii_case(&b'm') {
            let afternoon = half[0].eq_ignore_ascii_case(&b'p');
            if !(afternoon || half[0].eq_ignore_ascii_case(&b'a')) || !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + if afternoon { 12 } else { 0 };
            self.0 = &half[2..];
            iso = false;
        }
        if self.skip(|byte| byte == b'Z').is_none() && self.skip(|byte| matches!(byte, b'+' | b'-')).is_some()
        {
            self.number(2)?;
            self.skip(|byte| byte == b':');
            self.number(2)?;
        }
        let valid = self.0.is_empty() && minute_len == 2 && hour < 24 && minute < 60 && second < 61;
        valid.then_some(Some(((hour * 3600 + minute * 60 + second) as u32, iso)))
    }
}

fn valid(year: i32, month: i32, day: i32, evidence: Evidence, iso: bool) -> Option<Date> {
    let (month, day) = (u8::try_from(month).ok()?, u8::try_from(day).ok()?);
    let exists = year >= 1 && (1..=12).contains(&month) && (1..=days_in(year, month)).contains(&day);
    exists.then_some(Date { year, month, day, time: None, evidence, iso })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(text: &str, order: Order) -> Option<String> {
        read(text, order).map(|date| {
            let mut out = String::new();
            date.write(&mut out);
            out
        })
    }

    #[test]
    fn every_day_of_eight_centuries_has_the_next_number() {
        let mut expected = days(1600, 1, 1);
        for year in 1600..2400 {
            for month in 1..=12 {
                for day in 1..=days_in(year, month) {
                    assert_eq!(days(year, month, day), expected);
                    expected += 1;
                }
            }
        }
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2026, 12, 25), 20_812);
    }

    #[test]
    fn dates_that_say_everything() {
        for (text, expected) in [
            ("2021-04-03", "2021-04-03"),
            ("2021-04-03T10:30:05Z", "2021-04-03 10:30:05"),
            ("2021-04-03 10:30:05.123+02:00", "2021-04-03 10:30:05"),
            ("2021/4/3", "2021-04-03"),
            ("25/12/2021", "2021-12-25"),
            ("12/25/2021", "2021-12-25"),
            ("25.12.21", "2021-12-25"),
            ("4/4/70", "1970-04-04"),
            ("3 avril 2021", "2021-04-03"),
            ("1 août 1999 08:05", "1999-08-01 08:05:00"),
            ("April 3, 2021", "2021-04-03"),
            ("03-Apr-2021", "2021-04-03"),
            ("Sept. 3 2021 11:59 PM", "2021-09-03 23:59:00"),
            ("29/02/2020", "2020-02-29"),
        ] {
            for order in [Order::DayFirst, Order::MonthFirst] {
                assert_eq!(iso(text, order).as_deref(), Some(expected), "{text}");
            }
        }
    }

    #[test]
    fn small_numbers_depend_on_the_habit() {
        assert_eq!(iso("03/04/2021", Order::DayFirst).as_deref(), Some("2021-04-03"));
        assert_eq!(iso("03/04/2021", Order::MonthFirst).as_deref(), Some("2021-03-04"));
        assert_eq!(read("03/04/2021", Order::DayFirst).map(|date| date.evidence), Some(Evidence::Either));
    }

    #[test]
    fn other_texts_are_not_dates() {
        for text in [
            "2021-13-01",
            "2021-02-29",
            "31/04/2021",
            "13/13/2021",
            "2021",
            "2021-04",
            "10:30",
            "1.2.3",
            "192.168.1.1",
            "12 rue 2021",
            "2021-04-03x",
            "2021-04-03 25:00",
            "avril 2021",
            "3 4 2021",
            "06 12 34 56 78",
            "123-45-6789",
        ] {
            assert_eq!(iso(text, Order::DayFirst), None, "{text}");
        }
    }
}
