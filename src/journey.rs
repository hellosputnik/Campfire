use crate::{
    Button, El, Job, Point, ScrollSpec, State, Style, TextEdit, col, floor, hero, history::Run,
    line, row, stage, text_input, type_,
};
use std::collections::BTreeSet;

pub struct Page {
    pub id: String,
    pub record: Option<crate::record::Record>,
    active: Option<crate::record::Record>,
    pub finished: Option<crate::record::Record>,
    pub alternate: Option<u64>,
    show_metrics: bool,
    name: TextEdit,
    editing: bool,
    sharing: bool,
}

impl Page {
    fn new(s: &State, p: &Point) -> Self {
        let mut name = TextEdit::new(s.book.collection(p));
        name.set_max_len(Some(40));
        Self {
            id: p.id.clone(),
            record: None,
            active: crate::record::Record::active(p),
            finished: crate::records::matching(&s.records, &s.book, p),
            alternate: crate::records::alternate(&s.book, p),
            show_metrics: false,
            name,
            editing: false,
            sharing: false,
        }
    }

    pub fn open_record(&mut self, record: crate::record::Record) {
        self.record = Some(record);
        self.editing = false;
        self.sharing = false;
    }

    pub fn close_subpanel(&mut self) -> bool {
        if self.record.is_some() || self.editing || self.sharing {
            self.record = None;
            self.editing = false;
            self.sharing = false;
            true
        } else {
            false
        }
    }
}

fn run_directory(
    game: Option<&std::path::Path>,
    checkpoint_name: &str,
) -> Option<std::path::PathBuf> {
    let runs = game?.join("runs");
    if !std::fs::symlink_metadata(&runs)
        .ok()
        .is_some_and(|m| m.is_dir())
    {
        return None;
    }
    if let Some(stem) = checkpoint_name.strip_suffix(".autosave")
        && crate::Hero::parse(checkpoint_name).is_some()
    {
        let profile = runs.join(stem);
        if std::fs::symlink_metadata(&profile)
            .ok()
            .is_some_and(|m| m.is_dir())
        {
            return Some(profile);
        }
    }
    Some(runs)
}

fn target_id(s: &State) -> Option<String> {
    if let Some(page) = &s.journey {
        return s
            .book
            .points
            .iter()
            .any(|p| p.id == page.id)
            .then(|| page.id.clone());
    }
    if let Some(baseline) = &s.baseline {
        let active = s.active_id();
        if !active.is_empty() && s.book.points.iter().any(|p| p.id == active) {
            return Some(active.to_owned());
        }
        return s
            .book
            .points
            .iter()
            .any(|p| p.id == *baseline)
            .then(|| baseline.clone());
    }
    s.history().selected.map(|p| p.id.clone())
}

fn ensure_timeline(s: &mut State, id: &str) -> bool {
    if s.journey.as_ref().is_some_and(|page| page.id == id) {
        s.clear_preview();
        return s.book.points.iter().any(|p| p.id == id);
    }
    let Some(p) = s.book.points.iter().find(|p| p.id == id) else {
        return false;
    };
    let page = Page::new(s, p);
    s.end_comparison();
    s.select(id);
    s.journey = Some(page);
    true
}

pub fn open_run_history(s: &mut State, tx: &mut rune::Tx) {
    if s.is_modal_blocked() || s.busy {
        return;
    }
    if s.tx.is_none() {
        crate::toast::show(
            s,
            tx,
            Err(anyhow::anyhow!(
                "Archive unavailable. Restart Campfire and try again."
            )),
            vec![],
        );
        return;
    }
    let Some(id) = target_id(s) else {
        crate::toast::show(
            s,
            tx,
            Err(anyhow::anyhow!(
                "Select a checkpoint before opening a run history."
            )),
            vec![],
        );
        return;
    };
    if !ensure_timeline(s, &id) {
        return;
    }
    tx.blur();
    let directory = s
        .book
        .points
        .iter()
        .find(|p| p.id == id)
        .and_then(|p| run_directory(s.game_dir.as_deref(), &p.name));
    let prompt = "Choose a Slay the Spire .run file for this checkpoint";
    tx.open_file(
        rune::FileDialogOptions {
            title: "Open .run history".into(),
            directory,
            add_to_recent: false,
            ..Default::default()
        }
        .message(prompt)
        .filter("Run history", &["run"]),
        move |s: &mut State, answer, tx| match answer {
            Ok(Some(path)) => {
                if !s.try_send(Job::Record(id.clone(), path)) {
                    crate::toast::show(
                        s,
                        tx,
                        Err(anyhow::anyhow!(
                            "Could not load run history right now. Try again."
                        )),
                        vec![],
                    );
                }
            }
            Ok(None) => (),
            Err(e) => crate::toast::show(
                s,
                tx,
                Err(anyhow::anyhow!("Could not open file picker: {e}")),
                vec![],
            ),
        },
    );
}

