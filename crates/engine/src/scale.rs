//! Bars of a histogram, chosen from a sample before the file is read, so that
//! the count of each bar is exact after a single pass.

/// The bars cover what lies between the lowest and the highest half percent of
/// the sample. Two more counts receive what falls outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub low: f64,
    pub step: f64,
    pub bars: u8,
}

pub const MOST_BARS: usize = 60;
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

impl Scale {
    /// `dates` tells that the values are seconds, so that a step is a round
    /// number of hours or days.
    pub fn from_sample(values: &mut [f64], dates: bool) -> Option<Self> {
        let last = values.len().checked_sub(1)?;
        values.sort_unstable_by(f64::total_cmp);
        let low = values[last / 200];
        let high = values[last - last / 200];
        let whole = values.iter().all(|value| value.fract() == 0.0);
        let wanted = (high - low) / 40.0;
        let step = if dates {
            TIMES.iter().copied().find(|step| *step >= wanted).unwrap_or(TIMES[TIMES.len() - 1])
        } else {
            round_step(if wanted > 0.0 { wanted } else { 1.0 }, whole)
        };
        // Whole days start at midnight; the origin of the scale is a multiple
        // of its step, or of a day when the step is longer.
        let grid = if dates { step.min(DAY) } else { step };
        let low = (low / grid).floor() * grid;
        let bars = ((high - low) / step).floor() + 1.0;
        (bars.is_finite() && step.is_finite()).then(|| Self {
            low,
            step,
            bars: bars.clamp(1.0, MOST_BARS as f64) as u8,
        })
    }

    /// Index of a value among the counts.
    #[inline]
    pub fn place(&self, value: f64) -> u8 {
        let bar = (value - self.low) / self.step;
        if bar < 0.0 {
            0
        } else if bar < f64::from(self.bars) {
            bar as u8 + 1
        } else {
            self.bars + 1
        }
    }
}

/// The first of 1, 2, 5, 10, 20... that is not below `wanted`.
fn round_step(wanted: f64, whole: bool) -> f64 {
    let power = 10f64.powf(wanted.log10().floor());
    let step =
        [1.0, 2.0, 5.0, 10.0].into_iter().map(|digit| digit * power).find(|step| *step >= wanted * 0.999);
    let step = step.unwrap_or(10.0 * power);
    if whole { step.max(1.0) } else { step }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_whole_numbers_have_a_bar_each() {
        let mut values: Vec<f64> = (0..1000).map(|i| f64::from(i % 12)).collect();
        let scale = Scale::from_sample(&mut values, false).unwrap();
        assert_eq!(scale, Scale { low: 0.0, step: 1.0, bars: 12 });
        assert_eq!([-1.0, 0.0, 11.0, 12.0].map(|value| scale.place(value)), [0, 1, 12, 13]);
    }

    #[test]
    fn a_far_value_does_not_flatten_the_others() {
        let mut values: Vec<f64> = (0..1000).map(|i| 48.0 + f64::from(i) / 1000.0).collect();
        values.push(1e12);
        let scale = Scale::from_sample(&mut values, false).unwrap();
        assert!(scale.low >= 47.9 && scale.step <= 0.05 && scale.bars >= 20, "{scale:?}");
        assert_eq!(scale.place(1e12), scale.bars + 1);
    }

    #[test]
    fn any_sample_gives_a_usable_scale() {
        for mut values in
            [vec![5.0], vec![0.0, 0.0], vec![-3e300, 3e300], vec![1e-9, 2e-9, 5e-9], vec![0.1; 9]]
        {
            for dates in [false, true] {
                let scale = Scale::from_sample(&mut values, dates).unwrap();
                assert!(
                    scale.step > 0.0 && (1..=MOST_BARS as u8).contains(&scale.bars),
                    "{values:?} {scale:?}"
                );
                assert!(scale.place(values[0]) <= scale.bars + 1);
            }
        }
        assert_eq!(Scale::from_sample(&mut [], false), None);
    }
}
