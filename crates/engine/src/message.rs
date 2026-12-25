//! Instructions received from the page: lines of fields, separated by the two
//! control characters that ASCII sets aside for this. Neither can be typed in
//! a field of the page.

pub const FIELD: char = '\u{1f}';
pub const LINE: char = '\u{1e}';

pub fn lines(message: &str) -> impl Iterator<Item = Vec<&str>> {
    message.split(LINE).filter(|line| !line.is_empty()).map(|line| line.split(FIELD).collect())
}

/// Column numbers separated by commas.
pub fn columns(field: &str) -> Option<Vec<usize>> {
    field.split(',').filter(|part| !part.is_empty()).map(|part| part.parse().ok()).collect()
}
