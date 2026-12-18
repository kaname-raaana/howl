//! 网络: the link of a server over the last 10 minutes or hour, as its
//! panel draws it, with the numbers under the chart.

use std::ops::Range;

use howl_client::LinkSample;

use crate::language::Word;
pub use crate::scene::GOOD_LATENCY_MS;
use crate::{scene, strings};

/// The loss above which a point shows as poor: 5 %.
pub const GOOD_LOSS_PERMILLE: u32 = 50;
/// Points on the chart, whatever its span.
pub const POINTS: usize = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    /// A point per sample.
    #[default]
    TenMinutes,
    /// A point per 6 samples.
    Hour,
}

impl Span {
    fn per_point(self) -> usize {
        match self {
            Span::TenMinutes => 1,
            Span::Hour => 6,
        }
    }

    /// The time one point covers.
    pub fn step_secs(self) -> u64 {
        howl_client::PING_INTERVAL.as_secs() * self.per_point() as u64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    /// Before the link came up.
    Unknown,
    /// The link was down all the time.
    Down,
    /// The mean of the round trips, and of the losses of the samples that
    /// heard voice.
    Up {
        rtt_ms: u32,
        loss_permille: Option<u32>,
    },
}

impl Point {
    fn of(samples: &[LinkSample]) -> Point {
        let rtts = samples.iter().filter_map(|s| s.rtt_ms.map(u32::from));
        let losses = samples
            .iter()
            .filter_map(|s| s.loss_permille.map(u32::from));
        match (mean(rtts), samples.is_empty()) {
            (Some(rtt_ms), _) => Point::Up {
                rtt_ms,
                loss_permille: mean(losses),
            },
            (None, true) => Point::Unknown,
            (None, false) => Point::Down,
        }
    }

    pub fn rtt_ms(self) -> Option<u32> {
        match self {
            Point::Up { rtt_ms, .. } => Some(rtt_ms),
            _ => None,
        }
    }

    pub fn loss_permille(self) -> Option<u32> {
        match self {
            Point::Up { loss_permille, .. } => loss_permille,
            _ => None,
        }
    }
}

/// What the network panel draws for one span. The numbers cover the
/// span's samples; each is `None` when none of them has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkTrend {
    pub span: Span,
    /// `POINTS` of them, oldest first; the newest ends now.
    pub points: Vec<Point>,
    /// The last ping's round trip; `None` while the link is down or before
    /// the first ping.
    pub now_ms: Option<u32>,
    pub avg_ms: Option<u32>,
    pub peak_ms: Option<u32>,
    /// The mean change between round trips one after the other.
    pub jitter_ms: Option<u32>,
    pub loss_avg_permille: Option<u32>,
    /// Each run of intervals the link was down.
    pub reconnects: u32,
    /// The top of the latency scale: 200 ms, or the highest point rounded
    /// up to 100 ms.
    pub ceiling_ms: u32,
    /// The top of the loss scale: 10 %, or the highest point rounded up
    /// to 5 %.
    pub loss_ceiling_permille: u32,
}

impl LinkTrend {
    pub fn of(samples: &[LinkSample], span: Span) -> LinkTrend {
        let per = span.per_point();
        let recent = &samples[samples.len().saturating_sub(POINTS * per)..];
        // The points end now, so the oldest ones may come before the
        // history began.
        let before = POINTS * per - recent.len();
        let points: Vec<_> = (0..POINTS)
            .map(|p| {
                let at = |i: usize| (i.saturating_sub(before)).min(recent.len());
                Point::of(&recent[at(p * per)..at((p + 1) * per)])
            })
            .collect();
        let rtts = || recent.iter().filter_map(|s| s.rtt_ms.map(u32::from));
        let changes = recent.windows(2).filter_map(|w| {
            let (a, b) = (w[0].rtt_ms?, w[1].rtt_ms?);
            Some(u32::from(a.abs_diff(b)))
        });
        let losses = recent.iter().filter_map(|s| s.loss_permille.map(u32::from));
        let reconnects = (recent.iter().enumerate())
            .filter(|(i, s)| s.rtt_ms.is_none() && (*i == 0 || recent[i - 1].rtt_ms.is_some()))
            .count() as u32;
        let top = |of: fn(Point) -> Option<u32>| points.iter().filter_map(|p| of(*p)).max();
        let ceiling_ms = top(Point::rtt_ms).unwrap_or(0).div_ceil(100) * 100;
        let loss_ceiling = top(Point::loss_permille).unwrap_or(0).div_ceil(50) * 50;
        LinkTrend {
            span,
            now_ms: samples.last().and_then(|s| s.rtt_ms).map(u32::from),
            avg_ms: mean(rtts()),
            peak_ms: rtts().max(),
            jitter_ms: mean(changes),
            loss_avg_permille: mean(losses),
            reconnects,
            ceiling_ms: ceiling_ms.max(200),
            loss_ceiling_permille: loss_ceiling.max(100),
            points,
        }
    }

