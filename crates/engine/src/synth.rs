//! A file that does not exist: the ledger of a shop that sells sieves.
//!
//! Its text is a function of the offset, so any part of it can be produced on
//! its own, by any worker, in any order, and nothing has to be stored. It is a
//! sequence of blocks of 64 KiB. Each is drawn from its own number, and the
//! note of its last record is as long as it takes to fill the block.
//!
//! It has the defects of real exports, in known proportions: capitals and
//! spaces that should not be there, three ways to write amounts and dates,
//! missing values, repeated orders, notes on several lines.

pub const BLOCK: usize = 64 << 10;

pub const HEADER: &str =
    "order,date,customer,email,city,country,product,quantity,unit_price,amount,paid,note\n";

/// Records stop being added when fewer bytes than this are left in the block:
/// more than the longest record without its note.
const RESERVE: usize = 640;
/// Order numbers set apart for each block. No block holds more records.
const ORDERS: u64 = 1000;
/// First and last day of the ledger, counted from 1970.
const DAYS: (i64, i64) = (18_262, 20_454);

const FIRST_NAMES: [&str; 40] = [
    "Marie", "Jean", "Camille", "Louis", "Léa", "Hugo", "Chloé", "Lucas", "Inès", "Gabriel", "Zoé", "Arthur",
    "Manon", "Jules", "Élodie", "Nathan", "Sarah", "Théo", "Alice", "Paul", "Nina", "Raphaël", "Eva", "Adam",
    "Lina", "Noah", "Agathe", "Victor", "Anouk", "Maël", "Yasmine", "Karim", "Fatou", "Mehdi", "Aïcha",
    "Diego", "Anna", "Tom", "Björn", "Ana",
];

const LAST_NAMES: [&str; 48] = [
    "Martin",
    "Bernard",
    "Thomas",
    "Petit",
    "Robert",
    "Richard",
    "Durand",
    "Dubois",
    "Moreau",
    "Laurent",
    "Simon",
    "Michel",
    "Lefèvre",
    "Leroy",
    "Roux",
    "David",
    "Bertrand",
    "Morel",
    "Fournier",
    "Girard",
    "Bonnet",
    "Dupont",
    "Lambert",
    "Fontaine",
    "Rousseau",
    "Vincent",
    "Muller",
    "Faure",
    "André",
    "Mercier",
    "Blanc",
    "Guérin",
    "Boyer",
    "Garnier",
    "Chevalier",
    "François",
    "Legrand",
    "Gauthier",
    "Garcia",
    "Perrin",
    "Robin",
    "Clément",
    "Morin",
    "Nicolas",
    "Henry",
    "Roussel",
    "Mathieu",
    "Peeters",
];

/// From the most frequent to the least.
const CITIES: [(&str, &str); 48] = [
    ("Paris", "FR"),
    ("Marseille", "FR"),
    ("Lyon", "FR"),
    ("Bruxelles", "BE"),
    ("Toulouse", "FR"),
    ("Genève", "CH"),
    ("Nice", "FR"),
    ("Nantes", "FR"),
    ("Montréal", "CA"),
    ("Montpellier", "FR"),
    ("Strasbourg", "FR"),
    ("Bordeaux", "FR"),
    ("Lille", "FR"),
    ("Rennes", "FR"),
    ("Liège", "BE"),
    ("Lausanne", "CH"),
    ("Reims", "FR"),
    ("Saint-Étienne", "FR"),
    ("Toulon", "FR"),
    ("Le Havre", "FR"),
    ("Grenoble", "FR"),
    ("Dijon", "FR"),
    ("Angers", "FR"),
    ("Nîmes", "FR"),
    ("Québec", "CA"),
    ("Clermont-Ferrand", "FR"),
    ("Namur", "BE"),
    ("Le Mans", "FR"),
    ("Aix-en-Provence", "FR"),
    ("Brest", "FR"),
    ("Tours", "FR"),
    ("Amiens", "FR"),
    ("Limoges", "FR"),
    ("Annecy", "FR"),
    ("Luxembourg", "LU"),
    ("Perpignan", "FR"),
    ("Besançon", "FR"),
    ("Metz", "FR"),
    ("Orléans", "FR"),
    ("Rouen", "FR"),
    ("Mulhouse", "FR"),
    ("Caen", "FR"),
    ("Nancy", "FR"),
    ("Fribourg", "CH"),
    ("Charleroi", "BE"),
    ("Évreux", "FR"),
    ("Pau", "FR"),
    ("L'Haÿ-les-Roses", "FR"),
];

