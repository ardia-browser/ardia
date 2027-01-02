pub const DAY_MS: i64 = 86_400_000;
pub const HISTORY_WINDOW_MS: i64 = 90 * DAY_MS;
pub const MAX_VISIT_TIMES: usize = 50;
pub const SAME_VISIT_MS: i64 = 1;
pub const SAME_VISIT_MS_F64: f64 = 1.0;

pub const CLEARED_RANGE_PREFIX: &str = "h:cleared:";

#[must_use]
pub fn cleared_range_ms(from: i64, to: i64, now: i64) -> Option<(i64, i64)> {
    let real = 0 <= from && from <= to && to <= now.saturating_add(DAY_MS);
    (real && !is_expired_ms(to, now)).then_some((from, to))
}

#[must_use]
pub fn is_cleared_ms(ranges: &[(i64, i64)], at: i64) -> bool {
    ranges.iter().any(|(from, to)| (*from..=*to).contains(&at))
}

#[must_use]
pub fn near_ms(times: &[i64], t: i64) -> bool {
    times
        .iter()
        .any(|k| k.abs_diff(t) <= SAME_VISIT_MS.unsigned_abs())
}

#[must_use]
pub fn same_visits_ms(a: &[i64], b: &[i64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| y.abs_diff(*x) <= SAME_VISIT_MS.unsigned_abs())
}

#[must_use]
pub fn union_times_ms(a: &[i64], b: &[i64]) -> Vec<i64> {
    let mut all: Vec<i64> = a.iter().chain(b).copied().collect();
    all.sort_unstable();
    let mut out: Vec<i64> = Vec::new();
    for t in all {
        if out
            .last()
            .is_none_or(|last| t.saturating_sub(*last) > SAME_VISIT_MS)
        {
            out.push(t);
        }
    }
    let skip = out.len().saturating_sub(MAX_VISIT_TIMES);
    out.split_off(skip)
}

#[must_use]
pub fn kept_visits_ms(vt: &[i64]) -> Vec<i64> {
    if vt.len() <= MAX_VISIT_TIMES {
        return vt.to_vec();
    }
    union_times_ms(vt, &[])
}

#[must_use]
pub fn near_f64(times: &[f64], t: f64) -> bool {
    times.iter().any(|k| (k - t).abs() <= SAME_VISIT_MS_F64)
}

#[must_use]
pub fn union_times_f64(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut all: Vec<f64> = a
        .iter()
        .chain(b)
        .copied()
        .filter(|t| t.is_finite())
        .collect();
    all.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for t in all {
        if out.last().is_none_or(|last| t - last > SAME_VISIT_MS_F64) {
            out.push(t);
        }
    }
    let skip = out.len().saturating_sub(MAX_VISIT_TIMES);
    out.split_off(skip)
}

#[must_use]
pub fn history_since_ms(now: i64) -> i64 {
    now.saturating_sub(HISTORY_WINDOW_MS)
}

