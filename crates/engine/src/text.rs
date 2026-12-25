//! From bytes to text, and from text to what sorting and searching compare.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Encoding {
    /// UTF-8. A cell that is not valid is read as Windows-1252: files put
    /// together from several sources often hold both.
    #[default]
    Utf8 = 0,
    Windows1252 = 1,
}

/// Bytes 0x80 to 0x9f in Windows-1252. The five unassigned ones stay control
/// characters, as in browsers.
const HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}',
    '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Text of a cell. `scratch` holds it when the bytes had to be converted.
#[inline]
pub fn decode<'a>(bytes: &'a [u8], encoding: Encoding, scratch: &'a mut String) -> &'a str {
    if (encoding == Encoding::Utf8 || bytes.is_ascii())
        && let Ok(text) = str::from_utf8(bytes)
    {
        return text;
    }
    scratch.clear();
    scratch.extend(bytes.iter().map(|&byte| match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }));
    scratch
}

/// Appends `text` without capitals or accents: what searches look for and what
/// texts are sorted by, so that `Évreux` comes after `Dijon` and not after
/// `Zuydcoote`.
pub fn fold(text: &str, out: &mut Vec<u8>) {
    if text.is_ascii() {
        let from = out.len();
        out.extend_from_slice(text.as_bytes());
        out[from..].make_ascii_lowercase();
        return;
    }
    let mut utf8 = [0; 4];
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase() as u8);
            continue;
        }
        for c in c.to_lowercase() {
            match base(c) {
                Some(letters) => out.extend_from_slice(letters.as_bytes()),
                None => out.extend_from_slice(c.encode_utf8(&mut utf8).as_bytes()),
            }
        }
    }
}

/// Unaccented letters of a lower case letter of the Latin alphabet.
fn base(c: char) -> Option<&'static str> {
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĳ' => "ij",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'þ' => "th",
        // Accents written after their letter.
        '\u{300}'..='\u{36f}' => "",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(text: &str) -> String {
        let mut out = Vec::new();
        fold(text, &mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn windows_1252_is_read_as_browsers_do() {
        let mut scratch = String::new();
        assert_eq!(decode(b"\x80 caf\xe9 \x9cuvre", Encoding::Windows1252, &mut scratch), "€ café œuvre");
        assert_eq!(decode("café".as_bytes(), Encoding::Windows1252, &mut scratch), "cafÃ©");
        assert_eq!(decode("café".as_bytes(), Encoding::Utf8, &mut scratch), "café");
        assert_eq!(decode(b"caf\xe9", Encoding::Utf8, &mut scratch), "café");
    }

    #[test]
    fn capitals_and_accents_do_not_count() {
        assert_eq!(folded("Évreux"), "evreux");
        assert_eq!(folded("L'HAŸ-LES-ROSES"), "l'hay-les-roses");
        assert_eq!(folded("Cœur de Łódź, STRAẞE"), "coeur de lodz, strasse");
        assert_eq!(folded("e\u{301}te\u{301}"), "ete");
        assert_eq!(folded("Москва 東京"), "москва 東京");
    }
}
