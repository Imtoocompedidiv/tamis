//! Cleaning rules. A rule reads the text of a cell and gives another one. It
//! never guesses: a cell that it cannot read, or that could mean two things,
//! stays as it is and is counted.

use crate::date::{self, Order};
use crate::message;
use crate::number::{self, Comma, Currency, Evidence, is_space};
use crate::value::is_email;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Lower,
    Upper,
    /// A capital at the start of each word, as in names.
    Words,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Removes the spaces around the text, and makes one of several inside.
    Spaces,
    Case(Case),
    /// Empties the cells that only say that nothing is known: `N/A`, `NULL`.
    Blanks(Vec<String>),
    /// Lower case, without spaces, `mailto:` or angle brackets.
    Emails,
    /// `1 234,56 €` becomes `1234.56`. Amounts in another currency than the one
    /// expected are left alone, since the sign is lost.
    Amounts {
        comma: Option<Comma>,
        currency: Option<Currency>,
    },
    /// `03/04/2021` becomes `2021-04-03`.
    Dates {
        order: Option<Order>,
    },
    /// Puts an apostrophe before what a spreadsheet would run as a formula.
    Formulas,
}

/// What a rule did to a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do.
    Same,
    /// The new text is in `out`.
    Changed,
    /// The cell is not empty and does not hold what the rule expects.
    Unreadable,
}

impl Action {
    pub fn apply(&self, text: &str, out: &mut String) -> Outcome {
        out.clear();
        let understood = match self {
            Action::Spaces => {
                let trimmed = text.trim_matches(is_space);
                let mut after_space = false;
                for c in trimmed.chars() {
                    // Line ends inside a cell are not mistakes.
                    let space = is_space(c) && c != '\n' && c != '\r';
                    if !(space && after_space) {
                        out.push(if space { ' ' } else { c });
                    }
                    after_space = space;
                }
                true
            }
            Action::Case(case) => {
                change_case(text, *case, out);
                true
            }
            Action::Blanks(markers) => {
                let trimmed = text.trim_matches(is_space);
                if !markers.iter().any(|marker| marker.eq_ignore_ascii_case(trimmed)) {
                    out.push_str(text);
                }
                true
            }
            Action::Emails => {
                write_email(text, out);
                is_email(out)
            }
            Action::Amounts { comma, currency } => write_amount(text, *comma, *currency, out),
            Action::Dates { order } => {
                match date::read(text.trim_matches(is_space), order.unwrap_or_default()) {
                    Some(date) if date.evidence != date::Evidence::Either || order.is_some() => {
                        date.write(out);
                        true
                    }
                    _ => false,
                }
            }
            Action::Formulas => {
                if runs_as_formula(text) {
                    out.push('\'');
                }
                out.push_str(text);
                true
            }
        };
        if !understood && !text.trim_matches(is_space).is_empty() {
            Outcome::Unreadable
        } else if out == text || !understood {
            Outcome::Same
        } else {
            Outcome::Changed
        }
    }
}

fn change_case(text: &str, case: Case, out: &mut String) {
    let mut inside_word = false;
    for c in text.chars() {
        match case {
            Case::Lower => out.extend(c.to_lowercase()),
            Case::Upper => out.extend(c.to_uppercase()),
            Case::Words if inside_word => out.extend(c.to_lowercase()),
            Case::Words => out.extend(c.to_uppercase()),
        }
        inside_word = c.is_alphanumeric();
    }
}

fn write_email(text: &str, out: &mut String) {
    let mut rest = text.trim_matches(is_space);
    if let Some(inside) = rest.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) {
        rest = inside;
    }
    if rest.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("mailto:")) {
        rest = &rest[7..];
    }
    out.extend(rest.trim_matches(is_space).chars().flat_map(char::to_lowercase));
}

fn write_amount(text: &str, comma: Option<Comma>, currency: Option<Currency>, out: &mut String) -> bool {
    if let Some((_, value)) = number::plain(text.as_bytes()) {
        // Already what programs read, exponents and codes included.
        out.push_str(text);
        return !value.is_nan();
    }
    let Some(number) = number::read(text, comma.unwrap_or_default()) else { return false };
    if number.evidence == Evidence::Either && comma.is_none() {
        return false;
    }
    if number.currency.is_some() && number.currency != currency {
        return false;
    }
    out.push_str(number.text());
    true
}