#[must_use]
pub fn is_expired_ms(last_visit: i64, now: i64) -> bool {
    last_visit < history_since_ms(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_deduplicates_within_tolerance_and_caps_newest_fifty() {
        assert_eq!(union_times_ms(&[1, 2, 5], &[3]), vec![1, 3, 5]);
        assert_eq!(
            union_times_f64(&[1.0, 2.0, 5.0], &[3.0]),
            vec![1.0, 3.0, 5.0]
        );
        let many: Vec<i64> = (0..80).map(|i| i * 10).collect();
        let kept = kept_visits_ms(&many);
        assert_eq!(kept.len(), MAX_VISIT_TIMES);
        assert_eq!(kept.first().copied(), Some(300));
        assert_eq!(kept.last().copied(), Some(790));
        assert_eq!(kept_visits_ms(&[50, 10, 11]), vec![50, 10, 11]);
    }

    #[test]
    fn near_same_and_expiry_respect_thresholds() {
        assert!(near_ms(&[100, 200], 101));
        assert!(!near_ms(&[100, 200], 102));
        assert!(near_f64(&[100.0], 99.0));
        assert!(!near_f64(&[100.0], 101.5));
        assert!(same_visits_ms(&[10, 20], &[11, 19]));
        assert!(!same_visits_ms(&[10, 20], &[10, 22]));
        let now = HISTORY_WINDOW_MS + 10_000;
        assert!(is_expired_ms(9_999, now));
        assert!(!is_expired_ms(10_000, now));
    }

    #[test]
    fn union_f64_drops_non_finite_timestamps_without_erasing_valid_visits() {
        assert_eq!(
            union_times_f64(&[-f64::NAN], &[1_000.0, 2_000.0, 3_000.0]),
            vec![1_000.0, 2_000.0, 3_000.0]
        );
        assert_eq!(
            union_times_f64(
                &[f64::NAN, -f64::NAN, f64::NEG_INFINITY, 100.0, f64::INFINITY],
                &[200.0, 100.5, f64::NAN]
            ),
            vec![100.0, 200.0]
        );
        assert_eq!(
            union_times_f64(
                &[f64::NAN, -f64::NAN, f64::INFINITY, f64::NEG_INFINITY],
                &[f64::NAN, f64::INFINITY]
            ),
            Vec::<f64>::new()
        );
        let fifty: Vec<f64> = (1_u32..=50).map(|i| f64::from(i) * 10.0).collect();
        let kept = union_times_f64(&fifty, &[f64::INFINITY, f64::NEG_INFINITY, -f64::NAN]);
        assert_eq!(kept, fifty);
        assert!(!near_f64(&[100.0, f64::NAN, f64::INFINITY], f64::NAN));
        assert!(!near_f64(&[100.0, f64::INFINITY], f64::INFINITY));
    }
}

#[cfg(kani)]
#[kani::proof]
fn expiry_matches_wide_arithmetic() {
    let last = kani::any::<i64>();
    let now = kani::any::<i64>();
    assert_eq!(
        is_expired_ms(last, now),
        i128::from(now) - i128::from(last) > i128::from(HISTORY_WINDOW_MS)
    );
}

#[cfg(kani)]
#[kani::proof]
fn a_cleared_range_never_reaches_past_its_ends_or_a_day_ahead() {
    let (from, to, now, at) = (kani::any(), kani::any(), kani::any(), kani::any());
    let Some(range) = cleared_range_ms(from, to, now) else {
        return;
    };
    assert!(range == (from, to) && from >= 0);
    assert!(i128::from(to) - i128::from(now) <= i128::from(DAY_MS));
    assert!(i128::from(now) - i128::from(to) <= i128::from(HISTORY_WINDOW_MS));
    assert_eq!(is_cleared_ms(&[range], at), from <= at && at <= to);
}

#[test]
fn a_cleared_range_is_refused_when_it_is_backwards_too_old_or_ahead() {
    let now = HISTORY_WINDOW_MS * 2;
    let oldest = history_since_ms(now);
    for (from, to, taken) in [
        (oldest, now, true),
        (now, now, true),
        (0, oldest, true),
        (0, oldest - 1, false),
        (now, now - 1, false),
        (-1, now, false),
        (now, now + DAY_MS, true),
        (now, now + DAY_MS + 1, false),
        (0, i64::MAX, false),
        (i64::MIN, i64::MAX, false),
    ] {
        let range = cleared_range_ms(from, to, now);
        assert_eq!(range, taken.then_some((from, to)), "{from}..{to}");
    }
    let ranges = [(10, 20), (30, 30)];
    let cleared: Vec<i64> = (0..40).filter(|at| is_cleared_ms(&ranges, *at)).collect();
    assert_eq!(cleared, (10..=20).chain([30]).collect::<Vec<_>>());
}

#[test]
fn expiry_at_the_clock_floor() {
    for last in [i64::MIN, i64::MIN + 1, -1, 0, i64::MAX] {
        for now in [
            i64::MIN,
            i64::MIN + HISTORY_WINDOW_MS - 1,
            i64::MIN + HISTORY_WINDOW_MS,
            i64::MIN + HISTORY_WINDOW_MS + 1,
            0,
            i64::MAX,
        ] {
            assert_eq!(
                is_expired_ms(last, now),
                i128::from(now) - i128::from(last) > i128::from(HISTORY_WINDOW_MS)
            );
        }
    }
}
