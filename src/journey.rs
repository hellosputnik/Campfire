use crate::{
    Button, El, Job, Point, ScrollSpec, State, Style, TextEdit, col, floor, hero, history::Run,
    line, row, stage, text_input, type_,
};
use std::collections::BTreeSet;

pub struct Page {
    pub id: String,
    pub record: Option<crate::record::Record>,
    name: TextEdit,
    editing: bool,
    sharing: bool,
}

pub fn actions(s: &State, t: &Style, p: &Point) -> El {
    let id = p.id.clone();
    let bookmark = id.clone();
    let practice = id.clone();
    let replay = id.clone();
    let training = s.book.tag(p).practice;
    let marked = s.book.tag(p).bookmarked;
    row()
        .w_full()
        .gap(6.)
        .flex_wrap()
        .child(
            t.button("open-run", "Run timeline", Button::Secondary, move |s| {
                if let Some(p) = s.book.points.iter().find(|p| p.id == id) {
                    let mut name = TextEdit::new(s.book.collection(p));
                    name.set_max_len(Some(40));
                    s.select(&id);
                    s.journey = Some(Page {
                        id: id.clone(),
                        record: None,
                        name,
                        editing: false,
                        sharing: false,
                    });
                }
            }),
        )
        .child(t.button("replays", "Replays", Button::Secondary, move |s| {
            s.select(&replay);
            s.replay = Some(replay.clone());
        }))
        .child(t.button(
            "practice",
            if training { "In practice" } else { "Practice" },
            if training {
                Button::Secondary
            } else {
                Button::Quiet
            },
            move |s| s.send(Job::Practice(practice.clone(), !training)),
        ))
        .child(t.button(
            "bookmark",
            if marked { "★ Bookmarked" } else { "Bookmark" },
            Button::Quiet,
            move |s| s.send(Job::Bookmark(bookmark.clone(), !marked)),
        ))
}

pub fn jump(s: &mut State, id: &str) {
    if let Some(p) = s.book.points.iter().find(|p| p.id == id) {
        s.cleared = s.book.tag(p).cleared;
        s.expanded.insert(Run::of(s, p), true);
        s.filter = None;
        s.query.clear();
        s.select(id);
    }
}

fn number(p: &Point) -> Option<i64> {
    p.state["floor_num"].as_i64().filter(|&n| n >= 0)
}

fn insights(points: &[&Point]) -> String {
    let floors: BTreeSet<_> = points.iter().filter_map(|p| number(p)).collect();
    let mut text = format!(
        "{} captures · {} distinct floors",
        points.len(),
        floors.len()
    );
    if let (Some(&lo), Some(&hi)) = (floors.first(), floors.last()) {
        let missing = hi as u64 - lo as u64 + 1 - floors.len() as u64;
        text.push_str(&format!(" · {missing} missing between {lo} and {hi}"));
    }
    if let Some(low) = points
        .iter()
        .filter_map(|p| p.state["current_health"].as_i64())
        .min()
    {
        text.push_str(&format!(" · Lowest HP {low}"));
    }
    if let Some(high) = points.iter().filter_map(|p| p.state["gold"].as_i64()).max() {
        text.push_str(&format!(" · Peak gold {high}"));
    }
    text
}