    /// Each run of points the link was down, by index.
    pub fn gaps(&self) -> Vec<Range<usize>> {
        let mut gaps = Vec::new();
        let mut start = None;
        for (i, p) in self.points.iter().enumerate() {
            match (p, start) {
                (Point::Down, None) => start = Some(i),
                (Point::Down, Some(_)) => {}
                (_, Some(s)) => {
                    gaps.push(s..i);
                    start = None;
                }
                (_, None) => {}
            }
        }
        gaps.extend(start.map(|s| s..self.points.len()));
        gaps
    }
}

/// One of the numbers under the chart: its name, its value and its unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stat {
    pub label: Word,
    pub value: String,
    pub unit: String,
}

/// The lines of the tip over a point: its round trip, its loss, and
/// when it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tip {
    pub value: String,
    pub loss: String,
    pub time: String,
    pub poor: bool,
}

impl LinkTrend {
    /// The round trip now, as the panel's large number.
    pub fn now(&self) -> String {
        known(self.now_ms.map(|ms| ms.to_string()))
    }

    /// 平均延迟, 抖动, 丢包 and 重连, in that order.
    pub fn stats(&self) -> [Stat; 4] {
        let stat = |label, value, unit: &str| Stat {
            label,
            value,
            unit: unit.to_owned(),
        };
        let ms = |v: Option<u32>| known(v.map(|v| v.to_string()));
        [
            stat(strings::AVG_LATENCY, ms(self.avg_ms), strings::MS),
            stat(strings::JITTER, ms(self.jitter_ms), strings::MS),
            stat(
                strings::PACKET_LOSS,
                known(self.loss_avg_permille.map(strings::tenths)),
                strings::PERCENT,
            ),
            stat(
                strings::RECONNECTS,
                self.reconnects.to_string(),
                &strings::times(self.reconnects),
            ),
        ]
    }

    /// The chart for a screen reader: the stats with the peak.
    pub fn summary(&self) -> String {
        let ms = |v: Option<u32>| known(v.map(strings::round_trip));
        let loss = self.loss_avg_permille.map(percent);
        strings::link_summary(
            &ms(self.avg_ms),
            &ms(self.peak_ms),
            &known(loss),
            self.reconnects,
        )
    }

    /// The tip over point `index`, whose span ends at `now_ms`, in this
    /// device's time.
    pub fn tip(&self, index: usize, now_ms: u64) -> Tip {
        let point = self.points.get(index).copied().unwrap_or(Point::Unknown);
        let value = match (point, self.span) {
            (Point::Up { rtt_ms, .. }, Span::TenMinutes) => strings::round_trip(rtt_ms),
            (Point::Up { rtt_ms, .. }, Span::Hour) => strings::mean_round_trip(rtt_ms),
            (Point::Down, _) => strings::GAP_POINT.get().to_owned(),
            (Point::Unknown, _) => strings::NOT_KNOWN.to_owned(),
        };
        let back = (self.points.len().saturating_sub(index + 1)) as u64;
        let at = now_ms.saturating_sub(back * self.span.step_secs() * 1000);
        Tip {
            value,
            loss: strings::loss_of(&known(point.loss_permille().map(percent))),
            time: match self.span {
                Span::TenMinutes => scene::clock_seconds(at),
                Span::Hour => scene::clock(at),
            },
            poor: point.rtt_ms().is_some_and(poor_latency),
        }
    }
}

