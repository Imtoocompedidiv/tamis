//! Sorting of keys with the numbers of their records.
//!
//! Records with the same key stay in the order of the file.

/// Sorts records by their keys of `words` words each, then by number. `keys`
/// gives the words of all the keys. `each` receives, in order, the number of
/// every record, its key, and whether the record before it has the same key.
/// `before` is the key that precedes all of these, if there is one.
///
/// The records often come as several runs already in order, one per chunk of
/// the file; the stable sort of the standard library finds and merges them.
pub fn sort(
    words: usize,
    keys: impl Iterator<Item = u64>,
    records: impl Iterator<Item = u32>,
    before: Option<&[u64]>,
    each: impl FnMut(u32, &[u64], bool),
) {
    match words {
        1 => sort_wide::<1>(keys, records, before, each),
        2 => sort_wide::<2>(keys, records, before, each),
        3 => sort_wide::<3>(keys, records, before, each),
        4 => sort_wide::<4>(keys, records, before, each),
        5 => sort_wide::<5>(keys, records, before, each),
        _ => unreachable!("no key is that wide"),
    }
}

fn sort_wide<const WORDS: usize>(
    mut keys: impl Iterator<Item = u64>,
    records: impl Iterator<Item = u32>,
    before: Option<&[u64]>,
    mut each: impl FnMut(u32, &[u64], bool),
) {
    let mut key = || [(); WORDS].map(|()| keys.next().expect("a key for each record"));
    let mut pairs: Vec<([u64; WORDS], u32)> = records.map(|record| (key(), record)).collect();
    pairs.sort();
    let mut previous = before.map(|key| *key.first_chunk::<WORDS>().expect("a key of this width"));
    for (key, record) in pairs {
        each(record, &key, previous == Some(key));
        previous = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_merged_and_repetitions_marked() {
        let keys = [1, 5, 1, 7, 3, 0, 1, 5, 2, 2];
        let records = [10, 11, 20, 21, 5];
        let mut out = Vec::new();
        let each = |record, key: &[u64], same| out.push((record, key.to_vec(), same));
        sort(2, keys.into_iter(), records.into_iter(), Some(&[1, 5]), each);
        let expected = [
            (10, vec![1, 5], true),
            (21, vec![1, 5], true),
            (11, vec![1, 7], false),
            (5, vec![2, 2], false),
            (20, vec![3, 0], false),
        ];
        assert_eq!(out, expected);
    }
}