/// Products as they appear in the file, quotes included, and their price in
/// cents.
const PRODUCTS: [(&str, u64); 24] = [
    ("\"Drum sieve, beech, 30 cm\"", 3_490),
    ("Fine mesh strainer 18 cm", 1_250),
    ("Flour sifter with crank", 1_890),
    ("\"Test sieve ISO 3310-1, 200 mm, 63 µm\"", 8_900),
    ("\"Test sieve ISO 3310-1, 200 mm, 125 µm\"", 7_400),
    ("\"Test sieve ISO 3310-1, 200 mm, 500 µm\"", 6_200),
    ("\"Test sieve ISO 3310-1, 200 mm, 2 mm\"", 5_450),
    ("\"Garden riddle, 18\"\", steel\"", 2_790),
    ("\"Garden riddle, 14\"\", bamboo\"", 1_990),
    ("Gold pan 35 cm", 1_490),
    ("\"Sieve shaker, 8 trays\"", 124_900),
    ("Replacement mesh 1 m²", 2_200),
    ("Tea strainer", 450),
    ("Chinois 20 cm", 3_150),
    ("\"Tamis à farine, inox\"", 1_650),
    ("Compost trommel", 48_900),
    ("Soil texture kit", 7_990),
    ("Receiver pan and lid", 2_840),
    ("Sieve brush", 690),
    ("Sand sorting set", 1_150),
    ("Couscoussier", 5_900),
    ("Paint strainer x50", 980),
    ("\"Honey sieve, double\"", 2_350),
    ("Splash guard 29 cm", 1_290),
];

const NOTES: [&str; 12] = [
    "leave with the neighbour",
    "gift wrap",
    "\"call first, code 4271\"",
    "\"second floor\nring twice\"",
    "\"asked for \"\"the finest mesh\"\"\"",
    "invoice to the school",
    "\"broken on arrival, replaced\"",
    "N/A",
    "colis incomplet",
    "\"à livrer après 18 h, merci\"",
    "customer collects",
    "\"deliver to:\nback door, green gate\"",
];

const WORDS: [&str; 16] = [
    "sieved", "twice", "then", "weighed", "again", "sand", "retained", "on", "the", "second", "tray", "dust",
    "in", "pan", "lot", "checked",
];

/// SplitMix64: one step gives the bits of several small draws.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut bits = self.0;
        bits = (bits ^ bits >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bits = (bits ^ bits >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        bits ^ bits >> 31
    }
}

/// Takes a number below `limit` out of a draw, and leaves the rest for others.
fn draw(bits: &mut u64, limit: u64) -> u64 {
    let value = *bits % limit;
    *bits /= limit;
    value
}

/// A ledger of a given size.
#[derive(Clone, Copy, Debug)]
pub struct Ledger {
    blocks: u64,
}

impl Ledger {
    /// The size is brought to a whole number of blocks, one at least.
    pub fn new(size: u64) -> Self {
        Self { blocks: size.div_ceil(BLOCK as u64).max(1) }
    }

    pub fn size(&self) -> u64 {
        self.blocks * BLOCK as u64
    }

    /// Writes the part of the file that starts at `offset`. `block` is a
    /// working space that can be used again for the next call.
    pub fn read(&self, offset: u64, mut out: &mut [u8], block: &mut Vec<u8>) {
        let mut index = offset / BLOCK as u64;
        let mut skip = (offset % BLOCK as u64) as usize;
        while !out.is_empty() {
            self.write_block(index, block);
            let len = (BLOCK - skip).min(out.len());
            let (part, rest) = out.split_at_mut(len);
            part.copy_from_slice(&block[skip..skip + len]);
            (out, skip, index) = (rest, 0, index + 1);
        }
    }