fn known(value: Option<String>) -> String {
    value.unwrap_or_else(|| strings::NOT_KNOWN.to_owned())
}

/// A loss as the panel writes it: a percent with one decimal.
fn percent(permille: u32) -> String {
    format!("{}{}", strings::tenths(permille), strings::PERCENT)
}

/// Whether a round trip is too slow for good voice.
pub fn poor_latency(ms: u32) -> bool {
    ms > GOOD_LATENCY_MS
}

/// Whether a loss is too high for good voice.
pub fn poor_loss(permille: u32) -> bool {
    permille > GOOD_LOSS_PERMILLE
}

/// Rounded to the nearest.
fn mean(values: impl Iterator<Item = u32>) -> Option<u32> {
    let (sum, n) = values.fold((0u64, 0u64), |(sum, n), v| (sum + u64::from(v), n + 1));
    (n > 0).then(|| ((sum + n / 2) / n) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(rtt: u16, loss: Option<u16>) -> LinkSample {
        LinkSample {
            rtt_ms: Some(rtt),
            loss_permille: loss,
        }
    }

    const DOWN: LinkSample = LinkSample {
        rtt_ms: None,
        loss_permille: None,
    };

    #[test]
    fn ten_minutes_are_the_last_60_samples_with_the_time_before_unknown() {
        let samples = [up(20, Some(0)), DOWN, up(40, None)];
        let t = LinkTrend::of(&samples, Span::TenMinutes);
        assert_eq!(t.points.len(), POINTS);
        assert!(t.points[..57].iter().all(|p| *p == Point::Unknown));
        assert_eq!(
            t.points[57..],
            [
                Point::Up {
                    rtt_ms: 20,
                    loss_permille: Some(0)
                },
                Point::Down,
                Point::Up {
                    rtt_ms: 40,
                    loss_permille: None
                },
            ]
        );
        let many: Vec<_> = (0..100).map(|ms| up(ms, None)).collect();
        let t = LinkTrend::of(&many, Span::TenMinutes);
        assert_eq!(t.points[0].rtt_ms(), Some(40));
        assert_eq!(t.points[59].rtt_ms(), Some(99));
        assert_eq!(t.avg_ms, Some(70), "40 to 99");
    }

    #[test]
    fn an_hour_is_60_means_of_6_with_a_point_down_only_when_all_were() {
        let mut samples = vec![up(10, None); 360];
        samples[0] = up(100, Some(60));
        samples[1] = DOWN;
        samples[354..].fill(DOWN);
        samples[300] = up(11, Some(10));
        samples[301] = up(12, Some(20));
        samples[302] = up(10, None);
        let t = LinkTrend::of(&samples, Span::Hour);
        assert_eq!(t.points.len(), POINTS);
        assert_eq!(
            t.points[0],
            Point::Up {
                rtt_ms: 28,
                loss_permille: Some(60)
            },
            "(100 + 4 × 10) / 5; the loss of the one that heard voice"
        );
        assert_eq!(
            t.points[50],
            Point::Up {
                rtt_ms: 11,
                loss_permille: Some(15)
            },
            "63 / 6 rounds to 11; 30 / 2"
        );
        assert_eq!(t.points[59], Point::Down);
        assert_eq!(t.gaps(), vec![59..60]);
        let young = LinkTrend::of(&samples[..9], Span::Hour);
        assert_eq!(
            young.points[58].rtt_ms(),
            Some(55),
            "(100 + 10) / 2 of 1 to 3"
        );
        assert_eq!(young.points[57], Point::Unknown);
        assert_eq!(Span::Hour.step_secs(), 60);
    }

    #[test]
    fn the_numbers_cover_the_span_and_skip_what_is_missing() {
        let samples = [
            up(30, Some(0)),
            up(50, None),
            DOWN,
            DOWN,
            up(40, Some(100)),
            DOWN,
            up(10, Some(50)),
        ];
        let t = LinkTrend::of(&samples, Span::TenMinutes);
        assert_eq!(t.now_ms, Some(10));
        assert_eq!(t.avg_ms, Some(33), "130 / 4");
        assert_eq!(t.peak_ms, Some(50));
        assert_eq!(
            t.jitter_ms,
            Some(20),
            "only 30 to 50 are one after the other"
        );
        assert_eq!(t.loss_avg_permille, Some(50));
        assert_eq!(t.reconnects, 2);
        assert_eq!(t.gaps(), [55..57, 58..59]);
        let down = LinkTrend::of(&samples[..4], Span::TenMinutes);
        assert_eq!((down.now_ms, down.reconnects), (None, 1));
    }

    #[test]
    fn an_empty_history_has_no_numbers_and_the_least_scales() {
        let t = LinkTrend::of(&[], Span::Hour);
        assert!(t.points.iter().all(|p| *p == Point::Unknown));
        assert_eq!(
            (
                t.now_ms,
                t.avg_ms,
                t.peak_ms,
                t.jitter_ms,
                t.loss_avg_permille
            ),
            (None, None, None, None, None)
        );
        assert_eq!(
            (t.reconnects, t.ceiling_ms, t.loss_ceiling_permille),
            (0, 200, 100)
        );
        assert!(t.gaps().is_empty());
    }

    #[test]
    fn the_scales_round_the_highest_point_up() {
        let t = LinkTrend::of(&[up(201, Some(101)), up(30, Some(0))], Span::TenMinutes);
        assert_eq!((t.ceiling_ms, t.loss_ceiling_permille), (300, 150));
        let t = LinkTrend::of(&[up(300, Some(150))], Span::TenMinutes);
        assert_eq!((t.ceiling_ms, t.loss_ceiling_permille), (300, 150));
    }

    #[test]
    fn the_numbers_read_with_their_units_and_a_dash_when_unknown() {
        let t = LinkTrend::of(&[up(30, Some(12)), DOWN, up(34, Some(0))], Span::TenMinutes);
        let stats = t.stats().map(|s| (s.label.get(), s.value, s.unit));
        assert_eq!(
            stats,
            [
                ("平均延迟", "32".to_owned(), "ms".to_owned()),
                ("抖动", "—".to_owned(), "ms".to_owned()),
                ("丢包", "0.6".to_owned(), "%".to_owned()),
                ("重连", "1".to_owned(), "次".to_owned()),
            ]
        );
        assert_eq!(t.now(), "34");
        let empty = LinkTrend::of(&[], Span::Hour);
        assert_eq!(empty.now(), "—");
        assert_eq!(
            empty.summary(),
            "近期：平均延迟 —，最高 —，平均丢包 —，重连 0 次"
        );
    }

    #[test]
    fn a_tip_reads_the_point_its_loss_and_its_time() {
        let now = 1_000_000_000;
        let t = LinkTrend::of(&[up(160, Some(12)), DOWN, up(28, None)], Span::TenMinutes);
        let tip = t.tip(57, now);
        assert_eq!(
            (tip.value.as_str(), tip.loss.as_str(), tip.poor),
            ("160 ms", "丢包 1.2%", true)
        );
        assert_eq!(tip.time, scene::clock_seconds(now - 20_000));
        let gap = t.tip(58, now);
        assert_eq!(
            (gap.value.as_str(), gap.loss.as_str()),
            ("重连中", "丢包 —")
        );
        assert_eq!(t.tip(59, now).time, scene::clock_seconds(now));
        assert_eq!(t.tip(0, now).value, "—", "before the history");
        let hour = LinkTrend::of(&[up(28, None)], Span::Hour);
        let tip = hour.tip(59, now);
        assert_eq!(
            (tip.value.as_str(), tip.time),
            ("平均 28 ms", scene::clock(now))
        );
    }

    #[test]
    fn poor_is_above_150_ms_and_above_5_percent() {
        assert!(!poor_latency(150) && poor_latency(151));
        assert!(!poor_loss(50) && poor_loss(51));
    }
}
