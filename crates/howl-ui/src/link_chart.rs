//! 网络: the panel's chart of a `LinkTrend`, the latency curve over its
//! span with the loss bars under it: its geometry, which the tests read,
//! and the canvas that draws it, the same on every platform.

use nsh_core::canvas::{
    CanvasGradient, CanvasTextAlign, CanvasTextBaseline, FillRule, LineCap, LineJoin, svg_path,
};
use nsh_core::prelude::*;

use crate::scene::Signal;
use crate::strings;
use crate::theme::{
    DURATION_HALO, FONT_NET_AXIS, FONT_NET_HEADING, Font, HALO_FROM, HALO_TO, NET_DASH,
    NET_DASH_GAP, NET_DOT, NET_HALO, NET_LINE, NET_LOSS, NET_REFERENCE, NET_TIP_WIDTH,
    OPACITY_AREA, OPACITY_CROSSHAIR, OPACITY_GAP, OPACITY_HALO, OPACITY_LOSS, OPACITY_REFERENCE,
    Palette, colors,
};
use crate::trend::{GOOD_LATENCY_MS, GOOD_LOSS_PERMILLE, LinkTrend, Span, poor_latency, poor_loss};

/// The y-axis labels' column, left of the plot.
const AXIS: f32 = 28.0;
/// Above the latency curve's top.
const TOP: f32 = 8.0;
/// From the latency curve's bottom to the loss bars' top, where 丢包 sits.
const LOSS_GAP: f32 = 30.0;
/// Under the loss bars, the x labels' row.
const AXIS_ROW: f32 = 18.0;
/// Between an axis label and what it names.
const LABEL_GAP: f32 = 6.0;
/// Between a line and the label above it.
const ABOVE: f32 = 4.0;
/// 丢包's middle line, under the curve's bottom.
const HEADING: f32 = 16.0;
/// Between two loss bars, and the least a bar is wide or tall.
const BAR_GAP: f32 = 2.0;
const BAR_MIN: f32 = 1.5;

/// The chart of one `LinkTrend`, `width` wide, its latency curve `plot`
/// tall. Lengths are points from the chart's top left.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkChart {
    pub width: f32,
    pub height: f32,
    /// The plot's sides. Right of it stays room for the end dot's halo,
    /// so the canvas draws nothing outside itself.
    pub left: f32,
    pub right: f32,
    top: f32,
    bottom: f32,
    loss_bottom: f32,
    /// Each point's place on the curve while the link was up.
    places: Vec<Option<(f32, f32)>>,
    /// The latency grid, every 100 ms, and the loss bars' baseline.
    pub grid: Vec<f32>,
    /// The dashed lines where latency and loss turn poor.
    pub poor_y: f32,
    pub loss_poor_y: f32,
    /// The curve, one piece per run of points the link was up.
    pub curves: Vec<Curve>,
    /// Where the link was down, from x to x.
    pub gaps: Vec<(f32, f32)>,
    pub bars: Vec<Bar>,
    /// The newest point, while the link is up.
    pub end: Option<Dot>,
    pub labels: Vec<Label>,
    /// What a screen reader says for the chart.
    pub summary: String,
}

/// A monotone cubic through its points: no bump past a point's value.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub start: (f32, f32),
    /// Each segment's two control points and its end.
    pub segments: Vec<[(f32, f32); 3]>,
}

/// A loss bar, rounded at its top, from `top` down to the baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub x: f32,
    pub width: f32,
    pub top: f32,
    pub poor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub poor: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    /// Where the text's `align` side is, and its middle line.
    pub x: f32,
    pub y: f32,
    pub align: Align,
    pub kind: LabelKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelKind {
    /// Scales, times and gaps: small, in tertiary text.
    Axis,
    /// The poor lines' labels: small, in secondary text.
    Threshold,
    /// 丢包, as the card's 延迟 above it.
    Heading,
}