    fn write_block(&self, index: u64, out: &mut Vec<u8>) {
        out.clear();
        if index == 0 {
            out.extend_from_slice(HEADER.as_bytes());
        }
        let mut random = Random(index.wrapping_mul(0xa076_1d64_78bd_642f));
        let mut order = index * ORDERS + 1;
        let (first_day, last_day) = DAYS;
        let day = first_day + (index as i64 * (last_day - first_day)) / self.blocks as i64;
        let mut previous = Vec::new();
        loop {
            write_number(out, 1_000_000 + order);
            order += 1;
            let from = out.len();
            // One order out of a hundred is entered twice.
            if !previous.is_empty() && random.next().is_multiple_of(100) {
                out.extend_from_slice(&previous);
            } else {
                write_record(out, &mut random, day);
                previous.clear();
                previous.extend_from_slice(&out[from..]);
            }
            let left = BLOCK - out.len() - 1;
            if left < RESERVE {
                fill(out, left, &mut random);
                out.push(b'\n');
                return;
            }
            write_note(out, &mut random);
            out.push(b'\n');
        }
    }
}

/// All the fields between the order number and the note, commas included.
fn write_record(out: &mut Vec<u8>, random: &mut Random, day: i64) {
    let mut bits = random.next();
    out.push(b',');
    write_date(out, day + draw(&mut bits, 3) as i64, draw(&mut bits, 32));
    out.push(b',');

    let first = FIRST_NAMES[draw(&mut bits, 40) as usize];
    let last = LAST_NAMES[draw(&mut bits, 48) as usize];
    match draw(&mut bits, 24) {
        0 => out.extend_from_slice(format!("{first} {}", last.to_uppercase()).as_bytes()),
        1 => append(out, &[" ", first, " ", last]),
        2 => append(out, &[first, "  ", last, " "]),
        _ => append(out, &[first, " ", last]),
    }
    out.push(b',');
    write_email(out, first, last, &mut bits);
    out.push(b',');

    // The smaller of two draws: the first cities come up more often.
    let mut bits = random.next();
    let (city, country) = CITIES[draw(&mut bits, 48).min(draw(&mut bits, 48)) as usize];
    append(out, &[city, ",", country, ","]);
    let (product, price) = PRODUCTS[draw(&mut bits, 24).min(draw(&mut bits, 24)) as usize];
    append(out, &[product, ","]);
    let quantity = 1 + draw(&mut bits, 6) * draw(&mut bits, 5) + draw(&mut bits, 2);
    write_number(out, quantity);
    out.push(b',');
    let price = price - price * draw(&mut bits, 4) / 20;
    write_cents(out, price, b".");
    out.push(b',');
    write_amount(out, price * quantity, draw(&mut bits, 16));
    out.push(b',');
    append(out, &[["yes", "yes", "yes", "yes", "no", ""][draw(&mut bits, 6) as usize], ","]);
}

fn append(out: &mut Vec<u8>, parts: &[&str]) {
    parts.iter().for_each(|part| out.extend_from_slice(part.as_bytes()));
}

fn write_number(out: &mut Vec<u8>, mut value: u64) {
    let mut digits = [0; 20];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[at..]);
}

fn write_two(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&[b'0' + (value / 10) as u8, b'0' + (value % 10) as u8]);
}

fn write_cents(out: &mut Vec<u8>, cents: u64, point: &[u8]) {
    write_number(out, cents / 100);
    out.extend_from_slice(point);
    write_two(out, cents % 100);
}

