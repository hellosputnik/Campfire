use crate::{
    Button, El, Job, Point, ScrollSpec, State, Style, col, floor, hero, journey, line, row,
};
use std::collections::HashMap;

fn compare(t: &Style, key: String, title: &str, from: &Point, to: &Point) -> El {
    let (a, b) = (from.id.clone(), to.id.clone());
    t.button(&key, title, Button::Quiet, move |s| {
        s.start_comparison(&a);
        s.select(&b);
        s.comparing_attempts = true;
    })
}

fn outcome(start: &Point, end: &Point) -> String {
    let mut summary = floor(end);
    for (key, label) in [("current_health", "HP"), ("gold", "gold")] {
        if let (Some(x), Some(y)) = (start.state[key].as_i64(), end.state[key].as_i64()) {
            summary.push_str(&format!(
                " · {y} {label} ({:+})",
                i128::from(y) - i128::from(x)
            ));
        }
    }
    summary
}

pub fn view(s: &State, t: &Style, id: &str) -> El {
    let points: HashMap<_, _> = s.book.points.iter().map(|p| (p.id.as_str(), p)).collect();
    let Some(&selected) = points.get(id) else {
        return t.sub("Checkpoint unavailable");
    };
    let mut body=col().w_full().padding(20.).gap(10.)
        .child(line("Replays",22.,700.,t.ink))
        .child(line(format!("Selected: {} · {}",hero(selected),floor(selected)),15.,600.,t.gold).w_full().wrap())
        .child(t.sub("Each load starts a replay. Select a capture and link it to the attempt you played. Visits follow the order you add them.").w_full().wrap());
    let mut found = false;
    for root in s
        .book
        .points
        .iter()
        .filter(|p| p.same_settings(selected) && !s.book.attempts(p).is_empty())
    {
        found = true;
        let root_id = root.id.clone();
        body = body
            .child(t.divider())
            .child(t.button(
                &format!("root-{root_id}"),
                &format!("Start · {}", floor(root)),
                Button::Secondary,
                move |s| journey::jump(s, &root_id),
            ))
            .child(t.sub(root.when()));
        let attempts = s.book.attempts(root);
        for (i, attempt) in attempts.iter().enumerate().rev() {
            let key = format!("{}-{i}", root.id);
            let mut card = col()
                .w_full()
                .padding(10.)
                .gap(7.)
                .radius(8.)
                .fill(t.tile)
                .child(
                    line(
                        format!("Attempt {} · {}", i + 1, attempt.started),
                        14.,
                        650.,
                        t.ink,
                    )
                    .w_full()
                    .wrap(),
                );
            let end = attempt
                .visits
                .last()
                .and_then(|id| points.get(id.as_str()).copied());
            if let Some(end) = end {
                card = card.child(
                    t.sub(format!("Last linked: {}", outcome(root, end)))
                        .w_full()
                        .wrap(),
                );
            } else {
                card = card.child(t.sub("No linked outcome available."));
            }
            for (n, visit) in attempt.visits.iter().enumerate() {
                let Some(&point) = points.get(visit.as_str()) else {
                    card = card.child(t.sub("Missing checkpoint"));
                    continue;
                };
                let target = visit.clone();
                card = card.child(t.button(
                    &format!("visit-{key}-{n}"),
                    &format!("{} · {}", n + 1, floor(point)),
                    Button::Quiet,
                    move |s| journey::jump(s, &target),
                ));
            }
            let mut actions = row().w_full().flex_wrap().gap(4.);
            if root.id != id {
                let link = !attempt.visits.iter().any(|v| v == id);
                let (a, b) = (root.id.clone(), id.to_owned());
                actions = actions.child(t.button(
                    &format!("link-{key}"),
                    if link {
                        "Link selected"
                    } else {
                        "Unlink selected"
                    },
                    Button::Secondary,
                    move |s| s.send(Job::Link(a.clone(), i, b.clone(), link)),
                ));
            }
            if let Some(end) = end {
                actions = actions.child(compare(
                    t,
                    format!("start-{key}"),
                    "Compare to start",
                    root,
                    end,
                ));
                if i > 0
                    && let Some(previous) = attempts[i - 1]
                        .visits
                        .last()
                        .and_then(|id| points.get(id.as_str()))
                {
                    if previous.id != end.id {
                        actions = actions.child(compare(
                            t,
                            format!("previous-{key}"),
                            "Compare attempts",
                            previous,
                            end,
                        ));
                    } else {
                        card = card.child(t.sub("Same last checkpoint as the preceding attempt."));
                    }
                }
            }
            body = body.child(card.child(actions));
        }
    }
    if !found {
        body=body.child(t.sub("No checkpoint loads recorded for these run settings. Use Load checkpoint and review the destination to begin.").w_full().wrap());
    }
    col()
        .key("replay-browser")
        .grow(1.)
        .w(0.)
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body)
}
