//! When each feed is next fetched. Nothing here reads a clock or the database: the worker hands in what it knows.
//!
//! A feed waits its period after its last try: the user's interval for it (30 minutes by default, kept between 15 minutes and 24
//! hours), or longer when the feed (`ttl`) or the site (Cache-Control's max-age) asks for more. Each failure in a row doubles
//! that, up to 24 hours. A small offset, drawn from the feed and its last try, keeps feeds added together from being fetched
//! together forever after. A feed never fetched is due at once; a suspended one (gone for good) never is.

/// What the schedule needs of a feed.
#[derive(Debug, Clone, Default)]
pub struct Timing {
    pub feed: i64,
    /// Minutes chosen for this feed.
    pub interval: Option<i64>,
    /// Minutes the feed asks for.
    pub ttl: Option<i64>,
    /// Seconds the site asks for.
    pub max_age: Option<i64>,
    pub tried_at: Option<i64>,
    pub failures: i64,
    pub suspended: bool,
}

pub const DEFAULT_MINUTES: i64 = 30;
const MIN_SECONDS: i64 = 15 * 60;
const MAX_SECONDS: i64 = 24 * 3600;

/// Seconds between two tries of the feed, failures counted.
pub fn period(t: &Timing) -> i64 {
    let chosen = (t.interval.unwrap_or(DEFAULT_MINUTES) * 60).clamp(MIN_SECONDS, MAX_SECONDS);
    let asked = (t.ttl.unwrap_or(0) * 60).max(t.max_age.unwrap_or(0));
    let base = chosen.max(asked).min(MAX_SECONDS);
    let doubled = base.saturating_mul(1 << t.failures.clamp(0, 16));
    doubled.min(MAX_SECONDS)
}

/// When the feed is next due, in seconds since 1970; `None` for a suspended feed.
pub fn due(t: &Timing) -> Option<i64> {
    if t.suspended {
        return None;
    }
    let Some(tried) = t.tried_at else { return Some(i64::MIN) };
    let period = period(t);
    Some(tried + period + offset(t.feed, tried, period / 5))
}

/// The feeds due at `now`, the longest overdue first.
pub fn due_now(timings: &[Timing], now: i64) -> Vec<i64> {
    let mut due: Vec<(i64, i64)> = timings.iter().filter_map(|t| due(t).filter(|&at| at <= now).map(|at| (at, t.feed))).collect();
    due.sort();
    due.into_iter().map(|(_, feed)| feed).collect()
}

/// The next time a feed falls due, if any will.
pub fn next(timings: &[Timing]) -> Option<i64> {
    timings.iter().filter_map(due).min()
}

/// An offset in `0..span` that depends only on the feed and its last try.
fn offset(feed: i64, tried: i64, span: i64) -> i64 {
    if span <= 0 {
        return 0;
    }
    // SplitMix64's finalizer: enough to scatter neighbouring ids and times.
    let mut x = (feed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ tried as u64;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x % span as u64) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(id: i64) -> Timing {
        Timing { feed: id, ..Default::default() }
    }

    #[test]
    fn the_period_takes_the_longest_wish_within_bounds() {
        assert_eq!(period(&feed(1)), 30 * 60);
        assert_eq!(period(&Timing { interval: Some(5), ..feed(1) }), 15 * 60, "no less than 15 minutes");
        assert_eq!(period(&Timing { interval: Some(15), ttl: Some(60), ..feed(1) }), 3600, "the feed's ttl wins when longer");
        assert_eq!(period(&Timing { max_age: Some(7200), ..feed(1) }), 7200, "so does the site's max-age");
        assert_eq!(period(&Timing { ttl: Some(100_000), ..feed(1) }), 24 * 3600, "no more than a day");
    }

    #[test]
    fn each_failure_doubles_the_wait_up_to_a_day() {
        assert_eq!(period(&Timing { failures: 1, ..feed(1) }), 3600);
        assert_eq!(period(&Timing { failures: 3, ..feed(1) }), 4 * 3600);
        assert_eq!(period(&Timing { failures: 40, ..feed(1) }), 24 * 3600);
    }

    #[test]
    fn new_feeds_are_due_at_once_and_suspended_ones_never() {
        let feeds = [feed(1), Timing { suspended: true, ..feed(2) }, Timing { tried_at: Some(1000), ..feed(3) }];
        assert_eq!(due_now(&feeds, 1000), vec![1]);
        assert_eq!(due(&feeds[1]), None);
        let third = due(&feeds[2]).unwrap();
        assert!((1000 + 1800..1000 + 1800 + 360).contains(&third), "{third}");
        assert_eq!(next(&feeds[1..]), Some(third));
    }

    #[test]
    fn feeds_tried_together_spread_out() {
        let feeds: Vec<Timing> = (1..=100).map(|id| Timing { tried_at: Some(1_000_000), ..feed(id) }).collect();
        let mut times: Vec<i64> = feeds.iter().map(|t| due(t).unwrap()).collect();
        times.sort();
        times.dedup();
        assert!(times.len() >= 90, "{} distinct times", times.len());
        assert!(times[times.len() - 1] - times[0] >= 300, "spread over at least 5 minutes of the 6 the offset allows");
        assert!(due_now(&feeds, 1_000_000 + 1800 + 180).len() > 20 && due_now(&feeds, 1_000_000 + 1800 + 180).len() < 80);
    }
}