/// The crosshair at a point: its x, the dot where the link was up, and
/// the left edge of a tip `NET_TIP_WIDTH` wide that stays in the chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hover {
    pub index: usize,
    pub x: f32,
    pub dot: Option<Dot>,
    pub tip_x: f32,
}

impl LinkChart {
    pub fn of(trend: &LinkTrend, width: f32, plot: f32) -> LinkChart {
        let (left, right, top, bottom) = (AXIS, width - NET_HALO * HALO_TO, TOP, plot);
        let loss_top = plot + LOSS_GAP;
        let loss_bottom = loss_top + NET_LOSS;
        let n = trend.points.len();
        let x = |i: usize| left + i as f32 / (n.max(2) - 1) as f32 * (right - left);
        let ceiling = trend.ceiling_ms as f32;
        let y = |ms: u32| top + (1.0 - ms as f32 / ceiling) * (bottom - top);
        let loss_ceiling = trend.loss_ceiling_permille as f32;
        let loss_y = |p: u32| loss_bottom - p as f32 / loss_ceiling * NET_LOSS;

        let places: Vec<_> = (trend.points.iter().enumerate())
            .map(|(i, p)| p.rtt_ms().map(|ms| (x(i), y(ms))))
            .collect();
        let curves = places
            .split(Option::is_none)
            .filter(|run| !run.is_empty())
            .map(|run| monotone(&run.iter().flatten().copied().collect::<Vec<_>>()))
            .collect();
        let gaps: Vec<(f32, f32)> = (trend.gaps().into_iter())
            .map(|g| (x(g.start.saturating_sub(1)), x(g.end.min(n - 1))))
            .collect();
        let slot = (right - left) / n as f32;
        let bar = (slot - BAR_GAP).max(BAR_MIN);
        let bars = (trend.points.iter().enumerate())
            .filter_map(|(i, p)| {
                let loss = p.loss_permille().filter(|l| *l > 0)?;
                let top = loss_y(loss);
                (loss_bottom - top >= BAR_MIN).then_some(Bar {
                    x: left + i as f32 * slot + (slot - bar) / 2.0,
                    width: bar,
                    top,
                    poor: poor_loss(loss),
                })
            })
            .collect();
        let end = (trend.points.last().and_then(|p| p.rtt_ms())).map(|ms| Dot {
            x: x(n - 1),
            y: y(ms),
            poor: poor_latency(ms),
        });

        let label = |text: String, x, y, align, kind| Label {
            text,
            x,
            y,
            align,
            kind,
        };
        let mut labels: Vec<Label> = (0..=trend.ceiling_ms)
            .step_by(100)
            .map(|ms| {
                let at = y(ms);
                label(
                    ms.to_string(),
                    left - LABEL_GAP,
                    at,
                    Align::End,
                    LabelKind::Axis,
                )
            })
            .collect();
        let axis = left - LABEL_GAP;
        labels.extend([
            label("0".into(), axis, loss_bottom, Align::End, LabelKind::Axis),
            label(
                strings::permille(GOOD_LOSS_PERMILLE),
                axis,
                loss_y(GOOD_LOSS_PERMILLE),
                Align::End,
                LabelKind::Threshold,
            ),
            label(
                strings::poor_above(GOOD_LATENCY_MS),
                right,
                y(GOOD_LATENCY_MS) - ABOVE - FONT_NET_AXIS.line / 2.0,
                Align::End,
                LabelKind::Threshold,
            ),
            label(
                strings::PACKET_LOSS.get().to_owned(),
                0.0,
                plot + HEADING,
                Align::Start,
                LabelKind::Heading,
            ),
        ]);
        labels.extend(gaps.iter().map(|(a, b)| {
            label(
                strings::RECONNECT_GAP.get().to_owned(),
                (a + b) / 2.0,
                top + ABOVE + FONT_NET_AXIS.line / 2.0,
                Align::Middle,
                LabelKind::Axis,
            )
        }));
        let below = loss_bottom + LABEL_GAP + FONT_NET_AXIS.line / 2.0;
        let [oldest, middle] = match trend.span {
            Span::TenMinutes => [10, 5].map(strings::minutes_ago),
            Span::Hour => [strings::hours_ago(1), strings::minutes_ago(30)],
        };
        labels.extend([
            label(oldest, left, below, Align::Start, LabelKind::Axis),
            label(
                middle,
                (left + right) / 2.0,
                below,
                Align::Middle,
                LabelKind::Axis,
            ),
            label(
                strings::NOW.get().to_owned(),
                right,
                below,
                Align::End,
                LabelKind::Axis,
            ),
        ]);

        LinkChart {
            width,
            height: loss_bottom + AXIS_ROW,
            left,
            right,
            top,
            bottom,
            loss_bottom,
            grid: (0..=trend.ceiling_ms)
                .step_by(100)
                .map(y)
                .chain([loss_bottom])
                .collect(),
            poor_y: y(GOOD_LATENCY_MS),
            loss_poor_y: loss_y(GOOD_LOSS_PERMILLE),
            places,
            curves,
            gaps,
            bars,
            end,
            labels,
            summary: trend.summary(),
        }
    }

