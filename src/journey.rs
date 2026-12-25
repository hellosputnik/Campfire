use crate::{
    Button, El, Hero, Job, Point, ScrollSpec, State, Style, TextEdit, col, el, floor,
    history::Run,
    line, preview,
    record::{FloorOutcome, Offer, Record},
    row, stage, text_input, type_,
};
use std::collections::{BTreeSet, HashMap};

const OUTCOME_LABEL_WIDTH: f32 = 96.;

pub struct Page {
    pub id: String,
    pub record: Option<Record>,
    pub alternate: Option<u64>,
    plan: TimelinePlan,
    name: TextEdit,
    editing: bool,
    sharing: bool,
}

impl Page {
    fn new(s: &State, p: &Point) -> Self {
        let mut name = TextEdit::new(s.book.collection(p));
        name.set_max_len(Some(40));
        let mut page = Self {
            id: p.id.clone(),
            record: None,
            alternate: None,
            plan: TimelinePlan::default(),
            name,
            editing: false,
            sharing: false,
        };
        page.refresh(s);
        page
    }

    pub fn refresh(&mut self, s: &State) {
        let Some(anchor) = s.book.points.iter().find(|p| p.id == self.id) else {
            self.alternate = None;
            self.plan = TimelinePlan::default();
            return;
        };
        let points = group_points(s, anchor);
        self.alternate = crate::records::alternate(&s.book, anchor);
        self.plan = build_timeline(s, &points);
    }

    pub fn open_record(&mut self, record: Record) {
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

    pub fn preview_allowed(&self) -> bool {
        !self.editing && !self.sharing
    }
}

fn group_points<'a>(s: &'a State, anchor: &Point) -> Vec<&'a Point> {
    let run = Run::of(s, anchor);
    s.book
        .points
        .iter()
        .rev()
        .filter(|p| Run::of(s, p) == run)
        .collect()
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
        && Hero::parse(checkpoint_name).is_some()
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

fn open_run_history_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "File → Open Run History… (⌘O)"
    } else {
        "File → Open Run History… (Ctrl+O)"
    }
}

fn floor_number(p: &Point) -> Option<u64> {
    crate::record::floor_num(&p.state["floor_num"])
}

fn playtime(p: &Point) -> Option<i64> {
    p.state["metric_playtime"].as_i64()
}

