//! Bars of a histogram, chosen from a sample before the file is read, so that
//! the count of each bar is exact after a single pass.

/// Bounds of the bars, in increasing order. They cover what lies between the
/// lowest and the highest half percent of the sample. Two more counts receive
/// what falls outside.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub bounds: Vec<f64>,
}

const MOST_BARS: usize = 60;
/// Counts of a histogram: below, the bars, above.
pub const COUNTS: usize = MOST_BARS + 2;

const DAY: f64 = 86_400.0;
/// Steps for dates, from a second to a century.
const TIMES: [f64; 22] = [
    1.0,
    5.0,
    15.0,
    60.0,
    300.0,
    900.0,
    3_600.0,
    10_800.0,
    21_600.0,
    43_200.0,
    DAY,
    2.0 * DAY,
    7.0 * DAY,
    14.0 * DAY,
    28.0 * DAY,
    91.0 * DAY,
    182.0 * DAY,
    365.25 * DAY,
    730.5 * DAY,
    1826.25 * DAY,
    3652.5 * DAY,
    36_525.0 * DAY,
];

/// Openings of laboratory sieves in hundredths: the twenty preferred numbers of
/// a decade in ISO 3, each about 12 % above the one before.
const OPENINGS: [f64; 20] = [
    100.0, 112.0, 125.0, 140.0, 160.0, 180.0, 200.0, 224.0, 250.0, 280.0, 315.0, 355.0, 400.0, 450.0, 500.0,
    560.0, 630.0, 710.0, 800.0, 900.0,
];

impl Scale {
    /// `dates` tells that the values are seconds, so that a step is a round
    /// number of hours or days.
    pub fn from_sample(values: &mut [f64], dates: bool) -> Option<Self> {
        let last = values.len().checked_sub(1)?;
        values.sort_unstable_by(f64::total_cmp);
        let low = values[last / 200];
        let high = values[last - last / 200];
        let whole = values.iter().all(|value| value.fract() == 0.0);
        let bounds = if dates {
            times(low, high)
        } else {
            // Prices, populations, sizes: most values are near the lowest, and
            // even bars would show a single pile.
            let crowded = values[last * 6 / 10] < low + (high - low) / 10.0;
            let openings = (crowded && low > 0.0 && high / low > 30.0).then(|| openings(low, high, whole));
            openings.flatten().unwrap_or_else(|| even(low, high, whole))
        };
        bounds.iter().all(|bound| bound.is_finite()).then_some(Self { bounds })
    }

    /// Index of a value among the counts.
    #[inline]
    pub fn place(&self, value: f64) -> u8 {
        self.bounds.partition_point(|bound| *bound <= value) as u8
    }

    pub fn counts(&self) -> usize {
        self.bounds.len() + 1
    }
}

/// Bars of the same width, whose bounds are round numbers.
fn even(low: f64, high: f64, whole: bool) -> Vec<f64> {
    let wanted = if high > low { (high - low) / 40.0 } else { 1.0 };
    // The first of 1, 2, 5, 10, 20... that is not below the width wanted.
    let mut power = wanted.log10().floor() as i32;
    let digit = [1.0, 2.0, 5.0].into_iter().find(|digit| decimal(*digit, power) >= wanted * 0.999);
    power += i32::from(digit.is_none());
    let (digit, power) = if whole && power < 0 { (1.0, 0) } else { (digit.unwrap_or(1.0), power) };
    let step = decimal(digit, power);
    let first = (low / step).floor();
    let bars = ((high / step).floor() - first + 1.0).clamp(1.0, MOST_BARS as f64) as usize;
    (0..=bars).map(|bar| decimal((first + bar as f64) * digit, power)).collect()
}

/// Whole days start at midnight: the first bound is a multiple of the step, or
/// of a day when the step is longer.
fn times(low: f64, high: f64) -> Vec<f64> {
    let wanted = (high - low) / 40.0;
    let step = TIMES.iter().copied().find(|step| *step >= wanted).unwrap_or(TIMES[TIMES.len() - 1]);
    let grid = step.min(DAY);
    let first = (low / grid).floor() * grid;
    let bars = ((high - first) / step).floor() + 1.0;
    (0..=bars.clamp(1.0, MOST_BARS as f64) as usize).map(|bar| first + bar as f64 * step).collect()
}