    /// The point nearest to `x`.
    pub fn index_at(&self, x: f32) -> usize {
        let last = self.places.len().saturating_sub(1);
        let k = ((x - self.left) / (self.right - self.left)).clamp(0.0, 1.0);
        (k * last as f32).round() as usize
    }

    pub fn hover(&self, index: usize) -> Hover {
        let last = self.places.len().saturating_sub(1).max(1);
        let index = index.min(last);
        let x = self.left + index as f32 / last as f32 * (self.right - self.left);
        let dot = self.places.get(index).copied().flatten().map(|(x, y)| Dot {
            x,
            y,
            poor: y < self.poor_y,
        });
        let tip_x = (x - NET_TIP_WIDTH / 2.0).clamp(0.0, (self.width - NET_TIP_WIDTH).max(0.0));
        Hover {
            index,
            x,
            dot,
            tip_x,
        }
    }

    /// The top of the area under the curve; the bottom when there is
    /// none.
    fn area_top(&self) -> f32 {
        let ys = self.places.iter().flatten().map(|(_, y)| *y);
        ys.fold(self.bottom, f32::min)
    }

    /// The chart on `surface`, the crosshair at `hover`, and the end dot's
    /// halo when it moves.
    fn painter(
        &self,
        p: &Palette,
        hover: Option<usize>,
        surface: Rgba,
        halo: Option<&Halo>,
    ) -> Painter {
        let w = self.right;
        let mut painter = Painter::new().line_width(1.0).stroke_color(p.line);
        for y in &self.grid {
            painter = painter
                .begin_path()
                .move_to(self.left, *y)
                .line_to(w, *y)
                .stroke();
        }
        painter = painter.fill_color(p.text_primary.opacity(OPACITY_GAP));
        for (a, b) in &self.gaps {
            painter = painter.fill_svg(&format!("M{a} {}H{b}V{}H{a}Z", self.top, self.loss_bottom));
        }
        // The area fades from its highest point down to the axis.
        let area_top = self.area_top();
        if area_top < self.bottom {
            let fade = CanvasGradient::linear(
                point(px(0.0), px(area_top)),
                point(px(0.0), px(self.bottom)),
            )
            .add_color_stop(Percentage(0.0), p.accent.alpha(OPACITY_AREA))
            .add_color_stop(Percentage(1.0), p.accent.alpha(0.0));
            painter = painter.fill_style(fade).begin_path();
            for c in &self.curves {
                let last = c.segments.last().map_or(c.start, |s| s[2]);
                painter = trace(painter.move_to(c.start.0, c.start.1), c)
                    .line_to(last.0, self.bottom)
                    .line_to(c.start.0, self.bottom)
                    .close_path();
            }
            painter = painter.fill();
        }
        painter = painter
            .stroke_color(p.text_secondary.opacity(OPACITY_REFERENCE))
            .line_width(NET_REFERENCE)
            .line_dash(&[px(NET_DASH), px(NET_DASH_GAP)])
            .begin_path();
        for y in [self.poor_y, self.loss_poor_y] {
            painter = painter.move_to(self.left, y).line_to(w, y);
        }
        painter = painter
            .stroke()
            .line_dash(&[])
            .line_width(NET_LINE)
            .line_cap(LineCap::Round)
            .line_join(LineJoin::Round);
        let line = |painter: Painter, ink: Rgba| {
            let mut painter = painter.stroke_color(ink).begin_path();
            for c in &self.curves {
                painter = trace(painter.move_to(c.start.0, c.start.1), c);
            }
            painter.stroke()
        };
        // Above the poor line the curve turns warning.
        let above = svg_path(&format!("M0 0H{}V{}H0Z", self.width, self.poor_y));
        painter = line(painter, p.accent)
            .save()
            .clip_path(&above, FillRule::NonZero);
        painter = line(painter, p.warning).restore();
        for bar in &self.bars {
            let ink = if bar.poor {
                p.warning
            } else {
                p.text_secondary.opacity(OPACITY_LOSS)
            };
            painter = painter
                .fill_color(ink)
                .fill_svg(&rounded_top(bar, self.loss_bottom));
        }
        if let Some(end) = self.end {
            let ink = link_ink(end.poor, p);
            if let Some(halo) = halo {
                painter = painter
                    .global_alpha(&halo.alpha)
                    .fill_color(ink)
                    .begin_path()
                    .arc(end.x, end.y, &halo.radius, Radians(0.0), Radians(TAU))
                    .fill()
                    .global_alpha(1.0);
            }
            painter = dot(painter, end, ink, surface);
        }
        if let Some(i) = hover {
            let h = self.hover(i);
            painter = painter
                .stroke_color(p.text_primary.opacity(OPACITY_CROSSHAIR))
                .line_width(1.0)
                .begin_path()
                .move_to(h.x, self.top)
                .line_to(h.x, self.loss_bottom)
                .stroke();
            if let Some(d) = h.dot {
                painter = dot(painter, d, link_ink(d.poor, p), surface);
            }
        }
        painter = painter.text_baseline(CanvasTextBaseline::Middle);
        for l in &self.labels {
            let (font, ink) = match l.kind {
                LabelKind::Axis => (FONT_NET_AXIS, p.text_tertiary),
                LabelKind::Threshold => (FONT_NET_AXIS, p.text_secondary),
                LabelKind::Heading => (FONT_NET_HEADING, p.text_secondary),
            };
            let align = match l.align {
                Align::Start => CanvasTextAlign::Left,
                Align::Middle => CanvasTextAlign::Center,
                Align::End => CanvasTextAlign::Right,
            };
            painter = painter
                .font(&css_font(font))
                .fill_color(ink)
                .text_align(align)
                .fill_text(&l.text, l.x, l.y);
        }
        painter
    }
}

