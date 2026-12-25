use crate::{Button, El, Point, State, Style, col, el, hero, line, row};
use rune::Align;

pub fn series<'a>(s: &'a State, a: &Point, b: &Point) -> Vec<&'a Point> {
    let run = crate::history::Run::of(s, a);
    if run != crate::history::Run::of(s, b) {
        return vec![];
    }
    let points = &s.book.points;
    let index = |p: &Point| points.iter().position(|v| v.id == p.id).unwrap();
    let (i, j) = (index(a), index(b));
    let mut result: Vec<_> = points[i.min(j)..=i.max(j)]
        .iter()
        .filter(|p| crate::history::Run::of(s, p) == run)
        .collect();
    if i > j {
        result.reverse()
    }
    result
}

pub fn toggle(
    t: &Style,
    key: &str,
    title: &str,
    selected: bool,
    f: impl Fn(&mut State) + Send + Sync + 'static,
) -> El {
    t.button(
        key,
        title,
        if selected {
            Button::Secondary
        } else {
            Button::Quiet
        },
        f,
    )
}

pub fn graph(s: &State, t: &Style, points: &[&Point], width: f32) -> El {
    let n = points.len();
    let first = points[0];
    let last = points[n - 1];
    let title = format!(
        "Floor {} → Floor {}",
        first.state["floor_num"], last.state["floor_num"]
    );
    let subtitle = if first.state["floor_num"] == last.state["floor_num"] {
        format!(
            "{}  ·  {} → {}",
            hero(first),
            crate::stage(first),
            crate::stage(last)
        )
    } else {
        format!("{}  ·  {n} checkpoints", hero(first))
    };
    let header = row()
        .w_full()
        .center_y()
        .child(
            col()
                .grow(1.)
                .gap(4.)
                .child(line(title, 21., 700., t.ink))
                .child(t.sub(subtitle)),
        )
        .child(toggle(t, "plot-hp", "HP", !s.compare_gold, |s| {
            s.compare_gold = false;
            s.clear_preview();
        }))
        .child(toggle(t, "plot-gold", "Gold", s.compare_gold, |s| {
            s.compare_gold = true;
            s.clear_preview();
        }));
    let (field, ink, min_span) = if s.compare_gold {
        ("gold", t.gold, 100.)
    } else {
        ("current_health", t.health, 16.)
    };
    let values: Vec<_> = points.iter().map(|p| p.state[field].as_i64()).collect();
    let panel = col().w_full().gap(12.).child(header);
    let Some(low) = values.iter().flatten().min() else {
        return panel;
    };
    let high = *values.iter().flatten().max().unwrap() as f32;
    let low = *low as f32;
    let height = (32. + n as f32 * 10.).min(112.);
    let step = (width - 52.) / (n - 1) as f32;
    let stride = (54. / step).ceil() as usize;
    let mut plot = el().key("range-plot").w_full().h(height + 46.).child(
        el().size(width - 52., 1.)
            .absolute(26., height + 21.)
            .fill(t.rule),
    );
    let mut prev: Option<(f32, f32)> = None;
    for (i, value) in values.into_iter().enumerate() {
        let x = 26. + step * i as f32;
        let labeled = i == n - 1 || i == 0 || (i % stride == 0 && n - 1 - i >= stride);
        if labeled {
            plot = plot.child(
                line(
                    points[i].state["floor_num"].to_string(),
                    12.,
                    500.,
                    t.secondary,
                )
                .w(52.)
                .align(Align::Center)
                .absolute(x - 26., height + 28.),
            );
        }
        let Some(v) = value else {
            prev = None;
            continue;
        };
        let y = 20.
            + height * (0.5 - 0.8 * (v as f32 - (high + low) / 2.) / (high - low).max(min_span));
        if labeled {
            plot = plot
                .child(el().size(1., height + 21. - y).absolute(x, y).fill(t.rule))
                .child(
                    line(v.to_string(), 12., 650., ink)
                        .w(52.)
                        .align(Align::Center)
                        .absolute(x - 26., y - 19.),
                );
        }
        if let Some((px, py)) = prev {
            let len = step.hypot(y - py);
            // Keep the unrotated layout box inside the plot even at steep edges.
            let angle = (y - py).atan2(step);
            let (w, h, angle) = if (y - py).abs() > step {
                (2., len, angle - std::f32::consts::FRAC_PI_2)
            } else {
                (len, 2., angle)
            };
            plot = plot.child(
                el().size(w, h)
                    .absolute((px + x - w) / 2., (py + y - h) / 2.)
                    .rotate(angle)
                    .fill(ink),
            );
        }
        if labeled || step >= 12. {
            plot = plot.child(
                el().key(format!("plot-point-{i}"))
                    .size(7., 7.)
                    .radius(3.5)
                    .fill(ink)
                    .absolute(x - 3.5, y - 3.5),
            );
        }
        prev = Some((x, y));
    }
    panel.child(plot.instant_changes())
}