/// Bars that grow like the openings of a stack of sieves: as many as there is
/// room for, 20, 10 or 5 per decade. `None` if there are too many decades.
fn openings(low: f64, high: f64, whole: bool) -> Option<Vec<f64>> {
    // With more than five, some bars would hold no whole number.
    let series: &[usize] = if whole { &[4] } else { &[1, 2, 4] };
    series.iter().find_map(|every| {
        let decade = low.log10().floor() as i32;
        let all = (decade..).flat_map(|power| {
            OPENINGS.iter().step_by(*every).map(move |opening| decimal(*opening, power - 2))
        });
        let mut bounds: Vec<f64> = Vec::new();
        for bound in all {
            if bound <= low {
                bounds.clear();
            }
            bounds.push(bound);
            if bound > high {
                return Some(bounds);
            }
            if bounds.len() > MOST_BARS {
                return None;
            }
        }
        None
    })
}

/// `digits` times a power of ten, without the error that a negative power would
/// bring: 3 tenths are 0.3.
fn decimal(digits: f64, power: i32) -> f64 {
    if power < 0 { digits / 10f64.powi(-power) } else { digits * 10f64.powi(power) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_whole_numbers_have_a_bar_each() {
        let mut values: Vec<f64> = (0..1000).map(|i| f64::from(i % 12)).collect();
        let scale = Scale::from_sample(&mut values, false).unwrap();
        assert_eq!(scale.bounds, (0..=12).map(f64::from).collect::<Vec<_>>());
        assert_eq!([-1.0, 0.0, 11.0, 12.0].map(|value| scale.place(value)), [0, 1, 12, 13]);
    }

    #[test]
    fn bounds_are_round() {
        let mut values: Vec<f64> = (0..100).map(|i| f64::from(i) / 100.0).collect();
        let scale = Scale::from_sample(&mut values, false).unwrap();
        assert_eq!(scale.bounds[..4], [0.0, 0.05, 0.1, 0.15]);
    }

    #[test]
    fn a_far_value_does_not_flatten_the_others() {
        let mut values: Vec<f64> = (0..1000).map(|i| 48.0 + f64::from(i) / 1000.0).collect();
        values.push(1e12);
        let scale = Scale::from_sample(&mut values, false).unwrap();
        assert!(scale.bounds[0] >= 47.9 && scale.bounds[1] <= 48.05 && scale.bounds.len() > 20, "{scale:?}");
        assert_eq!(usize::from(scale.place(1e12)), scale.counts() - 1);
    }

    #[test]
    fn crowded_values_go_through_sieves() {
        let mut prices: Vec<f64> = (0..1000).map(|i| 1.5 * 1.01f64.powi(i)).collect();
        let scale = Scale::from_sample(&mut prices, false).unwrap();
        assert_eq!(scale.bounds[..5], [1.25, 1.6, 2.0, 2.5, 3.15]);
        let mut crowds: Vec<f64> = (0..1000).map(|i| (2.0 * 1.01f64.powi(i)).floor()).collect();
        let scale = Scale::from_sample(&mut crowds, false).unwrap();
        assert_eq!(scale.bounds[..5], [1.6, 2.5, 4.0, 6.3, 10.0]);
    }

    #[test]
    fn any_sample_gives_a_usable_scale() {
        for mut values in [
            vec![5.0],
            vec![0.0, 0.0],
            vec![-3e300, 3e300],
            vec![1e-9, 2e-9, 5e-9],
            vec![0.1; 9],
            vec![1e-300, 1e-300, 1e-300, 1e300],
        ] {
            for dates in [false, true] {
                let scale = Scale::from_sample(&mut values, dates).unwrap();
                assert!((3..=COUNTS).contains(&scale.counts()), "{values:?} {scale:?}");
                assert!(scale.bounds.is_sorted(), "{values:?} {scale:?}");
                assert!(usize::from(scale.place(values[0])) < scale.counts());
            }
        }
        assert_eq!(Scale::from_sample(&mut [], false), None);
    }
}