const TAU: f32 = std::f32::consts::TAU;

/// The ink of the link's state: accent, or warning when poor.
pub fn link_ink(poor: bool, p: &Palette) -> Rgba {
    if poor { p.warning } else { p.accent }
}

/// The ink of the panel's state chip, its glyph's lit bars included.
pub fn chip_ink(signal: Signal, p: &Palette) -> Rgba {
    crate::icons::signal_ink(signal, p.accent, p)
}

/// The chart `chart` gives, with the crosshair at `hover`, on `surface`,
/// which rings the dots. The end dot's halo pulses unless the user asks
/// for less motion. Spoken as one image: the span's numbers.
pub fn link_chart(
    chart: impl Fn() -> LinkChart + 'static,
    hover: impl Fn() -> Option<usize> + 'static,
    surface: impl Fn() -> Rgba + 'static,
) -> CanvasView {
    let chart = computed(chart);
    let progress = animated_value(1.0);
    let halo = Halo {
        radius: progress.interpolate(&[0.0, 1.0], &[NET_HALO * HALO_FROM, NET_HALO * HALO_TO]),
        alpha: progress.interpolate(&[0.0, 1.0], &[OPACITY_HALO, 0.0]),
    };
    effect(move || {
        // At its end the halo is gone.
        progress.set(1.0);
        if !reduce_motion() {
            let _ = progress.keyframes(
                [Keyframe::at(0.0, 0.0), Keyframe::at(1.0, 1.0)],
                KeyframeTiming::new(DURATION_HALO)
                    .easing(Easing::EaseOut)
                    .infinite(),
            );
        }
    });
    canvas(move || chart.with(|c| c.painter(&colors(), hover(), surface(), Some(&halo))))
        .w(move || px(chart.with(|c| c.width)))
        .h(move || px(chart.with(|c| c.height)))
        .flex_none()
        .role(AccessibilityRole::Image)
        .label(move || chart.with(|c| c.summary.clone()))
}