fn transition(a: &Point, b: &Point) -> Option<String> {
    let (x, y) = (number(a)?, number(b)?);
    if y < x {
        Some(format!("Returned from floor {x}"))
    } else if y == x {
        Some("Same floor".into())
    } else if y - x > 1 {
        Some(format!("Gap: {} intervening floors", y - x - 1))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_distinct_floors_across_gaps_and_returns() {
        let points = [1, 1, 4, 2, 4].map(|n| Point {
            id: String::new(),
            date: 0.,
            name: "DEFECT.autosave".into(),
            digest: String::new(),
            state: serde_json::json!({"floor_num":n}),
        });
        let summary = insights(&points.each_ref());
        assert!(summary.contains("5 captures · 3 distinct floors · 1 missing between 1 and 4"));
        assert_eq!(
            transition(&points[0], &points[1]).as_deref(),
            Some("Same floor")
        );
        assert_eq!(
            transition(&points[1], &points[2]).as_deref(),
            Some("Gap: 2 intervening floors")
        );
        assert_eq!(
            transition(&points[2], &points[3]).as_deref(),
            Some("Returned from floor 4")
        );
    }
}

fn destination(t: &Style, points: &[&Point], format: campfire_core::share::Format) -> El {
    use campfire_core::share::Format;
    let (key, title, prompt) = match format {
        Format::Summary => (
            "share-summary",
            "Save summary & CSV…",
            "Choose a folder for the shareable summary and timeline",
        ),
        Format::Archive => (
            "private-archive",
            "Export private archive…",
            "Export private game saves, notes, seeds and labels to a new folder",
        ),
    };
    let ids: Vec<_> = points.iter().map(|p| p.id.clone()).collect();
    t.button_face(key, title, Button::Secondary).on_press(
        move |s: &mut State, tx: &mut rune::Tx| {
            if s.busy {
                return;
            }
            let ids = ids.clone();
            tx.open_folder(
                rune::FileDialogOptions {
                    title: prompt.into(),
                    add_to_recent: false,
                    ..Default::default()
                },
                move |s: &mut State, result, tx| match result {
                    Ok(Some(parent)) => s.send(Job::Export(parent, ids.clone(), format)),
                    Ok(None) => (),
                    Err(e) => crate::toast::show(
                        s,
                        tx,
                        Err(anyhow::anyhow!("Folder picker: {e:?}")),
                        vec![],
                    ),
                },
            );
        },
    )
}
pub fn view(s: &State, t: &Style, page: &Page, width: f32) -> El {
    let Some(anchor) = s.book.points.iter().find(|p| p.id == page.id) else {
        return t.sub("Checkpoint unavailable");
    };
    let run = Run::of(s, anchor);
    let points: Vec<_> = s
        .book
        .points
        .iter()
        .rev()
        .filter(|p| Run::of(s, p) == run)
        .collect();
    let start = points.iter().position(|p| p.id == anchor.id).unwrap();
    let title = if run.4.is_empty() {
        "Run timeline"
    } else {
        &run.4
    };
    let settings = format!(
        "{} · {} · A{}",
        hero(anchor),
        anchor.seed(),
        anchor.state["ascension_level"].as_i64().unwrap_or(0)
    );
    let mut body=col().w_full().padding(20.).gap(10.)
        .child(line(title,22.,700.,t.ink).w_full().wrap_anywhere())
        .child(t.sub(settings).w_full().wrap())
        .child(line(insights(&points),14.,600.,t.gold).w_full().wrap())
        .child(t.sub("Observed in capture order, including Archived. A run can start earlier or end later.").w_full().wrap());
    let open = t
        .button_face("open-record", "Open .run…", Button::Quiet)
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            let Some(page) = &s.journey else { return };
            let id = page.id.clone();
            tx.open_file(
                rune::FileDialogOptions::new()
                    .filter("Run history", &["run"])
                    .add_to_recent(false),
                move |s: &mut State, answer, tx| match answer {
                    Ok(Some(path)) => s.send(Job::Record(id.clone(), path)),
                    Ok(None) => (),
                    Err(e) => crate::toast::show(
                        s,
                        tx,
                        Err(anyhow::anyhow!("Could not open file picker: {e:?}")),
                        vec![],
                    ),
                },
            );
        });
    let mut tools = row().w_full().gap(6.).child(open);
    if page.record.is_some() {
        tools = tools.child(
            t.button("close-record", "Close record", Button::Secondary, |s| {
                if let Some(page) = &mut s.journey {
                    page.record = None
                }
            }),
        );
    } else {
        tools = tools.child(t.button(
            "organize",
            if page.editing {
                "Close organizer"
            } else {
                "Organize…"
            },
            Button::Secondary,
            |s| {
                if let Some(page) = &mut s.journey {
                    page.editing = !page.editing;
                    page.sharing = false;
                }
            },
        ));
        tools = tools.child(t.button(
            "share-run",
            if page.sharing {
                "Close summary"
            } else {
                "Share & export"
            },
            Button::Secondary,
            |s| {
                if let Some(page) = &mut s.journey {
                    page.sharing = !page.sharing;
                    page.editing = false;
                }
            },
        ));
    }
    body = body.child(tools);
    if let Some(record) = &page.record {
        body = body.child(record.view(s, t)).child(t.divider());
    } else if page.sharing {
        use campfire_core::share::{Format, summary};
        let privacy=t.sub("The text and CSV exclude seeds, profiles, dates, notes, collection names and raw IDs.").w_full().wrap();
        let private=line("Private archive · Includes actual game saves, seeds, notes and labels. Keep it private.",14.,600.,t.gold).w_full().wrap();
        body = body
            .child(t.divider())
            .child(privacy)
            .child(destination(t, &points, Format::Summary))
            .child(
                line(summary(&points), 14., 500., t.ink)
                    .w_full()
                    .wrap_anywhere(),
            )
            .child(t.divider())
            .child(private)
            .child(destination(t, &points, Format::Archive))
            .child(t.divider());
    } else if !page.editing && points.len() > 1 {
        body = body.child(crate::graph::graph(s, t, &points, width - 40.));
    }
    if page.editing && page.record.is_none() {
        let mut controls = row().w_full().gap(4.).flex_wrap();
        for (key, label, targets) in [
            ("assign-one", "This checkpoint", &points[start..=start]),
            ("assign-newer", "From here onward", &points[start..]),
            ("assign-all", "Whole group", &points[..]),
        ] {
            let ids: Vec<_> = targets.iter().map(|p| p.id.clone()).collect();
            let caption = format!("{label} ({})", ids.len());
            controls = controls.child(t.button(key, &caption, Button::Secondary, move |s| {
                if let Some(page) = &s.journey {
                    s.send(Job::Collect(ids.clone(), page.name.text.clone()));
                }
            }));
        }
        let input = text_input(&page.name, type_::BODY)
            .key("collection-name")
            .label("Run collection")
            .placeholder("Collection name", t.secondary)
            .color(t.ink)
            .w_full()
            .h(30.)
            .px(8.)
            .radius(6.)
            .fill(t.field)
            .on_edit_opt(|s: &mut State| s.journey.as_mut().map(|page| &mut page.name));
        body=body.child(t.divider())
        .child(line(format!("Organize from {}",floor(anchor)),15.,650.,t.ink).w_full().wrap())
        .child(t.sub("Enter a new collection to split this run, or reuse a name to merge matching attempts. Leave blank for automatic grouping. Choose which captures to move:").w_full().wrap())
        .child(input)
        .child(controls).child(t.divider());
    }
    let mut seen = BTreeSet::new();
    for (i, p) in points.iter().enumerate() {
        if i > 0
            && let Some(change) = transition(points[i - 1], p)
        {
            body = body.child(t.sub(change));
        }
        let id = p.id.clone();
        let tag = s.book.tag(p);
        let revisit = number(p).is_some_and(|n| !seen.insert(n))
            && i > 0
            && number(points[i - 1]) != number(p);
        let mut title = floor(p);
        if tag.bookmarked {
            title.insert_str(0, "★ ");
        }
        if revisit {
            title.push_str(" · Revisit");
        }
        if tag.cleared {
            title.push_str(" · Archived");
        }
        let mut item = col()
            .key(format!("visit-{id}"))
            .role("button")
            .focusable(true)
            .label(&title)
            .w_full()
            .padding(10.)
            .gap(4.)
            .radius(7.)
            .fill(if id == page.id { t.control } else { t.tile })
            .hover(t.control)
            .child(line(title, 15., 650., t.ink).w_full().wrap())
            .child(
                t.sub(format!(
                    "{} · {} HP · {} gold · {}",
                    stage(p),
                    p.state["current_health"],
                    p.state["gold"],
                    p.when()
                ))
                .w_full()
                .wrap(),
            );
        if !tag.label.is_empty() {
            item = item.child(line(tag.label, 13., 500., t.gold).w_full().wrap_anywhere());
        }
        body = body.child(item.on_press(move |s: &mut State, tx: &mut rune::Tx| {
            jump(s, &id);
            tx.scroll_into_view(id.clone());
        }));
    }
    col()
        .key(format!("run-page-{}", page.id))
        .grow(1.)
        .w(0.)
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body)
}
