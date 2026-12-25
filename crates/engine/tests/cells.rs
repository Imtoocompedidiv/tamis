//! The same cells as the `csv` crate, wherever the file is cut.

mod common;

use common::{Random, cells_in_chunks, cells_up_to, for_each_text, reference};

/// Every file of up to seven bytes made of a letter, a quote, a comma and the
/// two line ends, cut at every pair of places.
#[test]
fn every_short_file_cut_everywhere() {
    for len in 0..=7 {
        for_each_text(b"a\",\n\r", len, |file| {
            let expected = reference(file, b',');
            for first in 0..=len {
                for second in first..=len {
                    let cells = cells_in_chunks(file, b',', &[first, second], 64);
                    assert_eq!(cells, expected, "{:?} cut at {first} and {second}", file.escape_ascii());
                }
            }
        });
    }
}

/// The files with a quirk each, cut at every byte. The page finds how they are
/// written, which is checked by `tests/compare.py`.
#[test]
fn corpus_cut_at_every_byte() {
    let corpus = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus");
    let mut files = 0;
    for entry in std::fs::read_dir(corpus).expect("the corpus") {
        let path = entry.expect("a file").path();
        let file = std::fs::read(&path).expect("a file");
        if path.extension().is_some_and(|extension| extension == "json") {
            continue;
        }
        // The crate leaves out the byte order mark, like the page.
        let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&file);
        let step = 1 + file.len() / 1000;
        for delimiter in *b",;\t|" {
            let expected = reference(file, delimiter);
            for cut in (0..=file.len()).step_by(step) {
                assert_eq!(
                    cells_in_chunks(file, delimiter, &[cut], 1 << 16),
                    expected,
                    "{path:?} cut at {cut}"
                );
            }
        }
        files += 1;
    }
    assert!(files > 20);
}

/// Longer files, against the edges of the 64-byte blocks.
#[test]
fn random_files_cut_at_random() {
    let mut random = Random::from_environment("random_files_cut_at_random");
    for _ in 0..random.rounds(60_000) {
        let len = random.below(400);
        let file = random.csv(len);
        let mut cuts: Vec<usize> = (0..random.below(6)).map(|_| random.below(file.len() + 1)).collect();
        cuts.sort_unstable();
        let piece = 1 + random.below(130);
        assert_eq!(
            cells_in_chunks(&file, b',', &cuts, piece),
            reference(&file, b','),
            "{:?} cut at {cuts:?} in pieces of {piece}",
            file.escape_ascii()
        );
    }
}

/// Every single place, for files a little longer.
#[test]
fn random_files_cut_at_every_byte() {
    let mut random = Random::from_environment("random_files_cut_at_every_byte");
    for _ in 0..random.rounds(2_000) {
        let len = random.below(200);
        let file = random.csv(len);
        let expected = reference(&file, b',');
        for cut in 0..=file.len() {
            let cells = cells_in_chunks(&file, b',', &[cut], 1 << 20);
            assert_eq!(cells, expected, "{:?} cut at {cut}", file.escape_ascii());
        }
    }
}

/// A record that is too long is cut, and the others stay what they are. Often
/// it comes from a quote that nobody closed.
#[test]
fn giant_records_are_cut_and_hurt_no_other() {
    let mut random = Random::from_environment("giant_records_are_cut_and_hurt_no_other");
    for _ in 0..random.rounds(4_000) {
        let mut file = random.csv(300);
        let place = random.below(file.len());
        file.splice(place..place, b"\"never closed, ".iter().copied());
        let mut cuts: Vec<usize> = (0..8).map(|_| random.below(file.len() + 1)).collect();
        cuts.sort_unstable();
        let (piece, longest) = (1 + random.below(20), 40 + random.below(200));
        let cells = cells_up_to(&file, b',', &cuts, piece, longest);
        let expected = reference(&file, b',');
        assert_eq!(cells.len(), expected.len(), "{:?} cut at {cuts:?}", file.escape_ascii());
        for (read, expected) in cells.iter().zip(&expected) {
            if read == expected {
                continue;
            }
            // What is left is a beginning, and the record was longer than the
            // limit even with every byte written as two.
            let written: usize = expected.iter().map(|cell| 2 * cell.len() + 3).sum();
            assert!(written > longest, "{:?} cut at {cuts:?}", file.escape_ascii());
            let last = read.len() - 1;
            assert_eq!(read[..last], expected[..last]);
            // A cut between two quotes that stand for one leaves the first.
            let kept = read[last].strip_suffix(b"\"").unwrap_or(&read[last]);
            assert!(expected[last].starts_with(kept), "{:?} cut at {cuts:?}", file.escape_ascii());
        }
    }
}