/// The end dot's halo: its radius and its opacity as it spreads.
struct Halo {
    radius: AnimatedNode,
    alpha: AnimatedNode,
}

fn dot(painter: Painter, d: Dot, ink: Rgba, ring: Rgba) -> Painter {
    painter
        .fill_color(ink)
        .stroke_color(ring)
        .line_width(NET_LINE)
        .begin_path()
        .arc(d.x, d.y, NET_DOT, Radians(0.0), Radians(TAU))
        .fill()
        .stroke()
}

fn trace(mut painter: Painter, c: &Curve) -> Painter {
    for [a, b, to] in &c.segments {
        let at = |(x, y): (f32, f32)| point(px(x), px(y));
        painter = painter.bezier_curve_to(at(*a), at(*b), at(*to));
    }
    painter
}

/// A bar from the baseline up, its top corners round.
fn rounded_top(bar: &Bar, base: f32) -> String {
    let r = BAR_MIN.min(bar.width / 2.0);
    let (x, y, w) = (bar.x, bar.top, bar.width);
    format!(
        "M{x} {base}V{}A{r} {r} 0 0 1 {} {y}H{}A{r} {r} 0 0 1 {} {}V{base}Z",
        y + r,
        x + r,
        x + w - r,
        x + w,
        y + r
    )
}

/// A text token as a canvas font, with figures of one width.
fn css_font(f: Font) -> String {
    format!("tabular-nums {} {}px system-ui", f.weight, f.size)
}