fn capture_room_name(p: &Point) -> String {
    let room = p.room();
    let base = room.split(" · ").next().unwrap_or("Room");
    match base {
        "TreasureRoomBoss" => "Boss treasure",
        "NeowRoom" => "Neow",
        "TrueVictoryRoom" => "Victory",
        v => v,
    }
    .to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VisitSection {
    floor: Option<u64>,
    room_title: String,
    revisit: bool,
    recorded_only: bool,
    transition: Option<String>,
    hp_delta: Option<i64>,
    gold_delta: Option<i64>,
    outcomes: Vec<FloorOutcome>,
    checkpoint_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnnumberedSection {
    boss_relics: Vec<Offer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TimelineItem {
    Floor(VisitSection),
    Unnumbered(UnnumberedSection),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RecordOrigin {
    MatchedRun {
        outcome: Option<String>,
        floor_reached: Option<u64>,
        note: String,
    },
    ActiveMetrics {
        max_floor: Option<u64>,
        segmented: bool,
    },
    None {
        has_restores_or_revisits: bool,
    },
}

impl Default for RecordOrigin {
    fn default() -> Self {
        Self::None {
            has_restores_or_revisits: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct TimelinePlan {
    origin: RecordOrigin,
    items: Vec<TimelineItem>,
}

impl TimelinePlan {
    fn has_recorded_data(&self) -> bool {
        !matches!(self.origin, RecordOrigin::None { .. })
    }
}

fn should_split_segment(prev: &Point, curr: &Point) -> bool {
    if let (Some(f1), Some(f2)) = (floor_number(prev), floor_number(curr)) {
        if f2 < f1 {
            return true;
        }
        if f1 == f2 && prev.state["post_combat"] == true && curr.state["post_combat"] != true {
            return true;
        }
    }
    if let (Some(t1), Some(t2)) = (playtime(prev), playtime(curr))
        && t2 < t1
    {
        return true;
    }
    false
}

fn partition_segments<'a>(points: &[&'a Point]) -> Vec<Vec<&'a Point>> {
    let mut segments: Vec<Vec<&'a Point>> = Vec::new();
    let mut last_with_metrics: Option<&'a Point> = None;
    for &p in points {
        let has_metrics = crate::records::has_metrics(&p.state);
        let split = segments
            .last()
            .and_then(|seg| seg.last())
            .is_some_and(|prev| {
                should_split_segment(prev, p)
                    || (has_metrics
                        && last_with_metrics
                            .is_some_and(|m| !crate::records::metrics_prefix(&m.state, &p.state)))
            });
        if split || segments.is_empty() {
            segments.push(vec![p]);
            last_with_metrics = has_metrics.then_some(p);
        } else {
            segments.last_mut().unwrap().push(p);
            if has_metrics {
                last_with_metrics = Some(p);
            }
        }
    }
    segments
}

fn best_active_record(seg: &[&Point]) -> Option<Record> {
    // partition_segments checks successive nonempty histories, including
    // across sparse captures. Prefix compatibility is transitive within a segment.
    seg.iter()
        .filter_map(|p| Record::active(p).map(|record| (p, record)))
        .max_by_key(|(p, record)| {
            (
                record.informativeness(),
                floor_number(p).unwrap_or(0),
                playtime(p).unwrap_or(0),
            )
        })
        .map(|(_, record)| record)
}

fn group_adjacent_captures<'a>(seg: &[&'a Point]) -> Vec<(Option<u64>, Vec<&'a Point>)> {
    let mut groups: Vec<(Option<u64>, Vec<&'a Point>)> = Vec::new();
    for &p in seg {
        let f = floor_number(p);
        if let Some(floor) = f
            && let Some((last_floor, captures)) = groups.last_mut()
            && *last_floor == Some(floor)
        {
            captures.push(p);
        } else {
            groups.push((f, vec![p]));
        }
    }
    groups
}

fn compute_deltas(
    floor: Option<u64>,
    captures: &[&Point],
    record: Option<&Record>,
) -> (Option<i64>, Option<i64>) {
    let mut hp_delta = None;
    let mut gold_delta = None;

    if let (Some(f), Some(rec)) = (floor, record) {
        if f >= 2 {
            hp_delta = rec.floor_hp_delta(f);
            gold_delta = rec.floor_gold_delta(f);
        } else if f == 1
            && let Some(first) = captures.first()
            && first.state["post_combat"] != true
        {
            if let (Some(start), Some(end)) = (
                first.state["current_health"].as_i64(),
                rec.floors.get(&1).and_then(|d| d.hp),
            ) {
                hp_delta = end.checked_sub(start);
            }
            if let (Some(start), Some(end)) = (
                first.state["gold"].as_i64(),
                rec.floors.get(&1).and_then(|d| d.gold),
            ) {
                gold_delta = end.checked_sub(start);
            }
        }
    }

    if captures.len() >= 2 {
        let first = captures[0];
        let last = captures[captures.len() - 1];
        if hp_delta.is_none()
            && let (Some(a), Some(b)) = (
                first.state["current_health"].as_i64(),
                last.state["current_health"].as_i64(),
            )
        {
            hp_delta = b.checked_sub(a);
        }
        if gold_delta.is_none()
            && let (Some(a), Some(b)) = (first.state["gold"].as_i64(), last.state["gold"].as_i64())
        {
            gold_delta = b.checked_sub(a);
        }
    }

    (hp_delta.filter(|&d| d != 0), gold_delta.filter(|&d| d != 0))
}

fn floor_transition(prev: Option<u64>, curr: u64) -> Option<String> {
    let prev = prev?;
    if curr < prev {
        Some(format!("Returned from floor {prev}"))
    } else if curr > prev + 1 {
        let missing = curr - prev - 1;
        if missing == 1 {
            Some("1 intervening floor not captured".into())
        } else {
            Some(format!("{missing} intervening floors not captured"))
        }
    } else {
        None
    }
}

fn push_recorded_range(
    items: &mut Vec<TimelineItem>,
    seen_floors: &mut BTreeSet<u64>,
    last_rendered_floor: &mut Option<u64>,
    record: Option<&Record>,
    lo: Option<u64>,
    hi: Option<u64>,
) {
    let Some(rec) = record else {
        return;
    };
    for (&f, data) in &rec.floors {
        if !data.has_visible_content() {
            continue;
        }
        if lo.is_some_and(|start| f <= start) || hi.is_some_and(|end| f >= end) {
            continue;
        }
        let transition = floor_transition(*last_rendered_floor, f);
        let revisit = !seen_floors.insert(f);
        *last_rendered_floor = Some(f);
        let (hp_delta, gold_delta) = compute_deltas(Some(f), &[], Some(rec));
        items.push(TimelineItem::Floor(VisitSection {
            floor: Some(f),
            room_title: rec.floor_room_title(f, None),
            revisit,
            recorded_only: true,
            transition,
            hp_delta,
            gold_delta,
            outcomes: data.outcomes.clone(),
            checkpoint_ids: Vec::new(),
        }));
    }
}

fn build_timeline(s: &State, points: &[&Point]) -> TimelinePlan {
    if points.is_empty() {
        return TimelinePlan::default();
    }

    let segments = partition_segments(points);
    let single_segment = segments.len() == 1;
    let has_restores = points.iter().any(|p| !s.book.attempts(p).is_empty());

    let finished = if single_segment && !has_restores {
        crate::records::matching_group(&s.records, &s.book, points)
    } else {
        None
    };
    let (seg_records, origin) = if let Some(rec) = finished {
        let origin = RecordOrigin::MatchedRun {
            outcome: rec.outcome_label.clone(),
            floor_reached: rec.floor_reached,
            note: rec.source.clone(),
        };
        (vec![Some(rec)], origin)
    } else {
        let records: Vec<_> = segments.iter().map(|seg| best_active_record(seg)).collect();
        let origin = if records.iter().any(Option::is_some) {
            RecordOrigin::ActiveMetrics {
                max_floor: records
                    .iter()
                    .flatten()
                    .filter_map(|r| r.max_visible_floor().or(r.floor_reached))
                    .max(),
                segmented: !single_segment,
            }
        } else {
            RecordOrigin::None {
                has_restores_or_revisits: has_restores || !single_segment,
            }
        };
        (records, origin)
    };

    let mut items = Vec::new();
    let mut seen_floors = BTreeSet::new();
    let mut last_rendered_floor: Option<u64> = None;
    let mut emitted_boss_relics: &[Offer] = &[];

    for (seg_idx, (seg, rec_opt)) in segments.iter().zip(seg_records.iter()).enumerate() {
        let record = rec_opt.as_ref();
        let groups = group_adjacent_captures(seg);

        let mut prev_group_floor_in_seg: Option<u64> = None;
        for (group_idx, (floor, captures)) in groups.iter().enumerate() {
            if let Some(f) = *floor {
                if group_idx == 0 {
                    if seg_idx == 0 {
                        push_recorded_range(
                            &mut items,
                            &mut seen_floors,
                            &mut last_rendered_floor,
                            record,
                            None,
                            Some(f),
                        );
                    }
                } else if let Some(prev_f) = prev_group_floor_in_seg
                    && f > prev_f + 1
                {
                    push_recorded_range(
                        &mut items,
                        &mut seen_floors,
                        &mut last_rendered_floor,
                        record,
                        Some(prev_f),
                        Some(f),
                    );
                }

                let transition = floor_transition(last_rendered_floor, f);
                let revisit = !seen_floors.insert(f);
                last_rendered_floor = Some(f);
                prev_group_floor_in_seg = Some(f);

                let capture_room = capture_room_name(captures[captures.len() - 1]);
                let room_title = record.map_or_else(
                    || capture_room.clone(),
                    |rec| rec.floor_room_title(f, Some(&capture_room)),
                );
                let outcomes = record
                    .and_then(|rec| rec.floors.get(&f))
                    .map(|d| d.outcomes.clone())
                    .unwrap_or_default();
                let (hp_delta, gold_delta) = compute_deltas(Some(f), captures, record);

                items.push(TimelineItem::Floor(VisitSection {
                    floor: Some(f),
                    room_title,
                    revisit,
                    recorded_only: false,
                    transition,
                    hp_delta,
                    gold_delta,
                    outcomes,
                    checkpoint_ids: captures.iter().map(|p| p.id.clone()).collect(),
                }));
            } else {
                let capture_room = capture_room_name(captures[0]);
                items.push(TimelineItem::Floor(VisitSection {
                    floor: None,
                    room_title: capture_room,
                    revisit: false,
                    recorded_only: false,
                    transition: None,
                    hp_delta: None,
                    gold_delta: None,
                    outcomes: Vec::new(),
                    checkpoint_ids: captures.iter().map(|p| p.id.clone()).collect(),
                }));
            }
        }

        if single_segment && let Some(last_f) = prev_group_floor_in_seg {
            push_recorded_range(
                &mut items,
                &mut seen_floors,
                &mut last_rendered_floor,
                record,
                Some(last_f),
                None,
            );
        }

        if let Some(rec) = record
            && !rec.boss_relics.is_empty()
        {
            let shared = emitted_boss_relics
                .iter()
                .zip(rec.boss_relics.iter())
                .take_while(|(a, b)| a == b)
                .count();
            let remaining = &rec.boss_relics[shared..];
            if !remaining.is_empty() {
                items.push(TimelineItem::Unnumbered(UnnumberedSection {
                    boss_relics: remaining.to_vec(),
                }));
                emitted_boss_relics = &rec.boss_relics;
            }
        }
    }

    TimelinePlan { origin, items }
}

fn build_manual_items(record: &Record) -> Vec<TimelineItem> {
    let mut items = Vec::new();
    for (&f, data) in &record.floors {
        if !data.has_visible_content() {
            continue;
        }
        let (hp_delta, gold_delta) = compute_deltas(Some(f), &[], Some(record));
        items.push(TimelineItem::Floor(VisitSection {
            floor: Some(f),
            room_title: record.floor_room_title(f, None),
            revisit: false,
            recorded_only: false,
            transition: None,
            hp_delta,
            gold_delta,
            outcomes: data.outcomes.clone(),
            checkpoint_ids: Vec::new(),
        }));
    }
    if !record.boss_relics.is_empty() {
        items.push(TimelineItem::Unnumbered(UnnumberedSection {
            boss_relics: record.boss_relics.clone(),
        }));
    }
    items
}

fn campfire_display(action: &str, data: Option<&str>, names: &crate::names::Names) -> String {
    let label = match action {
        "REST" => "Rest",
        "SMITH" => "Smith",
        "LIFT" => "Lift",
        "DIG" => "Dig",
        "TOKE" => "Toke",
        "RECALL" => "Recall",
        other => other,
    };
    match data {
        Some(detail) => {
            let formatted = if matches!(action, "SMITH" | "TOKE") {
                names.card(detail)
            } else {
                detail.to_owned()
            };
            format!("{label}: {formatted}")
        }
        None => label.to_owned(),
    }
}

fn kv_row(t: &Style, label: &str, value: El) -> El {
    row()
        .w_full()
        .gap(10.)
        .child(line(label, 12.5, 500., t.secondary).w(OUTCOME_LABEL_WIDTH))
        .child(col().grow(1.).w(0.).gap(4.).child(value))
}

fn offer_view(s: &State, t: &Style, card: bool, offer: &Offer, key_prefix: &str) -> El {
    let display = |id: &str| {
        if card {
            s.names.card(id)
        } else {
            s.names.relic(id).to_owned()
        }
    };
    let mut choices: Vec<_> = offer
        .others
        .iter()
        .map(|id| (id.as_str(), display(id), false))
        .collect();
    if let Some(id) = &offer.picked {
        choices.push((id.as_str(), display(id), true));
    }
    // The record separates the pick from the other options and doesn't retain its original position.
    choices.sort_by(|a, b| a.1.cmp(&b.1));

    let value = if choices.is_empty() {
        line("No options recorded", 13.5, 450., t.secondary)
            .w_full()
            .wrap()
    } else {
        let a11y_parts: Vec<_> = choices
            .iter()
            .map(|(_, name, picked)| {
                if *picked {
                    format!("{name} (picked)")
                } else {
                    name.clone()
                }
            })
            .collect();
        let mut list = row()
            .key(format!("{key_prefix}-offer"))
            .label(a11y_parts.join(", "))
            .w_full()
            .gap(5.)
            .flex_wrap();
        let total = choices.len();
        for (i, (id, name, picked)) in choices.into_iter().enumerate() {
            let separator = if i + 1 == total { "" } else { "," };
            let color = if picked { t.ink } else { t.secondary };
            let weight = if picked { 700. } else { 450. };
            let mut item = line(format!("{name}{separator}"), 13.5, weight, color).shrink();
            let info = if card {
                s.names.preview(id, 0)
            } else {
                s.names.relic_preview(id)
            };
            if let Some(info) = info {
                let label = if picked {
                    format!("{name} (picked)")
                } else {
                    name.clone()
                };
                item = preview::target(
                    s,
                    item.hover(t.ink.alpha(0.06)).radius(4.),
                    format!("{key_prefix}-choice-{i}"),
                    info,
                )
                .label(label);
            }
            list = list.child(item);
        }
        list
    };
    kv_row(t, if card { "Card reward" } else { "Boss relic" }, value)
}

fn hover_value(s: &State, t: &Style, value: El, key: String, info: Option<preview::Preview>) -> El {
    match info {
        Some(info) => preview::target(s, value.hover(t.ink.alpha(0.06)).radius(4.), key, info),
        None => value,
    }
}

fn outcome_rows(s: &State, t: &Style, outcomes: &[FloorOutcome], key_prefix: &str) -> Vec<El> {
    let mut rows = Vec::new();
    for (index, outcome) in outcomes.iter().enumerate() {
        let key = format!("{key_prefix}-{index}");
        match outcome {
            FloorOutcome::Encounter(enemies) => {
                rows.push(kv_row(
                    t,
                    "Encounter",
                    line(enemies, 13.5, 600., t.ink).w_full().wrap(),
                ));
            }
            FloorOutcome::Event { name, choice } => {
                rows.push(kv_row(
                    t,
                    "Event",
                    line(name, 13.5, 600., t.ink).w_full().wrap(),
                ));
                if let Some(choice) = choice {
                    rows.push(kv_row(
                        t,
                        "Choice",
                        line(choice, 13.5, 500., t.ink).w_full().wrap(),
                    ));
                }
            }
            FloorOutcome::Campfire { action, data } => {
                let text = campfire_display(action, data.as_deref(), &s.names);
                let value = line(&text, 13.5, 550., t.ink).w_full().wrap();
                let info = data
                    .as_deref()
                    .filter(|_| matches!(action.as_str(), "SMITH" | "TOKE"))
                    .and_then(|card| s.names.preview(card, 0));
                let value = hover_value(s, t, value, format!("{key}-campfire"), info).label(text);
                rows.push(kv_row(t, "Campfire", value));
            }
            FloorOutcome::CardReward(offer) => {
                rows.push(offer_view(s, t, true, offer, &key));
            }
            FloorOutcome::Relic(id) => {
                let value = line(s.names.relic(id), 13.5, 600., t.ink).w_full().wrap();
                let value = hover_value(
                    s,
                    t,
                    value,
                    format!("{key}-relic"),
                    s.names.relic_preview(id),
                );
                rows.push(kv_row(t, "Relic", value));
            }
            FloorOutcome::Potion(id) => {
                let value = line(s.names.potion(id), 13.5, 550., t.ink).w_full().wrap();
                let value = hover_value(
                    s,
                    t,
                    value,
                    format!("{key}-potion"),
                    s.names.potion_preview(id),
                );
                rows.push(kv_row(t, "Potion", value));
            }
            FloorOutcome::Purchased(id) => {
                let value = line(s.names.item(id), 13.5, 550., t.ink).w_full().wrap();
                let value = hover_value(
                    s,
                    t,
                    value,
                    format!("{key}-purchased"),
                    s.names.item_preview(id),
                );
                rows.push(kv_row(t, "Purchased", value));
            }
            FloorOutcome::Removed(id) => {
                let value = line(s.names.card(id), 13.5, 550., t.ink).w_full().wrap();
                let value = hover_value(
                    s,
                    t,
                    value,
                    format!("{key}-removed"),
                    s.names.preview(id, 0),
                );
                rows.push(kv_row(t, "Removed", value));
            }
        }
    }
    rows
}

fn checkpoint_link(s: &State, t: &Style, page: &Page, p: &Point) -> El {
    let id = p.id.clone();
    let tag = s.book.tag(p);
    let bookmarked = s.book.is_bookmarked(p);
    let restored = !s.book.attempts(p).is_empty();
    let stage_text = stage(p);
    let floor_text = floor_number(p)
        .map(|f| format!("Floor {f}"))
        .unwrap_or_else(|| "Unnumbered floor".into());

    let mut a11y_parts = vec![floor_text, stage_text.clone()];
    if bookmarked {
        a11y_parts.push("Bookmarked".into());
    }
    if restored {
        a11y_parts.push("Restored".into());
    }
    if tag.cleared {
        a11y_parts.push("Archived".into());
    }
    if !tag.label.is_empty() {
        a11y_parts.push(tag.label.clone());
    }

    let mut top = row().w_full().gap(10.).center_y().flex_wrap();
    if bookmarked {
        top = top.child(crate::ribbon(t, true, 14.));
    }
    top = top.child(line(stage_text, 13., 600., t.ink));
    if restored {
        top = top.child(line("Restored", 11.5, 600., t.gold));
    }
    if tag.cleared {
        top = top.child(line("Archived", 11.5, 600., t.secondary));
    }
    top = top.child(el().grow(1.));
    if let Some(hp) = p.state["current_health"].as_i64() {
        top = top.child(line(format!("{hp} HP"), 11.5, 500., t.secondary));
    }
    if let Some(gold) = p.state["gold"].as_i64() {
        top = top.child(line(format!("{gold} gold"), 11.5, 500., t.secondary));
    }
    let when = p.when();
    if !when.is_empty() {
        top = top.child(line(when, 11.5, 400., t.secondary));
    }

    let mut link = col()
        .key(format!("visit-{id}"))
        .role("button")
        .focusable(true)
        .label(a11y_parts.join(", "))
        .w_full()
        .px(10.)
        .py(7.)
        .gap(3.)
        .radius(6.)
        .fill(if id == page.id { t.control } else { t.tile })
        .hover(t.control)
        .child(top);
    if !tag.label.is_empty() {
        link = link.child(line(tag.label, 12.5, 500., t.gold).w_full().wrap_anywhere());
    }
    link.on_press(move |s: &mut State, tx: &mut rune::Tx| {
        jump(s, &id);
        tx.scroll_into_view(id.clone());
    })
}

fn render_items(
    s: &State,
    t: &Style,
    page: &Page,
    items: &[TimelineItem],
    point_map: &HashMap<&str, &Point>,
    scope: &str,
    has_recorded_data: bool,
) -> El {
    let mut stack = col().key(format!("{scope}-sections")).w_full().gap(6.);
    for (item_idx, item) in items.iter().enumerate() {
        match item {
            TimelineItem::Floor(section) => {
                if let Some(change) = &section.transition {
                    stack = stack.child(
                        line(change, 12., 500., t.secondary)
                            .key(format!("{scope}-transition-{item_idx}"))
                            .w_full()
                            .wrap(),
                    );
                }
                stack = stack.child(t.divider().key(format!("{scope}-div-{item_idx}")));

                let floor_label = match section.floor {
                    Some(f) => format!("Floor {f}"),
                    None => "Floor unavailable".into(),
                };
                let mut eyebrow = row()
                    .key(format!("{scope}-floor-{item_idx}"))
                    .w_full()
                    .gap(10.)
                    .center_y()
                    .flex_wrap()
                    .child(line(floor_label, 12., 500., t.secondary));
                if section.revisit {
                    eyebrow = eyebrow.child(line("Revisit", 11.5, 600., t.gold));
                }
                if section.recorded_only {
                    eyebrow = eyebrow.child(line("Recorded only", 11.5, 500., t.secondary));
                }

                let left = col().grow(1.).w(0.).gap(2.).child(eyebrow).child(
                    line(&section.room_title, 17., 700., t.ink)
                        .key(format!("{scope}-title-{item_idx}"))
                        .w_full()
                        .wrap(),
                );

                let mut header = row().w_full().gap(12.).center_y().child(left);
                if section.hp_delta.is_some() || section.gold_delta.is_some() {
                    let mut deltas = row()
                        .key(format!("{scope}-deltas-{item_idx}"))
                        .gap(10.)
                        .center_y();
                    if let Some(d) = section.hp_delta {
                        deltas = deltas.child(line(
                            format!("{d:+} HP"),
                            13.,
                            650.,
                            if d > 0 { t.upgrade } else { t.health },
                        ));
                    }
                    if let Some(d) = section.gold_delta {
                        deltas = deltas.child(line(
                            format!("{d:+} gold"),
                            13.,
                            650.,
                            if d > 0 { t.gold } else { t.secondary },
                        ));
                    }
                    header = header.child(deltas);
                }

                let mut block = col()
                    .key(format!("{scope}-section-{item_idx}"))
                    .w_full()
                    .py(4.)
                    .gap(6.)
                    .child(header);

                if !section.outcomes.is_empty() {
                    let mut list = col().w_full().gap(5.);
                    for row_el in outcome_rows(
                        s,
                        t,
                        &section.outcomes,
                        &format!("{scope}-outcome-{item_idx}"),
                    ) {
                        list = list.child(row_el);
                    }
                    block = block.child(list);
                } else if has_recorded_data && !section.recorded_only {
                    block = block.child(t.sub("No recorded outcomes on this floor"));
                }

                for id in &section.checkpoint_ids {
                    if let Some(point) = point_map.get(id.as_str()) {
                        block = block.child(checkpoint_link(s, t, page, point));
                    }
                }

                stack = stack.child(block);
            }
            TimelineItem::Unnumbered(unnumbered) => {
                stack = stack.child(t.divider().key(format!("{scope}-div-{item_idx}")));
                let mut block = col()
                    .key(format!("{scope}-unnumbered-{item_idx}"))
                    .w_full()
                    .py(4.)
                    .gap(6.)
                    .child(
                        col()
                            .w_full()
                            .gap(2.)
                            .child(line("Unnumbered records", 12., 500., t.secondary))
                            .child(line("Boss relics", 17., 700., t.ink)),
                    );
                let mut list = col().w_full().gap(5.);
                for (offer_idx, offer) in unnumbered.boss_relics.iter().enumerate() {
                    list = list.child(offer_view(
                        s,
                        t,
                        false,
                        offer,
                        &format!("{scope}-boss-{item_idx}-{offer_idx}"),
                    ));
                }
                block = block.child(list);
                stack = stack.child(block);
            }
        }
    }
    stack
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
    let points = group_points(s, anchor);
    let start = points.iter().position(|p| p.id == anchor.id).unwrap();
    let title = if run.4.is_empty() { "Timeline" } else { &run.4 };

    let character = Hero::parse(&anchor.name);
    let hero_name = character.map_or(anchor.name.as_str(), |(h, _)| h.name());
    let hero_color = character.map_or(t.gold, |(h, _)| h.color(t.dark));
    let mut settings_row = row()
        .w_full()
        .gap(14.)
        .center_y()
        .flex_wrap()
        .child(line(hero_name, 13.5, 650., hero_color));
    if let Some((_, Some(profile))) = character {
        settings_row = settings_row.child(t.sub(format!("Profile {profile}")));
    }
    settings_row = settings_row
        .child(t.sub(format!(
            "Ascension {}",
            anchor.state["ascension_level"].as_i64().unwrap_or(0)
        )))
        .child(t.sub(format!("Seed {}", anchor.seed())));

    let header_block = col()
        .key("timeline-header")
        .w_full()
        .gap(6.)
        .child(line(title, 22., 700., t.ink).w_full().wrap_anywhere())
        .child(settings_row);

    let mut body = col()
        .key("timeline-body")
        .w_full()
        .padding(18.)
        .gap(8.)
        .child(header_block);

    if let Some(at) = page.alternate
        && page.record.is_none()
        && !page.sharing
        && !page.editing
    {
        body = body.child(
            row()
                .key("timeline-alternate")
                .w_full()
                .gap(10.)
                .center_y()
                .flex_wrap()
                .child(line("Alternate pick after restore", 12., 600., t.gold))
                .child(line(format!("Floor {at}"), 12., 550., t.ink))
                .child(t.sub("Same offer, different recorded choice.")),
        );
    }

    if let Some(record) = &page.record {
        let header = row()
            .w_full()
            .center_y()
            .gap(8.)
            .flex_wrap()
            .child(line("Manual run history", 16., 700., t.ink).grow(1.))
            .child(
                t.button("close-record", "Back to Timeline", Button::Secondary, |s| {
                    if let Some(page) = &mut s.journey {
                        page.record = None;
                    }
                }),
            );
        let mut meta = row().w_full().gap(12.).center_y().flex_wrap().child(line(
            &record.source,
            12.5,
            600.,
            t.ink,
        ));
        if let Some(outcome) = &record.outcome_label {
            meta = meta.child(line(outcome, 12.5, 600., t.gold));
        }
        if let Some(end) = record.floor_reached {
            meta = meta.child(t.sub(format!("Floor {end}")));
        }
        let manual_items = build_manual_items(record);
        let point_map = HashMap::new();
        let mut manual_panel = col()
            .key("timeline-manual")
            .w_full()
            .gap(8.)
            .child(t.divider())
            .child(header)
            .child(meta)
            .child(
                t.sub("Manual inspection only. Not matched to captured checkpoints; verify the profile and attempt yourself.")
                    .w_full()
                    .wrap(),
            );
        if manual_items.is_empty() {
            manual_panel = manual_panel.child(t.divider()).child(
                col()
                    .key("manual-empty")
                    .w_full()
                    .py(8.)
                    .gap(4.)
                    .child(line(
                        "No recorded floors or decisions in this .run file",
                        13.5,
                        600.,
                        t.ink,
                    ))
                    .child(
                        t.sub("The file matched character, seed, and ascension, but contains no floor route or choices.")
                            .w_full()
                            .wrap(),
                    ),
            );
        } else {
            manual_panel = manual_panel.child(render_items(
                s,
                t,
                page,
                &manual_items,
                &point_map,
                "manual",
                true,
            ));
        }
        return col()
            .key(format!("run-page-{}", page.id))
            .grow(1.)
            .w(0.)
            .h_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset_state(preview::on_scroll)
            .child(body.child(manual_panel));
    }

    if page.sharing {
        use campfire_core::share::{Format, summary};
        let privacy = t
            .sub("The text and CSV exclude seeds, profiles, dates, notes, collection names and raw IDs.")
            .w_full()
            .wrap();
        let private = col()
            .w_full()
            .gap(2.)
            .child(line("Private archive", 14., 650., t.gold))
            .child(
                t.sub("Includes actual game saves, seeds, notes and labels. Keep it private.")
                    .w_full()
                    .wrap(),
            );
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
        body = body.child(
            col()
                .key("timeline-export")
                .w_full()
                .gap(8.)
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
                .child(destination(t, &points, Format::Archive)),
        );
    } else if page.editing {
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
        body = body.child(
            col()
                .key("timeline-organizer")
                .w_full()
                .gap(8.)
                .child(t.divider())
                .child(
                    line(format!("Organize from {}", floor(anchor)), 15., 650., t.ink)
                        .w_full()
                        .wrap(),
                )
                .child(
                    t.sub("Enter a new collection to split this run, or reuse a name to merge matching attempts. Leave blank for automatic grouping. Choose which captures to move:")
                        .w_full()
                        .wrap(),
                )
                .child(input)
                .child(controls),
        );
    } else {
        if points.len() > 1 {
            body = body.child(
                col()
                    .key("timeline-graph")
                    .w_full()
                    .child(crate::graph::graph(s, t, &points, width - 36.)),
            );
        }
        match &page.plan.origin {
            RecordOrigin::MatchedRun {
                outcome,
                floor_reached,
                note,
            } => {
                let mut status = row().w_full().gap(12.).center_y().flex_wrap().child(line(
                    "Matched local .run",
                    12.5,
                    650.,
                    t.gold,
                ));
                if let Some(label) = outcome {
                    status = status.child(line(label, 12.5, 600., t.ink));
                }
                if let Some(end) = floor_reached {
                    status = status.child(t.sub(format!("Floor {end}")));
                }
                body = body.child(
                    col()
                        .key("timeline-origin")
                        .w_full()
                        .gap(3.)
                        .child(status)
                        .child(t.sub(note).w_full().wrap()),
                );
            }
            RecordOrigin::ActiveMetrics {
                segmented: true, ..
            } => {
                body = body.child(
                    t.sub("Scoped per attempt segment")
                        .key("timeline-segmented")
                        .w_full()
                        .wrap(),
                );
            }
            RecordOrigin::ActiveMetrics {
                segmented: false, ..
            } => {}
            RecordOrigin::None {
                has_restores_or_revisits,
            } => {
                let hint = if *has_restores_or_revisits {
                    format!(
                        "No recorded decisions in these checkpoints, and automatic .run matching is off for restored or revisited runs. Choose {} to inspect a .run file manually.",
                        open_run_history_hint()
                    )
                } else {
                    format!(
                        "No recorded decisions in these checkpoints. Choose {} to inspect a completed .run file.",
                        open_run_history_hint()
                    )
                };
                body = body.child(t.sub(hint).key("timeline-empty-metrics").w_full().wrap());
            }
        }
    }

    let point_map: HashMap<&str, &Point> = points.iter().map(|&p| (p.id.as_str(), p)).collect();
    body = body.child(render_items(
        s,
        t,
        page,
        &page.plan.items,
        &point_map,
        "timeline",
        page.plan.has_recorded_data(),
    ));

    col()
        .key(format!("run-page-{}", page.id))
        .grow(1.)
        .w(0.)
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_scroll_offset_state(preview::on_scroll)
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_point(id: &str, date: f64, state: serde_json::Value) -> Point {
        Point {
            id: id.into(),
            name: "IRONCLAD.autosave".into(),
            date,
            digest: String::new(),
            state,
        }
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

    #[test]
    fn groups_adjacent_same_floor_captures_and_uses_most_informative_compatible_metrics() {
        let mut s = State::default();
        // Capture order (oldest -> newest): f1 -> f3_before -> f3_after
        let f1 = make_point(
            "f1",
            10.,
            json!({
                "seed": 7,
                "floor_num": 1,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 80,
                "gold": 99,
                "metric_playtime": 10
            }),
        );
        let f3_before = make_point(
            "f3-before",
            30.,
            json!({
                "seed": 7,
                "floor_num": 3,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "post_combat": false,
                "current_health": 74,
                "gold": 115,
                "metric_playtime": 30,
                "metric_path_per_floor": ["M", "?"],
                "metric_path_taken": ["M", "?", "M"],
                "metric_current_hp_per_floor": [74, 74],
                "metric_gold_per_floor": [115, 115],
                "metric_damage_taken": [{"floor": 1, "enemies": "Jaw Worm"}],
                "metric_card_choices": [{"floor": 1, "picked": "Pommel Strike", "not_picked": ["Cleave", "Anger"]}],
                "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Banana"}]
            }),
        );
        let f3_after = make_point(
            "f3-after",
            40.,
            json!({
                "seed": 7,
                "floor_num": 3,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "post_combat": true,
                "current_health": 68,
                "gold": 133,
                "metric_playtime": 40,
                "metric_path_per_floor": ["M", "?", "M"],
                "metric_path_taken": ["M", "?", "M"],
                "metric_current_hp_per_floor": [74, 74, 68],
                "metric_gold_per_floor": [115, 115, 133],
                "metric_damage_taken": [
                    {"floor": 1, "enemies": "Jaw Worm"},
                    {"floor": 3, "enemies": "Chosen"}
                ],
                "metric_card_choices": [
                    {"floor": 1, "picked": "Pommel Strike", "not_picked": ["Cleave", "Anger"]},
                    {"floor": 3, "picked": "Shrug It Off", "not_picked": ["Flex", "Clash"]}
                ],
                "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Banana"}]
            }),
        );
        // Book stores newest first.
        s.book.points = vec![f3_after.clone(), f3_before.clone(), f1.clone()];

        // Even when anchored on the early Floor 1 checkpoint, compatible active metrics populate Floors 1..3.
        let page = Page::new(&s, &f1);
        assert!(matches!(
            page.plan.origin,
            RecordOrigin::ActiveMetrics {
                max_floor: Some(3),
                segmented: false
            }
        ));
        assert_eq!(page.plan.items.len(), 3);
        let floors: Vec<&VisitSection> = page
            .plan
            .items
            .iter()
            .map(|item| match item {
                TimelineItem::Floor(v) => v,
                TimelineItem::Unnumbered(_) => panic!("unexpected unnumbered section"),
            })
            .collect();

        // Floor 1: captured + recorded outcomes + exact Floor 1 delta (80 -> 74, 99 -> 115).
        assert_eq!(floors[0].floor, Some(1));
        assert_eq!(floors[0].room_title, "Combat");
        assert!(!floors[0].recorded_only && !floors[0].revisit);
        assert_eq!(floors[0].checkpoint_ids, vec!["f1"]);
        assert_eq!(floors[0].hp_delta, Some(-6));
        assert_eq!(floors[0].gold_delta, Some(16));
        assert_eq!(floors[0].outcomes.len(), 2);

        // Floor 2: recorded-only Mystery -> Event between F1 and F3.
        assert_eq!(floors[1].floor, Some(2));
        assert_eq!(floors[1].room_title, "Mystery → Event");
        assert!(floors[1].recorded_only);
        assert!(floors[1].checkpoint_ids.is_empty());
        assert_eq!(floors[1].hp_delta, None);
        assert_eq!(floors[1].gold_delta, None);

        // Floor 3: grouped Before combat + After combat into one section, outcomes once, delta -6 HP / +18 gold.
        assert_eq!(floors[2].floor, Some(3));
        assert_eq!(floors[2].room_title, "Combat");
        assert!(!floors[2].recorded_only && !floors[2].revisit);
        assert_eq!(floors[2].checkpoint_ids, vec!["f3-before", "f3-after"]);
        assert_eq!(floors[2].hp_delta, Some(-6));
        assert_eq!(floors[2].gold_delta, Some(18));
        assert_eq!(floors[2].outcomes.len(), 2);
    }

    #[test]
    fn revisits_stay_distinct_and_never_mix_attempts_or_duplicate_floors() {
        let mut s = State::default();
        let f1 = make_point(
            "f1",
            10.,
            json!({
                "seed": 9,
                "floor_num": 1,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 80,
                "gold": 99,
                "metric_playtime": 10
            }),
        );
        let f3_a = make_point(
            "f3-a",
            30.,
            json!({
                "seed": 9,
                "floor_num": 3,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 60,
                "gold": 120,
                "metric_playtime": 30,
                "metric_path_per_floor": ["M", "?", "M"],
                "metric_path_taken": ["M", "?", "M"],
                "metric_current_hp_per_floor": [74, 74, 60],
                "metric_gold_per_floor": [110, 110, 120],
                "metric_card_choices": [
                    {"floor": 1, "picked": "Anger", "not_picked": ["Cleave"]},
                    {"floor": 3, "picked": "Bash", "not_picked": ["Flex"]}
                ],
                "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Banana"}]
            }),
        );
        let f2_b = make_point(
            "f2-b",
            50.,
            json!({
                "seed": 9,
                "floor_num": 2,
                "current_room": "com.megacrit.cardcrawl.rooms.EventRoom",
                "current_health": 74,
                "gold": 110,
                "metric_playtime": 20,
                "metric_path_per_floor": ["M"],
                "metric_path_taken": ["M", "?"],
                "metric_current_hp_per_floor": [74],
                "metric_gold_per_floor": [110],
                "metric_card_choices": [{"floor": 1, "picked": "Anger", "not_picked": ["Cleave"]}]
            }),
        );
        let f3_b = make_point(
            "f3-b",
            60.,
            json!({
                "seed": 9,
                "floor_num": 3,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 70,
                "gold": 135,
                "metric_playtime": 35,
                "metric_path_per_floor": ["M", "?", "M"],
                "metric_path_taken": ["M", "?", "M"],
                "metric_current_hp_per_floor": [74, 79, 70],
                "metric_gold_per_floor": [110, 110, 135],
                "metric_card_choices": [
                    {"floor": 1, "picked": "Anger", "not_picked": ["Cleave"]},
                    {"floor": 3, "picked": "Pommel Strike", "not_picked": ["Flex"]}
                ],
                "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Donut"}]
            }),
        );
        s.book.points = vec![f3_b.clone(), f2_b.clone(), f3_a.clone(), f1.clone()];

        let page = Page::new(&s, &f1);
        assert!(matches!(
            page.plan.origin,
            RecordOrigin::ActiveMetrics {
                segmented: true,
                ..
            }
        ));
        let floors: Vec<&VisitSection> = page
            .plan
            .items
            .iter()
            .map(|item| match item {
                TimelineItem::Floor(v) => v,
                TimelineItem::Unnumbered(_) => panic!("unexpected unnumbered section"),
            })
            .collect();
        // Segment 1: F1, F2 (recorded-only, Banana), F3 (Bash).
        // Segment 2: F2 (revisit, Donut, no duplicate F1!), F3 (revisit, Pommel Strike).
        assert_eq!(floors.len(), 5);
        assert_eq!(floors[0].floor, Some(1));
        assert_eq!(floors[1].floor, Some(2));
        assert!(!floors[1].revisit && floors[1].recorded_only);
        assert_eq!(
            floors[1].outcomes,
            vec![FloorOutcome::Event {
                name: "Big Fish".into(),
                choice: Some("Banana".into())
            }]
        );
        assert_eq!(floors[2].floor, Some(3));
        assert!(!floors[2].revisit);
        assert_eq!(floors[2].hp_delta, Some(-14));
        assert!(matches!(
            &floors[2].outcomes[0],
            FloorOutcome::CardReward(Offer { picked: Some(c), .. }) if c == "Bash"
        ));

        assert_eq!(floors[3].floor, Some(2));
        assert!(floors[3].revisit && !floors[3].recorded_only);
        assert_eq!(
            floors[3].transition.as_deref(),
            Some("Returned from floor 3")
        );
        assert_eq!(floors[3].hp_delta, Some(5));
        assert_eq!(
            floors[3].outcomes,
            vec![FloorOutcome::Event {
                name: "Big Fish".into(),
                choice: Some("Donut".into())
            }]
        );

        assert_eq!(floors[4].floor, Some(3));
        assert!(floors[4].revisit);
        assert_eq!(floors[4].hp_delta, Some(-9));
        assert_eq!(floors[4].gold_delta, Some(25));
        assert!(matches!(
            &floors[4].outcomes[0],
            FloorOutcome::CardReward(Offer { picked: Some(c), .. }) if c == "Pommel Strike"
        ));
    }

    #[test]
    fn sparse_gaps_never_invent_deltas() {
        let mut s = State::default();
        let f1 = make_point(
            "f1",
            10.,
            json!({"seed": 3, "floor_num": 1, "current_health": 80, "gold": 99}),
        );
        let f5 = make_point(
            "f5",
            50.,
            json!({"seed": 3, "floor_num": 5, "current_health": 52, "gold": 210}),
        );
        s.book.points = vec![f5, f1.clone()];

        let page = Page::new(&s, &f1);
        assert!(matches!(page.plan.origin, RecordOrigin::None { .. }));
        assert_eq!(page.plan.items.len(), 2);
        let TimelineItem::Floor(first) = &page.plan.items[0] else {
            panic!("expected floor");
        };
        let TimelineItem::Floor(second) = &page.plan.items[1] else {
            panic!("expected floor");
        };
        assert_eq!(first.hp_delta, None);
        assert_eq!(first.gold_delta, None);
        assert_eq!(second.hp_delta, None);
        assert_eq!(second.gold_delta, None);
        assert_eq!(
            second.transition.as_deref(),
            Some("3 intervening floors not captured")
        );
    }

    #[test]
    fn same_floor_conflict_splits_visits_and_preserves_unnumbered_checkpoint() {
        let mut s = State::default();
        let after = make_point(
            "f4-after",
            10.,
            json!({
                "seed": 11,
                "floor_num": 4,
                "post_combat": true,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 50,
                "gold": 120,
                "metric_playtime": 60,
                "metric_card_choices": [{"floor": 4, "picked": "Anger", "not_picked": ["Cleave"]}]
            }),
        );
        let retry_before = make_point(
            "f4-retry",
            20.,
            json!({
                "seed": 11,
                "floor_num": 4,
                "post_combat": false,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 65,
                "gold": 100,
                "metric_playtime": 45
            }),
        );
        let unnumbered = make_point(
            "unknown-floor",
            30.,
            json!({
                "seed": 11,
                "current_room": "com.megacrit.cardcrawl.rooms.EventRoom"
            }),
        );
        s.book.points = vec![unnumbered, retry_before, after.clone()];

        let page = Page::new(&s, &after);
        assert_eq!(page.plan.items.len(), 3);
        let TimelineItem::Floor(first) = &page.plan.items[0] else {
            panic!("expected floor");
        };
        let TimelineItem::Floor(second) = &page.plan.items[1] else {
            panic!("expected floor");
        };
        let TimelineItem::Floor(third) = &page.plan.items[2] else {
            panic!("expected floor");
        };
        assert_eq!(first.checkpoint_ids, vec!["f4-after"]);
        assert!(!first.revisit);
        assert_eq!(first.outcomes.len(), 1);
        assert_eq!(second.checkpoint_ids, vec!["f4-retry"]);
        assert!(second.revisit);
        assert!(second.outcomes.is_empty());
        assert_eq!(second.hp_delta, None);
        assert_eq!(third.floor, None);
        assert_eq!(third.checkpoint_ids, vec!["unknown-floor"]);
    }

    #[test]
    fn boss_relics_do_not_duplicate_shared_prefix_across_revisit_segments() {
        let mut s = State::default();
        let seg1 = make_point(
            "s1",
            10.,
            json!({
                "seed": 12,
                "floor_num": 20,
                "metric_playtime": 100,
                "metric_boss_relics": [
                    {"picked": "Astrolabe", "not_picked": ["Tiny House"]}
                ]
            }),
        );
        let seg2 = make_point(
            "s2",
            20.,
            json!({
                "seed": 12,
                "floor_num": 18,
                "metric_playtime": 90,
                "metric_boss_relics": [
                    {"picked": "Astrolabe", "not_picked": ["Tiny House"]},
                    {"picked": "Runic Pyramid", "not_picked": ["Sozu"]}
                ]
            }),
        );
        let mut seg3 = seg2.clone();
        seg3.id = "s3".into();
        seg3.date = 30.;
        seg3.state["metric_playtime"] = json!(80);
        s.book.points = vec![seg3, seg2, seg1.clone()];
        let page = Page::new(&s, &seg1);
        let unnumbered: Vec<&UnnumberedSection> = page
            .plan
            .items
            .iter()
            .filter_map(|item| match item {
                TimelineItem::Unnumbered(u) => Some(u),
                TimelineItem::Floor(_) => None,
            })
            .collect();
        assert_eq!(unnumbered.len(), 2);
        assert_eq!(unnumbered[0].boss_relics.len(), 1);
        assert_eq!(
            unnumbered[0].boss_relics[0].picked.as_deref(),
            Some("Astrolabe")
        );
        assert_eq!(unnumbered[1].boss_relics.len(), 1);
        assert_eq!(
            unnumbered[1].boss_relics[0].picked.as_deref(),
            Some("Runic Pyramid")
        );
    }

    #[test]
    fn conflicting_metrics_across_intervening_sparse_capture_split_segments() {
        let mut s = State::default();
        let f1 = make_point(
            "f1",
            10.,
            json!({
                "seed": 15,
                "floor_num": 1,
                "metric_playtime": 10,
                "metric_card_choices": [{"floor": 1, "picked": "Anger", "not_picked": ["Cleave"]}]
            }),
        );
        let f2_sparse = make_point(
            "f2",
            20.,
            json!({
                "seed": 15,
                "floor_num": 2,
                "metric_playtime": 20
            }),
        );
        let f3_conflict = make_point(
            "f3",
            30.,
            json!({
                "seed": 15,
                "floor_num": 3,
                "metric_playtime": 30,
                "metric_card_choices": [
                    {"floor": 1, "picked": "Cleave", "not_picked": ["Anger"]},
                    {"floor": 3, "picked": "Bash", "not_picked": ["Flex"]}
                ]
            }),
        );
        s.book.points = vec![f3_conflict, f2_sparse, f1.clone()];
        let page = Page::new(&s, &f1);
        assert!(matches!(
            page.plan.origin,
            RecordOrigin::ActiveMetrics {
                segmented: true,
                ..
            }
        ));
        let floors: Vec<&VisitSection> = page
            .plan
            .items
            .iter()
            .map(|item| match item {
                TimelineItem::Floor(v) => v,
                TimelineItem::Unnumbered(_) => panic!("unexpected unnumbered"),
            })
            .collect();
        assert_eq!(floors.len(), 3);
        assert!(matches!(
            &floors[0].outcomes[0],
            FloorOutcome::CardReward(Offer { picked: Some(c), .. }) if c == "Anger"
        ));
        assert!(floors[1].outcomes.is_empty());
        assert!(matches!(
            &floors[2].outcomes[0],
            FloorOutcome::CardReward(Offer { picked: Some(c), .. }) if c == "Bash"
        ));
    }
}