pub fn open_export(s: &mut State, tx: &mut rune::Tx) {
    if s.is_modal_blocked() || s.busy {
        return;
    }
    let Some(id) = target_id(s) else {
        crate::toast::show(
            s,
            tx,
            Err(anyhow::anyhow!("Select a checkpoint before exporting.")),
            vec![],
        );
        return;
    };
    if !ensure_timeline(s, &id) {
        return;
    }
    tx.blur();
    if let Some(page) = &mut s.journey {
        page.record = None;
        page.editing = false;
        page.sharing = true;
    }
}

pub fn open_collection_editor(s: &mut State, id: &str, tx: &mut rune::Tx) {
    if s.is_modal_blocked() || s.busy {
        return;
    }
    let Some(p) = s.book.points.iter().find(|p| p.id == id) else {
        return;
    };
    let collection = s.book.collection(p).to_owned();
    if !ensure_timeline(s, id) {
        return;
    }
    if let Some(page) = &mut s.journey {
        let mut name = TextEdit::new(&collection);
        name.set_max_len(Some(40));
        page.name = name;
        page.record = None;
        page.sharing = false;
        page.editing = true;
    }
    tx.focus("collection-name", false);
}

pub fn action(t: &Style, p: &Point) -> El {
    let id = p.id.clone();
    t.button("open-run", "Timeline", Button::Secondary, move |s| {
        if let Some(p) = s.book.points.iter().find(|p| p.id == id) {
            let page = Page::new(s, p);
            s.select(&id);
            s.journey = Some(page);
        }
    })
}

