//! Runs the engine outside a browser, to measure it.

use std::env;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::time::Instant;

use tamis::profile::{Plan, Profile};
use tamis::quotes::{State, survey};
use tamis::records::{Reader, content};
use tamis::sample::{Dialect, Sample, dialect};
use tamis::synth::{BLOCK, Ledger};
use tamis::view::View;

const USAGE: &str = "\
tamis generate <bytes> [file]  write the fictional ledger
tamis bench <file>             time the engine and the csv crate, one thread each";

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let done = match arguments[..] {
        ["generate", size] => generate(size, &mut io::stdout().lock()),
        ["generate", size, path] => File::create(path).and_then(|mut file| generate(size, &mut file)),
        ["bench", path] => bench(path),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match done {
        // Whoever read the output has seen enough.
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
        _ => ExitCode::SUCCESS,
    }
}

fn generate(size: &str, out: &mut impl Write) -> io::Result<()> {
    let size = size.parse().map_err(|_| io::Error::other("the size is a number of bytes"))?;
    let ledger = Ledger::new(size);
    let (mut piece, mut block) = (vec![0; 64 * BLOCK], Vec::new());
    let mut at = 0;
    while at < ledger.size() {
        let len = (ledger.size() - at).min(piece.len() as u64) as usize;
        ledger.read(at, &mut piece[..len], &mut block);
        out.write_all(&piece[..len])?;
        at += len as u64;
    }
    out.flush()
}

fn guess(text: &[u8]) -> io::Result<Dialect> {
    let head = &text[..text.len().min(256 << 10)];
    dialect(head).map_err(|refusal| io::Error::other(format!("not a CSV file: {refusal:?}")))
}

fn plan(dialect: &Dialect, body: &[u8]) -> (View, Vec<Plan>) {
    let mut width = 0;
    let head = &body[..body.len().min(256 << 10)];
    read(head, dialect.delimiter, |batch| {
        if width == 0 {
            width = batch.record(0).len();
        }
    });
    let mut sample = Sample::new(*dialect, width);
    sample.add(head);
    (View { encoding: dialect.encoding, ..View::default() }, sample.plans())
}

/// Hands over the records of a text in pieces of the size used by the page.
fn read(text: &[u8], delimiter: u8, mut each: impl FnMut(tamis::records::Batch)) {
    let mut reader = Reader::default();
    reader.begin(delimiter, State::Between, text.len() as u64);
    let mut rest = text;
    loop {
        let (piece, after) = rest.split_at(rest.len().min(4 << 20));
        reader.room(piece.len()).copy_from_slice(piece);
        rest = after;
        if !reader.advance(piece.len(), rest.is_empty(), &mut each) {
            return;
        }
    }
}

/// Best of several runs, in gigabytes per second. The file is in memory, so
/// that the disk does not count.
fn bench(path: &str) -> io::Result<()> {
    const RUNS: usize = 5;
    let mut text = Vec::new();
    File::open(path)?.read_to_end(&mut text)?;
    let dialect = guess(&text)?;
    let body = &text[dialect.mark..];
    let (view, plans) = plan(&dialect, body);
    let delimiter = dialect.delimiter;

    let time = |name: &str, work: &mut dyn FnMut() -> u64| {
        let mut best = f64::INFINITY;
        let mut result = 0;
        for _ in 0..RUNS {
            let start = Instant::now();
            result = work();
            best = best.min(start.elapsed().as_secs_f64());
        }
        println!("{name:<44} {:>6.2} GB/s  {result}", body.len() as f64 / best / 1e9);
    };

    time("tamis: follow the quotes", &mut || survey(body, delimiter).passage.to_bits().into());
    time("tamis: find the records", &mut || {
        let mut records = 0;
        read(body, delimiter, |batch| records += batch.len() as u64);
        records
    });
    time("tamis: read every cell", &mut || {
        let (mut scratch, mut bytes) = (Vec::new(), 0);
        read(body, delimiter, |batch| {
            for record in batch.records() {
                bytes += record.raws().map(|raw| content(raw, &mut scratch).len() as u64).sum::<u64>();
            }
        });
        bytes
    });
    time("tamis: profile the columns", &mut || {
        let mut profile = Profile::new(&plans, &view);
        let mut records = 0;
        read(body, delimiter, |batch| {
            profile.batch(&batch, &view, |_| true);
            records += batch.len() as u64;
        });
        records
    });
    time("csv crate: read every cell", &mut || {
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(true)
            .from_reader(body);
        let (mut record, mut bytes) = (csv::ByteRecord::new(), 0);
        while reader.read_byte_record(&mut record).expect("reading from memory") {
            bytes += record.as_slice().len() as u64;
        }
        bytes
    });
    Ok(())
}