/// Spreadsheets run a cell that starts with one of these signs, even after
/// spaces. A number may start with a sign and is harmless.
fn runs_as_formula(text: &str) -> bool {
    let start = text.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
    start.starts_with(['=', '+', '-', '@'])
        && number::read(text, Comma::Grouping).is_none()
        && number::plain(text.as_bytes()).is_none()
}

/// The rules in the order in which they apply, and the columns of each.
#[derive(Clone, Debug, Default)]
pub struct Recipe {
    rules: Vec<(Action, Vec<usize>)>,
}

impl Recipe {
    /// One line per rule: its columns, its name, its settings.
    pub fn parse(message: &str) -> Option<Self> {
        let rules = message::lines(message).map(|fields| parse_rule(&fields)).collect::<Option<_>>()?;
        Some(Self { rules })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn touches(&self, column: usize) -> bool {
        self.rules.iter().any(|(_, columns)| columns.contains(&column))
    }

    /// Applies the rules of a column to a cell, one after the other. `text`
    /// holds the cell, then the result. `each` learns what every rule did, with
    /// the text before and after it.
    pub fn apply(
        &self,
        column: usize,
        text: &mut String,
        spare: &mut String,
        mut each: impl FnMut(usize, Outcome, &str, &str),
    ) {
        for (index, (action, columns)) in self.rules.iter().enumerate() {
            if columns.contains(&column) {
                let outcome = action.apply(text, spare);
                each(index, outcome, text, spare);
                if outcome == Outcome::Changed {
                    core::mem::swap(text, spare);
                }
            }
        }
    }
}

fn parse_rule(fields: &[&str]) -> Option<(Action, Vec<usize>)> {
    let (columns, rest) = fields.split_first()?;
    let (name, settings) = rest.split_first()?;
    let setting = |index: usize| settings.get(index).copied().unwrap_or("");
    let action = match *name {
        "spaces" => Action::Spaces,
        "lower" => Action::Case(Case::Lower),
        "upper" => Action::Case(Case::Upper),
        "words" => Action::Case(Case::Words),
        "blanks" => Action::Blanks(settings.iter().map(|marker| (*marker).to_owned()).collect()),
        "emails" => Action::Emails,
        "amounts" => Action::Amounts {
            comma: match setting(0) {
                "decimal" => Some(Comma::Decimal),
                "grouping" => Some(Comma::Grouping),
                _ => None,
            },
            currency: match setting(1) {
                "euro" => Some(Currency::Euro),
                "dollar" => Some(Currency::Dollar),
                "pound" => Some(Currency::Pound),
                "franc" => Some(Currency::Franc),
                _ => None,
            },
        },
        "dates" => Action::Dates {
            order: match setting(0) {
                "day" => Some(Order::DayFirst),
                "month" => Some(Order::MonthFirst),
                _ => None,
            },
        },
        "formulas" => Action::Formulas,
        _ => return None,
    };
    Some((action, message::columns(columns)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(action: &Action, cases: &[(&str, &str)]) {
        for (text, expected) in cases {
            let mut out = String::new();
            let outcome = action.apply(text, &mut out);
            assert_eq!(outcome, if text == expected { Outcome::Same } else { Outcome::Changed }, "{text:?}");
            assert_eq!(out, *expected, "{text:?}");
        }
    }

    fn refuses(action: &Action, texts: &[&str]) {
        for text in texts {
            assert_eq!(action.apply(text, &mut String::new()), Outcome::Unreadable, "{text:?}");
        }
    }

    #[test]
    fn spaces_and_case() {
        check(
            &Action::Spaces,
            &[
                (" Claire Dubois ", "Claire Dubois"),
                ("a \u{a0} b", "a b"),
                ("a\u{a0}b", "a b"),
                ("two\nlines", "two\nlines"),
                ("\u{feff}id", "id"),
                ("fine", "fine"),
                ("  ", ""),
            ],
        );
        check(
            &Action::Case(Case::Words),
            &[("JEAN-PIERRE d'ARC", "Jean-Pierre D'Arc"), ("élodie", "Élodie")],
        );
        check(&Action::Case(Case::Upper), &[("straße", "STRASSE"), ("été", "ÉTÉ")]);
        check(&Action::Case(Case::Lower), &[("ÉTÉ", "été"), ("déjà", "déjà")]);
    }

    #[test]
    fn blanks() {
        let action = Action::Blanks(vec!["N/A".into(), "-".into()]);
        check(&action, &[("n/a", ""), (" - ", ""), ("NA", "NA"), ("-5", "-5"), ("", "")]);
    }

    #[test]
    fn emails() {
        check(
            &Action::Emails,
            &[
                (" CLAIRE@example.test", "claire@example.test"),
                ("mailto:a@b.example", "a@b.example"),
                ("<a@b.example>", "a@b.example"),
                ("a@b.example", "a@b.example"),
            ],
        );
        assert_eq!(Action::Emails.apply("  ", &mut String::new()), Outcome::Same);
        refuses(
            &Action::Emails,
            &["claire.example.test", "a@b", "a b@c.example", "a@b.example, c@d.example"],
        );
    }

    #[test]
    fn amounts() {
        let euro = Some(Currency::Euro);
        let unsure = Action::Amounts { comma: None, currency: euro };
        check(
            &unsure,
            &[
                ("1 200,50 €", "1200.50"),
                ("€1,234.56", "1234.56"),
                ("850", "850"),
                ("1e5", "1e5"),
                ("-3,5", "-3.5"),
            ],
        );
        refuses(&unsure, &["1,234", "$5", "à confirmer", "12 34", "007"]);
        check(&Action::Amounts { comma: Some(Comma::Decimal), currency: None }, &[("1,234", "1.234")]);
        check(&Action::Amounts { comma: Some(Comma::Grouping), currency: None }, &[("1,234", "1234")]);
        refuses(&Action::Amounts { comma: None, currency: None }, &["5 €"]);
    }

    #[test]
    fn dates() {
        let unsure = Action::Dates { order: None };
        check(
            &unsure,
            &[("25/12/2021", "2021-12-25"), ("2021-12-25", "2021-12-25"), ("5 mai 2021", "2021-05-05")],
        );
        refuses(&unsure, &["03/04/2021", "31/02/2021", "soon"]);
        check(&Action::Dates { order: Some(Order::DayFirst) }, &[("03/04/2021", "2021-04-03")]);
        check(
            &Action::Dates { order: Some(Order::MonthFirst) },
            &[("03/04/2021 10:30", "2021-03-04 10:30:00")],
        );
    }

    #[test]
    fn formulas() {
        check(
            &Action::Formulas,
            &[
                ("=1+1", "'=1+1"),
                (" @SUM(A1)", "' @SUM(A1)"),
                ("-5", "-5"),
                ("-1 234,5 €", "-1 234,5 €"),
                ("+33 6 12", "'+33 6 12"),
                ("a=b", "a=b"),
            ],
        );
    }

    #[test]
    fn rules_follow_each_other() {
        let recipe = Recipe::parse("0,2\u{1f}spaces\u{1e}2\u{1f}amounts\u{1f}\u{1f}euro\u{1e}").unwrap();
        let mut text = String::from("  1 200,5  € ");
        let mut seen = Vec::new();
        recipe.apply(2, &mut text, &mut String::new(), |rule, outcome, before, after| {
            seen.push((rule, outcome, before.to_owned(), after.to_owned()));
        });
        assert_eq!(text, "1200.5");
        assert_eq!(seen[1], (1, Outcome::Changed, "1 200,5 €".into(), "1200.5".into()));
        assert!(recipe.touches(0) && !recipe.touches(1));
        assert!(Recipe::parse("0\u{1f}wash").is_none() && Recipe::parse("x\u{1f}spaces").is_none());
    }
}