pub fn jump(s: &mut State, id: &str) {
    if let Some(p) = s.book.points.iter().find(|p| p.id == id) {
        s.cleared = s.book.is_cleared(p);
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

    #[test]
    fn run_directory_prefers_profile_folder_and_skips_symlinks() {
        let root = std::env::temp_dir().join(format!("campfire-rundir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("runs/1_THE_SILENT")).unwrap();

        assert_eq!(
            run_directory(Some(&root), "1_THE_SILENT.autosave"),
            Some(root.join("runs/1_THE_SILENT"))
        );
        assert_eq!(
            run_directory(Some(&root), "IRONCLAD.autosave"),
            Some(root.join("runs"))
        );
        assert_eq!(
            run_directory(Some(&root), "../etc.autosave"),
            Some(root.join("runs"))
        );
        assert_eq!(run_directory(None, "IRONCLAD.autosave"), None);

        #[cfg(unix)]
        {
            let target = root.join("outside");
            std::fs::create_dir_all(&target).unwrap();
            std::os::unix::fs::symlink(&target, root.join("runs/DEFECT")).unwrap();
            assert_eq!(
                run_directory(Some(&root), "DEFECT.autosave"),
                Some(root.join("runs"))
            );
        }

        std::fs::remove_dir_all(root).unwrap();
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
            if s.tx.is_none() {
                crate::toast::show(
                    s,
                    tx,
                    Err(anyhow::anyhow!(
                        "Archive unavailable. Restart Campfire and try again."
                    )),
                    vec![],
                );
                return;
            }
            let ids = ids.clone();
            tx.open_folder(
                rune::FileDialogOptions {
                    title: prompt.into(),
                    add_to_recent: false,
                    ..Default::default()
                }
                .message(prompt),
                move |s: &mut State, result, tx| match result {
                    Ok(Some(parent)) => {
                        if !s.try_send(Job::Export(parent, ids.clone(), format)) {
                            crate::toast::show(
                                s,
                                tx,
                                Err(anyhow::anyhow!(
                                    "Could not start export right now. Try again."
                                )),
                                vec![],
                            );
                        }
                    }
                    Ok(None) => (),
                    Err(e) => crate::toast::show(
                        s,
                        tx,
                        Err(anyhow::anyhow!("Folder picker: {e}")),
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
    let title = if run.4.is_empty() { "Timeline" } else { &run.4 };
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
    if let Some(at) = page.alternate
        && page.record.is_none()
        && !page.sharing
        && !page.editing
    {
        body = body.child(
            t.sub(format!(
                "Alternate pick after restore · Floor {at} · Same offer, different recorded choice."
            ))
            .w_full()
            .wrap(),
        );
    }
    if let Some(record) = &page.record {
        body = body
            .child(row().w_full().gap(6.).flex_wrap().child(t.button(
                "close-record",
                "Back to Timeline",
                Button::Secondary,
                |s| {
                    if let Some(page) = &mut s.journey {
                        page.record = None;
                    }
                },
            )))
            .child(record.view(s, t))
            .child(t.divider());
    } else if page.sharing {
        use campfire_core::share::{Format, summary};
        let privacy=t.sub("The text and CSV exclude seeds, profiles, dates, notes, collection names and raw IDs.").w_full().wrap();
        let private=line("Private archive · Includes actual game saves, seeds, notes and labels. Keep it private.",14.,600.,t.gold).w_full().wrap();
        let header = row()
            .w_full()
            .center_y()
            .gap(8.)
            .flex_wrap()
            .child(line("Export", 15., 650., t.ink).grow(1.))
            .child(
                t.button("close-export", "Back to Timeline", Button::Secondary, |s| {
                    if let Some(page) = &mut s.journey {
                        page.sharing = false;
                    }
                }),
            );
        body = body
            .child(t.divider())
            .child(header)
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
    if page.record.is_none()
        && !page.editing
        && !page.sharing
        && let Some(record) = page.finished.as_ref().or(page.active.as_ref())
    {
        body = body.child(
            t.sub(format!(
                "{} · {}",
                if page.finished.is_some() {
                    "Matched .run"
                } else {
                    "Recorded decisions"
                },
                record.summary
            ))
            .w_full()
            .wrap(),
        );
        body = body.child(t.button(
            "metrics",
            if page.show_metrics {
                "Hide recorded decisions"
            } else {
                "Show recorded decisions"
            },
            Button::Secondary,
            |s| {
                if let Some(page) = &mut s.journey {
                    page.show_metrics = !page.show_metrics;
                }
            },
        ));
        if page.show_metrics {
            body = body.child(record.view(s, t)).child(t.divider());
        }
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
            controls = controls.child(t.button_face(key, &caption, Button::Secondary).on_press(
                move |s: &mut State, tx: &mut rune::Tx| {
                    if s.busy {
                        return;
                    }
                    let Some(name) = s.journey.as_ref().map(|page| page.name.text.clone()) else {
                        return;
                    };
                    if !s.try_send(Job::Collect(ids.clone(), name)) {
                        crate::toast::show(
                            s,
                            tx,
                            Err(anyhow::anyhow!(
                                "Archive unavailable. Restart Campfire and try again."
                            )),
                            vec![],
                        );
                    }
                },
            ));
        }
        controls = controls.child(t.button("close-organizer", "Cancel", Button::Quiet, |s| {
            if let Some(page) = &mut s.journey {
                page.editing = false;
            }
        }));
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
            .on_escape(|s: &mut State, tx: &mut rune::Tx| {
                if let Some(page) = &mut s.journey {
                    page.editing = false;
                }
                tx.blur();
            })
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
        if revisit {
            title.push_str(" · Revisit");
        }
        if tag.cleared {
            title.push_str(" · Archived");
        }
        if !s.book.attempts(p).is_empty() {
            title.push_str(" · Restored");
        }
        let mut heading = row().w_full().gap(5.).center_y();
        if s.book.is_bookmarked(p) {
            heading = heading.child(crate::ribbon(t, true, 17.));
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
            .child(heading.child(line(title, 15., 650., t.ink).shrink().wrap()))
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