/// Mostly plain, otherwise in French or in English.
fn write_amount(out: &mut Vec<u8>, cents: u64, style: u64) {
    let units = cents / 100;
    let grouped = |out: &mut Vec<u8>, separator: &str| {
        if units >= 1000 {
            write_number(out, units / 1000);
            out.extend_from_slice(separator.as_bytes());
            let rest = units % 1000;
            out.push(b'0' + (rest / 100) as u8);
            write_two(out, rest % 100);
        } else {
            write_number(out, units);
        }
    };
    match style {
        0..=3 => {
            out.push(b'"');
            grouped(out, "\u{a0}");
            out.push(b',');
            write_two(out, cents % 100);
            out.extend_from_slice(" €\"".as_bytes());
        }
        4 => {
            out.extend_from_slice("\"€".as_bytes());
            grouped(out, ",");
            out.push(b'.');
            write_two(out, cents % 100);
            out.push(b'"');
        }
        _ => write_cents(out, cents, b"."),
    }
}

/// `day` is counted from 1970. One date out of sixteen is not in ISO form.
fn write_date(out: &mut Vec<u8>, day: i64, style: u64) {
    // The inverse of `date::days`, on years that start in March.
    let day = day + 719_468;
    let era = day / 146_097;
    let of_era = day % 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * of_year + 2) / 153;
    let date = (of_year - (153 * from_march + 2) / 5 + 1) as u64;
    let month = (from_march + 2) % 12 + 1;
    let year = (year_of_era + era * 400 + i64::from(month <= 2)) as u64;
    let month = month as u64;
    match style {
        0 | 1 => {
            write_two(out, date);
            out.push(b'/');
            write_two(out, month);
            out.push(b'/');
            write_number(out, year);
        }
        _ => {
            write_number(out, year);
            out.push(b'-');
            write_two(out, month);
            out.push(b'-');
            write_two(out, date);
        }
    }
}

fn write_email(out: &mut Vec<u8>, first: &str, last: &str, bits: &mut u64) {
    const DOMAINS: [&str; 5] = ["example.com", "example.org", "example.net", "mail.example", "poste.example"];
    let style = draw(bits, 32);
    if style == 0 {
        return;
    }
    let from = out.len();
    crate::text::fold(first, out);
    out.push(b'.');
    crate::text::fold(last, out);
    if draw(bits, 3) == 0 {
        write_number(out, 1 + draw(bits, 99));
    }
    if style == 1 {
        out[from..].make_ascii_uppercase();
    }
    // An address without its sign is the commonest typing error.
    out.push(if style == 2 { b'.' } else { b'@' });
    out.extend_from_slice(DOMAINS[draw(bits, 5) as usize].as_bytes());
}

fn write_note(out: &mut Vec<u8>, random: &mut Random) {
    let mut bits = random.next();
    if draw(&mut bits, 8) == 0 {
        out.extend_from_slice(NOTES[draw(&mut bits, 12) as usize].as_bytes());
    }
}

/// Exactly `len` bytes of note.
fn fill(out: &mut Vec<u8>, len: usize, random: &mut Random) {
    let until = out.len() + len;
    while out.len() < until {
        out.extend_from_slice(WORDS[draw(&mut random.next(), 16) as usize].as_bytes());
        out.push(b' ');
    }
    out.truncate(until);
    // No space at the end, where it would be cut away as a defect.
    if let Some(last @ b' ') = out.last_mut() {
        *last = b'.';
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::{Order, read};

    #[test]
    fn any_part_can_be_read_alone() {
        let ledger = Ledger::new(300_000);
        assert_eq!(ledger.size(), 5 * BLOCK as u64);
        let mut whole = vec![0; ledger.size() as usize];
        let mut block = Vec::new();
        ledger.read(0, &mut whole, &mut block);
        for (from, len) in [(0, 1), (65_530, 12), (65_536, 65_536), (100_000, 200_000), (327_679, 1)] {
            let mut part = vec![0; len];
            ledger.read(from as u64, &mut part, &mut block);
            assert!(part == whole[from..from + len], "{from}, {len}");
        }
        assert!(whole.starts_with(HEADER.as_bytes()) && whole.ends_with(b"\n"));
    }

    #[test]
    fn dates_are_the_days_asked_for() {
        for day in (0..40_000).step_by(7) {
            let mut out = Vec::new();
            write_date(&mut out, day, 5);
            let date = read(str::from_utf8(&out).unwrap(), Order::DayFirst).unwrap();
            assert_eq!(crate::date::days(date.year, date.month, date.day), day);
        }
    }
}