/// A monotone cubic through `points` (Fritsch–Carlson): the tangent at a
/// peak or a valley is flat, and tangents are scaled down where they
/// would overshoot.
fn monotone(points: &[(f32, f32)]) -> Curve {
    let n = points.len();
    let start = points[0];
    if n < 2 {
        return Curve {
            start,
            segments: Vec::new(),
        };
    }
    let slope: Vec<f32> = (points.windows(2))
        .map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0))
        .collect();
    let mut t = Vec::with_capacity(n);
    t.push(slope[0]);
    for i in 1..n - 1 {
        let (a, b) = (slope[i - 1], slope[i]);
        t.push(if a * b <= 0.0 { 0.0 } else { (a + b) / 2.0 });
    }
    t.push(slope[n - 2]);
    for i in 0..n - 1 {
        let m = slope[i];
        if m == 0.0 {
            t[i] = 0.0;
            t[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (t[i] / m, t[i + 1] / m);
        let s = a * a + b * b;
        if s > 9.0 {
            let k = 3.0 / s.sqrt();
            t[i] = k * a * m;
            t[i + 1] = k * b * m;
        }
    }
    let segments = (0..n - 1)
        .map(|i| {
            let (p, q) = (points[i], points[i + 1]);
            let dx = (q.0 - p.0) / 3.0;
            [
                (p.0 + dx, p.1 + t[i] * dx),
                (q.0 - dx, q.1 - t[i + 1] * dx),
                q,
            ]
        })
        .collect();
    Curve { start, segments }
}

#[cfg(test)]
mod tests {
    use howl_client::LinkSample;
    use nsh_core::canvas::CanvasOp;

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

    fn chart(samples: &[LinkSample]) -> LinkChart {
        LinkChart::of(&LinkTrend::of(samples, Span::TenMinutes), 328.0, 120.0)
    }

    fn texts(c: &LinkChart) -> Vec<&str> {
        c.labels.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_gap_splits_the_line_and_makes_one_labelled_band() {
        let mut samples = vec![up(30, None); 60];
        samples[40..44].fill(DOWN);
        let c = chart(&samples);
        assert_eq!(c.curves.len(), 2);
        assert_eq!(c.curves[0].segments.len(), 39, "40 points");
        assert_eq!(c.curves[1].segments.len(), 15, "16 points");
        let [(from, to)] = c.gaps[..] else {
            panic!("one band: {:?}", c.gaps)
        };
        let before = c.curves[0].segments[38][2].0;
        let after = c.curves[1].start.0;
        assert_eq!(
            (from, to),
            (before, after),
            "from the last point up to the next"
        );
        let band = (c.labels.iter())
            .filter(|l| l.text == "重连")
            .map(|l| l.x)
            .collect::<Vec<_>>();
        assert_eq!(band, [(from + to) / 2.0]);
    }

    #[test]
    fn a_link_down_now_has_a_band_to_the_end_and_no_end_dot() {
        let mut samples = vec![up(30, None); 60];
        samples[58..].fill(DOWN);
        let c = chart(&samples);
        assert_eq!(c.gaps.len(), 1);
        assert_eq!(c.gaps[0].1, c.right);
        assert_eq!(c.end, None);
        assert_eq!(chart(&samples[..58]).end.map(|d| d.poor), Some(false));
    }

    #[test]
    fn the_time_before_history_draws_nothing() {
        let c = chart(&[up(30, Some(10)), up(40, Some(10))]);
        assert_eq!(c.curves.len(), 1);
        assert!(c.gaps.is_empty());
        assert_eq!(c.bars.len(), 2);
        assert_eq!(c.end.map(|d| d.x), Some(c.right), "the newest at the right");
    }

    #[test]
    fn loss_over_5_percent_is_a_poor_bar_and_none_is_no_bar() {
        let c = chart(&[
            up(30, Some(50)),
            up(30, Some(51)),
            up(30, Some(0)),
            up(30, None),
        ]);
        assert_eq!(
            c.bars.iter().map(|b| b.poor).collect::<Vec<_>>(),
            [false, true]
        );
        assert!(c.bars[1].top < c.bars[0].top, "taller");
        let at_threshold = c.bars[0].top;
        assert!(
            (at_threshold - c.loss_poor_y).abs() < 0.01,
            "5% reaches the dashed line"
        );
    }

    #[test]
    fn the_150_ms_line_sits_where_150_falls_on_the_scale() {
        let low = chart(&[up(30, None)]);
        let high = chart(&[up(300, None)]);
        let at = |ms: f32, ceiling: f32| TOP + (1.0 - ms / ceiling) * (120.0 - TOP);
        assert_eq!(low.poor_y, at(150.0, 200.0));
        assert_eq!(high.poor_y, at(150.0, 300.0));
        assert!(high.poor_y > low.poor_y, "a higher scale lowers the line");
        assert_eq!(high.end.map(|d| d.poor), Some(true));
        assert!(texts(&high).contains(&"较差 150 ms"));
        let ticks = ["0", "100", "200", "300"];
        assert!(ticks.iter().all(|t| texts(&high).contains(t)));
        assert!(!texts(&low).contains(&"300"));
    }

    #[test]
    fn the_x_labels_follow_the_span() {
        let ten = chart(&[up(30, None)]);
        fn x(c: &LinkChart) -> Vec<&str> {
            let all = texts(c);
            all[all.len() - 3..].to_vec()
        }
        assert_eq!(x(&ten), ["10 分钟前", "5 分钟前", "现在"]);
        let hour = LinkChart::of(&LinkTrend::of(&[up(30, None)], Span::Hour), 328.0, 120.0);
        assert_eq!(x(&hour), ["1 小时前", "30 分钟前", "现在"]);
    }

    #[test]
    fn hover_finds_the_nearest_point_and_keeps_the_tip_inside() {
        let mut samples = vec![up(30, None); 60];
        samples[30] = DOWN;
        let c = chart(&samples);
        assert_eq!(c.index_at(0.0), 0);
        assert_eq!(c.index_at(c.width + 50.0), 59);
        let step = (c.right - c.left) / 59.0;
        assert_eq!(c.index_at(c.left + step * 10.4), 10);
        assert_eq!(c.index_at(c.left + step * 10.6), 11);
        let h = c.hover(10);
        assert_eq!(h.x, c.left + step * 10.0);
        assert!(h.dot.is_some());
        assert_eq!(c.hover(30).dot, None, "no dot where the link was down");
        assert_eq!(c.hover(0).tip_x, 0.0);
        assert_eq!(c.hover(59).tip_x, c.width - NET_TIP_WIDTH);
    }

    #[test]
    fn the_curve_never_bumps_past_its_points() {
        let c = chart(&[up(20, None), up(80, None), up(90, None), up(30, None)]);
        let curve = &c.curves[0];
        let mut from = curve.start;
        for [a, b, to] in &curve.segments {
            let (lo, hi) = (from.1.min(to.1), from.1.max(to.1));
            for y in [a.1, b.1] {
                assert!(y >= lo - 0.01 && y <= hi + 0.01, "{y} outside {lo}..{hi}");
            }
            from = *to;
        }
        assert_eq!(from, c.end.map(|d| (d.x, d.y)).unwrap());
    }

    #[test]
    fn the_chart_is_spoken_as_its_numbers() {
        let c = chart(&[up(20, Some(10)), DOWN, up(40, Some(6))]);
        assert_eq!(
            c.summary,
            "近期：平均延迟 30 ms，最高 40 ms，平均丢包 0.8%，重连 1 次"
        );
    }

    /// Every label is drawn as text, the area fades, and a crosshair
    /// over a gap or before the history draws without a dot.
    #[test]
    fn the_canvas_draws_every_label() {
        let p = crate::theme::Theme::Light.palette();
        let mut samples = vec![up(30, Some(10)); 30];
        samples[10..13].fill(DOWN);
        samples.push(up(260, Some(80)));
        for c in [chart(&samples), chart(&[]), chart(&[DOWN; 5])] {
            for hover in [None, Some(0), Some(11), Some(59)] {
                let drawing = c.painter(&p, hover, p.surface_popover, None).finish();
                let drawn: Vec<&str> = (drawing.ops.iter())
                    .filter_map(|op| match op {
                        CanvasOp::FillText { text, .. } => Some(text.as_ref()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(drawn, texts(&c));
                let fades = (drawing.ops.iter()).any(|op| {
                    matches!(
                        op,
                        CanvasOp::FillStyle(nsh_core::canvas::Paint::Gradient(_))
                    )
                });
                assert_eq!(fades, !c.curves.is_empty());
            }
        }
    }

    #[test]
    fn the_chips_ink_follows_the_glyph() {
        let p = crate::theme::Theme::Dark.palette();
        assert_eq!(chip_ink(Signal::Good(20), &p), p.accent);
        assert_eq!(chip_ink(Signal::Poor(200), &p), p.warning);
        assert_eq!(chip_ink(Signal::Reconnecting, &p), p.text_secondary);
    }
}
