//! Just enough JSON for reports.

use core::fmt::Write;

#[derive(Default)]
pub struct Json {
    text: String,
    /// Whether the next value needs a comma before it.
    comma: bool,
}

impl Json {
    pub fn finish(self) -> String {
        self.text
    }

    pub fn object(&mut self, body: impl FnOnce(&mut Self)) {
        self.nest('{', '}', body);
    }

    pub fn array(&mut self, body: impl FnOnce(&mut Self)) {
        self.nest('[', ']', body);
    }

    pub fn key(&mut self, key: &str) -> &mut Self {
        self.string(key);
        self.text.push(':');
        self.comma = false;
        self
    }

    /// Whole numbers without a point, `null` for what JSON cannot write.
    pub fn number(&mut self, value: f64) {
        self.separate();
        if value.is_finite() {
            write!(self.text, "{value}").expect("writing to memory");
        } else {
            self.text.push_str("null");
        }
    }

    pub fn count(&mut self, value: u64) {
        self.separate();
        write!(self.text, "{value}").expect("writing to memory");
    }

    pub fn boolean(&mut self, value: bool) {
        self.separate();
        self.text.push_str(if value { "true" } else { "false" });
    }

    pub fn null(&mut self) {
        self.separate();
        self.text.push_str("null");
    }

    pub fn string(&mut self, value: &str) {
        self.separate();
        self.text.push('"');
        for c in value.chars() {
            match c {
                '"' | '\\' => {
                    self.text.push('\\');
                    self.text.push(c);
                }
                c if c < ' ' => write!(self.text, "\\u{:04x}", c as u32).expect("writing to memory"),
                c => self.text.push(c),
            }
        }
        self.text.push('"');
    }

    fn separate(&mut self) {
        if self.comma {
            self.text.push(',');
        }
        self.comma = true;
    }

    fn nest(&mut self, open: char, close: char, body: impl FnOnce(&mut Self)) {
        self.separate();
        self.text.push(open);
        self.comma = false;
        body(self);
        self.text.push(close);
        self.comma = true;
    }
}
