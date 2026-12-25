use crate::{El, Hero, Point, State, Style, hero, line, notes, row};
use rune::{Key, KeyEvent, Tx};
use std::collections::HashMap;

// No persistent run UUID is present in vanilla autosaves.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Run(String, i64, i64, i64, pub String);
impl Run {
    pub(crate) fn of(s: &State, p: &Point) -> Self {
        let n = |k: &str| p.state[k].as_i64().unwrap_or_default();
        Self(
            p.name.clone(),
            n("seed"),
            n("ascension_level"),
            n("daily_date"),
            s.book.collection(p).into(),
        )
    }
}

pub struct Group<'a> {
    run: Run,
    pub points: Vec<&'a Point>,
    pub open: bool,
    pub oldest: &'a str,
}

pub struct History<'a> {
    pub groups: Vec<Group<'a>>,
    pub visible: Vec<&'a Point>,
    pub selected: Option<&'a Point>,
    pub count: usize,
}

impl State {
    pub fn history(&self) -> History<'_> {
        let q = self.query.text.trim().to_lowercase();
        let change = q.split_once(':').filter(|(kind, _)| {
            matches!(
                *kind,
                "gained" | "lost" | "value" | "upgraded" | "hp" | "gold"
            )
        });
        let mut prior = HashMap::new();
        if change.is_some() {
            let mut previous = HashMap::new();
            for p in self.book.points.iter().rev() {
                if let Some(a) = previous.insert(Run::of(self, p), p) {
                    prior.insert(&p.id, a);
                }
            }
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut index = HashMap::new();
        let mut count = 0;
        let mut oldest = HashMap::new();
        let selected_run = self
            .book
            .points
            .iter()
            .find(|p| p.id == self.selected)
            .map(|p| Run::of(self, p));
        for p in &self.book.points {
            // Older captures still count as comparison targets when hidden by a filter.
            let run = Run::of(self, p);
            oldest.insert(run.clone(), p.id.as_str());
            if self
                .filter
                .is_some_and(|h| Hero::parse(&p.name).map(|v| v.0) != Some(h))
                || self.book.tag(p).cleared != self.cleared
                || !match change {
                    Some((kind, term)) => prior.get(&p.id).is_some_and(|a| {
                        crate::compare::matches_change(self, a, p, kind, term.trim())
                    }),
                    None if q == "is:bookmark" => self.book.tag(p).bookmarked,
                    None if q == "is:practice" => self.book.tag(p).practice,
                    None if q == "is:replay" => !self.book.attempts(p).is_empty(),
                    None => {
                        q.is_empty()
                            || run.4.to_lowercase().contains(&q)
                            || self.book.matches(p, &q, self.cleared)
                            || self.names.matches(p, &q)
                    }
                }
            {
                continue;
            }
            let i = *index.entry(run.clone()).or_insert_with(|| {
                let i = groups.len();
                let open = !q.is_empty()
                    || self
                        .expanded
                        .get(&run)
                        .copied()
                        .unwrap_or(i == 0 || selected_run.as_ref() == Some(&run));
                groups.push(Group {
                    run,
                    points: vec![],
                    open,
                    oldest: "",
                });
                i
            });
            groups[i].points.push(p);
            count += 1;
        }
        for group in &mut groups {
            group.oldest = oldest[&group.run];
        }
        let visible: Vec<_> = groups
            .iter()
            .filter(|g| g.open)
            .flat_map(|g| g.points.iter().copied())
            .collect();
        let selected = visible
            .iter()
            .copied()
            .find(|p| p.id == self.selected)
            .or_else(|| visible.first().copied());
        History {
            groups,
            visible,
            selected,
            count,
        }
    }
    pub fn previous(&self, id: &str) -> Option<&Point> {
        let mut points = self.book.points.iter();
        let run = Run::of(self, points.find(|p| p.id == id)?);
        points.find(|p| Run::of(self, p) == run)
    }
}

impl Style {
    pub fn run_header(&self, s: &State, group: &Group) -> El {
        let p = group.points[0];
        let run = group.run.clone();
        let open = group.open;
        let title = if run.4.is_empty() {
            format!("{}  ·  {}  ·  A{}", hero(p), p.seed(), run.2)
        } else {
            format!("{}  ·  {}  ·  {}", run.4, hero(p), p.seed())
        };
        let mut header = row()
            .key(format!("run-{}", p.id))
            .w_full()
            .center_y()
            .gap(6.)
            .px(8.)
            .h(32.)
            .child(line(
                if open { "▾" } else { "▸" },
                12.,
                600.,
                self.secondary,
            ))
            .child(
                line(&title, 11.5, 600., self.ink)
                    .grow(1.)
                    .w(0.)
                    .truncate_fade(),
            )
            .child(self.sub(group.points.len().to_string()));
        if s.query.text.trim().is_empty() {
            header = header
                .role("button")
                .label(format!(
                    "{} {title}",
                    if open { "Collapse" } else { "Expand" }
                ))
                .focusable(true)
                .radius(5.)
                .hover(self.control)
                .on_press(move |s: &mut State| {
                    s.expanded.insert(run.clone(), !open);
                    if open
                        && s.book
                            .points
                            .iter()
                            .any(|p| p.id == s.selected && Run::of(s, p) == run)
                    {
                        s.select("");
                    }
                    s.pending = None;
                    s.clear_preview();
                });
        }
        header
    }
}

pub fn key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.note.is_some() {
        return false;
    }
    match e.key {
        Key::Escape if s.plan.is_some() => {
            s.plan = None;
            s.clear_preview();
        }
        _ if s.plan.is_some() => return false,
        Key::Escape if s.health.is_some() => {
            s.health = None;
            s.clear_preview();
        }
        _ if s.health.is_some() => return false,
        Key::Escape if s.replay.is_some() => {
            s.replay = None;
            s.clear_preview();
        }
        _ if s.replay.is_some() => return false,
        Key::Escape if s.journey.is_some() => {
            s.journey = None;
            s.clear_preview();
        }
        _ if s.journey.is_some() => return false,
        Key::Escape if s.pending.is_some() => {
            s.pending = None;
            s.clear_preview();
        }
        _ if s.pending.is_some() => return false,
        Key::Command('f') => tx.focus("search", true),
        Key::Command('n') => {
            let Some(id) = s.history().selected.map(|p| p.id.clone()) else {
                return false;
            };
            notes::begin(s, &id, tx);
        }
        Key::Escape if tx.text_focused() => {
            s.query.clear();
            s.select("");
            tx.blur();
        }
        Key::Escape => {
            s.filters = Default::default();
            s.end_comparison();
            s.clear_preview();
            tx.blur();
        }
        Key::Up | Key::Down => {
            let history = s.history();
            let Some(current) = history.selected else {
                return false;
            };
            let i = history
                .visible
                .iter()
                .position(|p| p.id == current.id)
                .unwrap();
            let i = if e.key == Key::Up {
                i.saturating_sub(1)
            } else {
                (i + 1).min(history.visible.len() - 1)
            };
            let id = history.visible[i].id.clone();
            s.choose_endpoint(&id);
            tx.focus(id.clone(), true);
            tx.scroll_into_view(id);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, AppSpec, Job, toast, view};
    use rune::{Env, Runtime};
    use serde_json::json;
    fn fixture() -> Runtime<State> {
        sized_fixture((970., 760.), true)
    }
    fn sized_fixture(size: (f32, f32), dark: bool) -> Runtime<State> {
        let mut rt = App::new(AppSpec {
            on_key: Some(key),
            poll: Some(toast::poll),
            ..AppSpec::new("Campfire", size, State::default, view)
        })
        .headless_runtime(size, Env::new(dark, 1.));
        for (id, seed, floor) in [("new", 1, 10), ("other", 2, 41), ("prior", 1, 9)] {
            rt.state.book.points.push(Point{id:id.into(),name:"IRONCLAD.autosave".into(),date:0.,digest:String::new(),
            state:json!({"seed":seed,"floor_num":floor,"current_health":60,"max_health":80,"gold":110,
                "cards":[{"id":"Strike_R"},{"id":"Strike_R","upgrades":1},{"id":"Bludgeon"},{"id":"Inflame"}],
                "relics":["Anchor","Ginger"]})});
        }
        rt
    }
    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent::from(key));
        rt.frame(0.4);
    }
    fn click(rt: &mut Runtime<State>, key: &str) {
        rt.try_click(key).unwrap();
        rt.frame(0.4);
    }
    #[test]
    fn comparison_never_crosses_profiles_or_ascensions() {
        let mut rt = fixture();
        rt.state.book.points[2].name = "1_IRONCLAD.autosave".into();
        assert!(rt.state.previous("new").is_none());
        assert_eq!(rt.state.history().groups.len(), 3);
        rt.state.book.points[2].name = "IRONCLAD.autosave".into();
        rt.state.book.points[2].state["ascension_level"] = json!(12);
        assert!(rt.state.previous("new").is_none());
        rt.state.book.points[2].state["ascension_level"] = json!(0);
        rt.state.book.points[2].state["daily_date"] = json!(20261223);
        assert!(rt.state.previous("new").is_none());
    }
    #[test]
    fn delete_requires_confirmation_and_targets_expanded_archived_matches() {
        let mut rt = fixture();
        let root = std::env::temp_dir().join(format!("campfire-ui-delete-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), root.clone()).unwrap();
        store.book = rt.state.book.clone();
        store
            .edit(
                &["new".into(), "prior".into(), "other".into()],
                Some("boss"),
                Some(true),
                false,
            )
            .unwrap();
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        assert!(rt.find("delete-visible").is_none());
        click(&mut rt, "bin");
        click(&mut rt, "delete-visible");
        let pending = rt.state.pending.as_ref().unwrap();
        assert!(pending.delete && pending.question.contains("2 notes"));
        assert_eq!(pending.ids, ["new", "prior"]);
        click(&mut rt, "cancel");
        assert!(rx.try_recv().is_err());
        press(&mut rt, Key::Command('f'));
        press(&mut rt, Key::Text("41".into()));
        click(&mut rt, "delete-visible");
        assert_eq!(rt.state.pending.as_ref().unwrap().ids, ["other"]);
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "confirm");
        assert!(matches!(rx.try_recv(),Ok(Job::Delete(ids)) if ids==["other"]));
    }
    #[test]
    fn missing_game_picker_cancel_and_select() {
        if campfire_core::installation::override_path().is_some() {
            return;
        }
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.state.missing_game = true;
        rt.frame(0.);
        assert!(rt.find("restore").is_none());
        click(&mut rt, "choose-game");
        assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        click(&mut rt, "choose-game");
        let choice = std::env::temp_dir();
        rt.resolve_file_dialog(Some(choice.clone())).unwrap();
        rt.frame(0.1);
        assert!(matches!(rx.try_recv(),Ok(Job::Locate(path)) if path==choice));
        for w in rt.overflow_warnings() {
            panic!("{}", w.message)
        }
    }

    #[test]
    fn missing_game_keeps_archive_browsable() {
        let mut rt = sized_fixture((840., 560.), true);
        rt.state.names = crate::names::Names::load(std::path::Path::new("Cargo.toml"));
        rt.frame(0.);
        assert!(rt.find("card-Strike_R-0").is_some());
        assert!(rt.find("deck-basic").is_some());
        click(&mut rt, "deck-grid");
        assert!(rt.find("grid-Strike_R-0").is_some());
        click(&mut rt, "deck-list");
        assert!(rt.find("card-Strike_R-0").is_some());
        for warning in rt.overflow_warnings() {
            panic!("{}", warning.message)
        }
    }

    #[test]
    fn adaptive_plot() {
        for n in [2, 3, 40] {
            let mut rt = sized_fixture((840., 560.), true);
            rt.state.book.points[1].name = "THE_SILENT.autosave".into();
            for i in 2..n {
                let mut point = rt.state.book.points[0].clone();
                point.id = format!("middle-{i}");
                point.state["floor_num"] = json!(i);
                rt.state.book.points.insert(1, point);
            }
            rt.state.book.points.last_mut().unwrap().state["gold"] = json!(200);
            rt.state.start_comparison("new");
            rt.state.select("prior");
            rt.frame(0.4);
            let end = format!("plot-point-{}", n - 1);
            let (x, y) = rt.find("plot-point-0").unwrap();
            let (x2, y2) = rt.find(&end).unwrap();
            assert!(x2 - x > 430. && (y - y2).abs() < 1.);
            assert!(rt.find("metric-relics").is_some());
            click(&mut rt, "plot-gold");
            assert!(rt.find(&end).unwrap().1 < rt.find("plot-point-0").unwrap().1);
            if n > 2 {
                click(&mut rt, "timeline");
                assert!(rt.find("floor-list").is_some());
                assert!(rt.find("metric-gold").is_some());
            }
            for w in rt.overflow_warnings() {
                panic!("{}", w.message)
            }
            click(&mut rt, "swap-compare");
            assert!(rt.find(&end).unwrap().1 > rt.find("plot-point-0").unwrap().1);
            click(&mut rt, "pick-from");
            click(&mut rt, "filter-Silent");
            click(&mut rt, "other");
            assert_eq!(rt.state.baseline.as_deref(), Some("other"));
            rt.frame(0.);
            rt.frame(0.4);
            assert!(rt.find("different-runs").is_some());
            assert!(rt.find("range-plot").is_none());
        }
    }
    #[test]
    fn choose_any_checkpoint_and_swap() {
        for (size, dark) in [
            ((840., 560.), true),
            ((970., 690.), false),
            ((1280., 840.), true),
        ] {
            let mut rt = sized_fixture(size, dark);
            let other = &mut rt.state.book.points[1];
            other.name = "1_THE_SILENT.autosave".into();
            other.state["current_room"] = json!("TreasureRoomBoss");
            other.state["floor_num"] = json!(10);
            other.state["current_health"] = json!(41);
            other.state["gold"] = json!(298);
            other.state["cards"] = json!([{"id":"A Thousand Cuts","upgrades":1}]);
            other.state["relics"] = json!(["Ring of the Snake"]);
            rt.frame(0.);
            click(&mut rt, "start-compare");
            assert_eq!(rt.state.baseline.as_deref(), Some("new"));
            assert!(rt.find("restore").is_none() && rt.find("swap-compare").is_none());
            click(&mut rt, "filter-Silent");
            click(&mut rt, "other");
            assert_eq!(rt.state.selected, "other");
            assert!(rt.find("metric-gold").is_some());
            assert!(rt.find("diff-Deck-0").is_some());
            assert!(rt.find("diff-Relics-0").is_some());
            for w in rt.overflow_warnings() {
                panic!("{}", w.message)
            }
            click(&mut rt, "swap-compare");
            assert_eq!(rt.state.baseline.as_deref(), Some("other"));
            assert_eq!(rt.state.selected, "new");
            assert!(rt.find("restore").is_none());
            press(&mut rt, Key::Escape);
            assert!(rt.state.baseline.is_none());
            assert!(rt.find("restore").is_some());
        }
    }
    #[test]
    #[ignore = "requires installed game"]
    fn comparison_previews() {
        let mut rt = sized_fixture((970., 850.), true);
        let game = crate::paths().unwrap().1;
        rt.state.names = crate::names::Names::load(&game);
        rt.state.art.frames = crate::card_frame::Frames::load(&game.join("desktop-1.0.jar"));
        rt.state.book.points[2].state["cards"] =
            json!([{"id":"Strike_R"},{"id":"Strike_R"},{"id":"Bludgeon"}]);
        rt.state.book.points[2].state["relics"] = json!(["Ginger"]);
        rt.frame(0.);
        click(&mut rt, "start-compare");
        click(&mut rt, "prior");
        for (key, part) in [
            ("diff-Deck-0-from", "card-type"),
            ("diff-Relics-0-from", "relic-tier"),
        ] {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.3);
            assert!(rt.find(part).is_some(), "{key}");
            rt.pointer_move(5., 10.);
            rt.frame(0.2);
        }
    }

    #[test]
    fn search_uses_previous_in_same_group() {
        let mut rt = fixture();
        rt.state.book.points[0].state["relics"] = json!(["Anchor", "Lantern"]);
        rt.state.book.points[0].state["current_health"] = json!(36);
        for q in ["gained:Lantern", "lost:ginger", "hp:-24"] {
            rt.state.query = rune::TextEdit::new(q);
            let history = rt.state.history();
            assert_eq!(history.count, 1);
            assert_eq!(history.selected.unwrap().id, "new");
        }
        rt.state.query = rune::TextEdit::new("gained:Anchor");
        assert_eq!(rt.state.history().count, 0);
    }
    #[test]
    fn replay_links_and_comparisons_use_only_selected_endpoints() {
        let mut rt = sized_fixture((840., 560.), true);
        let root = std::env::temp_dir().join(format!("campfire-replays-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let labels = json!({"prior":{"cleared":false,"label":"","practice":true,"attempts":[
            {"started":"2026-01-01 10:00:00 UTC","visits":["first"]},
            {"started":"2026-01-01 11:00:00 UTC","visits":["new"]}
        ]}});
        std::fs::write(
            root.join("labels.json"),
            serde_json::to_vec(&labels).unwrap(),
        )
        .unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book.points = rt.state.book.points.clone();
        let mut first = store.book.points[0].clone();
        first.id = "first".into();
        first.state["floor_num"] = json!(12);
        store.book.points.insert(1, first);
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        for q in ["is:replay", "is:practice"] {
            rt.state.query = rune::TextEdit::new(q);
            assert_eq!(rt.state.history().selected.unwrap().id, "prior");
        }
        rt.state.query.clear();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "replays");
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "link-prior-1");
        assert!(
            matches!(rx.try_recv(),Ok(Job::Link(root,1,id,false)) if root=="prior" && id=="new")
        );
        rt.state.busy = false;
        click(&mut rt, "previous-prior-1");
        assert!(rt.find("compare-replay").is_some());
        assert!(rt.find("range-plot").is_none());
        assert_eq!(rt.state.baseline.as_deref(), Some("first"));
        assert_eq!(rt.state.selected, "new");
        // Swapping sides keeps replay comparison mode without fabricating a route graph.
        click(&mut rt, "swap-compare");
        assert!(rt.find("compare-replay").is_some());
        assert!(rt.find("range-plot").is_none());
        assert_eq!(rt.state.baseline.as_deref(), Some("new"));
        assert_eq!(rt.state.selected, "first");
        click(&mut rt, "end-compare");
        // Compare to start also suppresses the route graph.
        click(&mut rt, "replays");
        click(&mut rt, "start-prior-1");
        assert!(rt.find("compare-replay").is_some());
        assert!(rt.find("range-plot").is_none());
        assert_eq!(rt.state.baseline.as_deref(), Some("prior"));
        assert_eq!(rt.state.selected, "new");
    }
    #[test]
    fn replay_same_endpoint_suppresses_attempt_compare_and_visit_jump_works() {
        let mut rt = sized_fixture((840., 560.), true);
        let root =
            std::env::temp_dir().join(format!("campfire-replays-same-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let labels = json!({
            "prior": {
                "cleared": true,
                "label": "",
                "attempts": [
                    {"started": "2026-01-01 10:00:00 UTC", "visits": ["new"]},
                    {"started": "2026-01-01 11:00:00 UTC", "visits": ["new"]}
                ]
            }
        });
        std::fs::write(
            root.join("labels.json"),
            serde_json::to_vec(&labels).unwrap(),
        )
        .unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book.points = rt.state.book.points.clone();
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        rt.frame(0.);
        click(&mut rt, "replays");
        assert!(rt.find("start-prior-1").is_some());
        assert!(rt.find("previous-prior-1").is_none());
        assert!(rt.overflow_warnings().is_empty());
        // Jumping to the archived starting checkpoint switches tabs and selects it.
        click(&mut rt, "root-prior");
        assert!(rt.state.cleared);
        assert_eq!(rt.state.selected, "prior");
        assert!(rt.state.replay.is_none());
    }
    #[test]
    fn practice_filtering_titles_menu_and_bulk_archive_protection() {
        let mut rt = sized_fixture((840., 560.), true);
        let root =
            std::env::temp_dir().join(format!("campfire-ui-practice-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book = rt.state.book.clone();
        let mut third = store.book.points[0].clone();
        third.id = "third".into();
        third.state["floor_num"] = json!(8);
        store.book.points.push(third);
        store.practice("new", true).unwrap();
        store.organize(&["new".into()], None, Some(true)).unwrap();
        store.practice("other", true).unwrap();
        store
            .edit(&["other".into()], None, Some(true), false)
            .unwrap();
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(
            crate::checkpoint_title(
                &rt.state.book.points[0],
                &rt.state.book.tag(&rt.state.book.points[0])
            ),
            "★ Practice · Floor 10 · Room"
        );
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        // Clicking Practice only toggles practice and never triggers Preview or Restore.
        click(&mut rt, "practice");
        assert!(matches!(rx.try_recv(), Ok(Job::Practice(id, false)) if id == "new"));
        assert!(rx.try_recv().is_err());
        rt.state.busy = false;
        // Bulk archive omits practice checkpoint "new" and warns that practice stays in History.
        click(&mut rt, "clear-visible");
        let pending = rt.state.pending.as_ref().unwrap();
        assert!(!pending.delete);
        assert_eq!(pending.ids, ["prior", "third"]);
        assert!(pending.question.contains("Practice checkpoints"));
        click(&mut rt, "cancel");
        // Single archive button still targets the practice checkpoint explicitly.
        click(&mut rt, "clear");
        assert!(matches!(rx.try_recv(), Ok(Job::Archive(ids, false)) if ids == ["new"]));
        rt.state.busy = false;
        // is:practice finds archived practice checkpoints in Archived tab too.
        click(&mut rt, "bin");
        rt.state.query = rune::TextEdit::new("is:practice");
        assert_eq!(rt.state.history().selected.unwrap().id, "other");
        // File -> Show Practice resets tab, filter, comparison, and panels to History is:practice.
        rt.state.filter = Some(Hero::Defect);
        rt.state.start_comparison("other");
        rt.state.show_practice();
        assert!(!rt.state.cleared);
        assert!(rt.state.filter.is_none());
        assert!(rt.state.baseline.is_none());
        assert_eq!(rt.state.query.text, "is:practice");
        assert_eq!(rt.state.history().selected.unwrap().id, "new");
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn health_browser_is_read_only_until_review() {
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "health");
        let health = rx.try_recv().unwrap();
        assert!(matches!(health, Job::Health));
        let root =
            std::env::temp_dir().join(format!("campfire-ui-recovery-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let folder = root.join("Before restore/attempt");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("WATCHER.autosave");
        std::fs::write(&file, b"fixture").unwrap();
        let mut store = crate::Store::open(root.clone(), root.clone()).unwrap();
        let mut reply = crate::Reply::default();
        health.apply(&mut store, &mut reply).unwrap();
        drop(store);
        assert_eq!(std::fs::read(file).unwrap(), b"fixture");
        std::fs::remove_dir_all(root).unwrap();
        rt.update(move |s, _| {
            s.busy = false;
            s.health = reply.health;
        });
        rt.frame(0.);
        rt.frame(0.4);
        assert!(rt.state.health.is_some());
        assert!(rt.find("refresh-health").is_some());
        assert!(rt.find("restore").is_none());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "review-copy-0");
        assert!(matches!(
            rx.try_recv(),
            Ok(Job::Preview(campfire_core::recovery::Source::Copy(_)))
        ));
        rt.state.busy = false;
        press(&mut rt, Key::Escape);
        assert!(rt.find("restore").is_some());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn summary_exports_exact_group_and_cancel_is_inert() {
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "open-run");
        click(&mut rt, "share-run");
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "share-summary");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        click(&mut rt, "share-summary");
        rt.resolve_file_dialog(Some(std::env::temp_dir())).unwrap();
        rt.frame(0.1);
        assert!(
            matches!(rx.try_recv(),Ok(Job::Export(_,ids,campfire_core::share::Format::Summary)) if ids==["prior","new"])
        );
        rt.state.busy = false;
        rt.update(|_, tx| tx.scroll_into_view("private-archive"));
        rt.frame(0.1);
        click(&mut rt, "private-archive");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        click(&mut rt, "private-archive");
        rt.resolve_file_dialog(Some(std::env::temp_dir())).unwrap();
        rt.frame(0.1);
        assert!(
            matches!(rx.try_recv(),Ok(Job::Export(_,ids,campfire_core::share::Format::Archive)) if ids==["prior","new"])
        );
    }
    #[test]
    fn record_picker_targets_open_timeline() {
        let mut rt = fixture();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "open-run");
        click(&mut rt, "open-record");
        let path = std::path::PathBuf::from("example.run");
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        rt.frame(0.1);
        assert!(matches!(rx.try_recv(), Ok(Job::Record(id,p)) if id=="new" && p==path));
    }
    #[test]
    fn split_and_rejoin_preserves_archive_boundaries() {
        let mut rt = fixture();
        let root =
            std::env::temp_dir().join(format!("campfire-ui-collections-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book = rt.state.book.clone();
        store
            .organize(&["new".into()], Some("Replay"), Some(true))
            .unwrap();
        rt.state.book = store.book.clone();
        assert_eq!(rt.state.history().groups.len(), 3);
        assert!(rt.state.previous("new").is_none());
        rt.state.query = rune::TextEdit::new("is:bookmark");
        assert_eq!(rt.state.history().count, 1);
        store
            .organize(&["prior".into()], Some("Replay"), None)
            .unwrap();
        store
            .edit(&["prior".into()], None, Some(true), false)
            .unwrap();
        rt.state.book = store.book.clone();
        assert_eq!(rt.state.previous("new").unwrap().id, "prior");
        crate::journey::jump(&mut rt.state, "prior");
        assert!(rt.state.cleared);
        assert_eq!(rt.state.history().selected.unwrap().id, "prior");
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn curate_and_visit_run() {
        let mut rt = sized_fixture((840., 560.), false);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "open-run");
        assert!(rt.find("visit-prior").is_some());
        assert!(rt.find("visit-other").is_none());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "organize");
        click(&mut rt, "collection-name");
        press(&mut rt, Key::Text("Second try".into()));
        click(&mut rt, "assign-newer");
        assert!(matches!(rx.try_recv(),Ok(Job::Collect(ids,n)) if ids==["new"] && n=="Second try"));
        rt.state.busy = false;
        click(&mut rt, "organize");
        click(&mut rt, "visit-prior");
        assert_eq!(rt.state.selected, "prior");
        click(&mut rt, "bookmark");
        assert!(matches!(rx.try_recv(),Ok(Job::Bookmark(id,true)) if id=="prior"));
    }
    #[test]
    fn groups_shortcuts_and_comparison() {
        let mut rt = fixture();
        rt.frame(0.);
        assert_eq!(rt.state.history().groups.len(), 2);
        assert!(rt.find("other").is_none());
        assert_eq!(rt.state.previous("new").unwrap().id, "prior");
        assert!(rt.state.previous("other").is_none());
        click(&mut rt, "clear-visible");
        assert_eq!(rt.state.pending.as_ref().unwrap().ids, ["new", "prior"]);
        click(&mut rt, "cancel");
        click(&mut rt, "run-other");
        assert!(rt.find("other").is_some());
        click(&mut rt, "run-other");
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, "prior");
        press(&mut rt, Key::Up);
        assert_eq!(rt.state.selected, "new");
        press(&mut rt, Key::Command('n'));
        assert!(rt.find("note-editor").is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.state.note.is_none());
        press(&mut rt, Key::Command('f'));
        press(&mut rt, Key::Text("41".into()));
        assert_eq!(rt.state.query.text, "41");
        assert!(rt.find("other").is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.state.query.text.is_empty());
        rt.frame(0.5);
        let (x, y) = rt.find("new").unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.1);
        rt.resolve_popup(Some("compare")).unwrap();
        rt.frame(0.4);
        assert!(rt.find("comparison").is_some());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "end-compare");
        assert!(rt.state.baseline.is_none());
    }
    #[test]
    fn undo_recovers_every_archived_id() {
        let mut rt = fixture();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        rt.update(|s, tx| {
            toast::show(
                s,
                tx,
                Ok("2 checkpoints archived".into()),
                vec!["new".into(), "prior".into()],
            )
        });
        for _ in 0..30 {
            rt.frame(0.1);
        }
        click(&mut rt, "undo-archive");
        assert!(matches!(rx.try_recv(),Ok(Job::Recover(ids)) if ids==["new","prior"]));
    }
    #[test]
    #[ignore = "requires installed game"]
    fn filtered_last_row_matches_full_rows() {
        let game = crate::paths().unwrap().1;
        for (size, above) in [
            ((840., 560.), "card-EmptyMind+-0"),
            ((970., 760.), "card-EmptyMind+-0"),
            ((1100., 760.), "card-EmptyMind+-0"),
            ((1280., 760.), "card-EmptyMind+-0"),
            ((1360., 760.), "card-ForeignInfluence+-0"),
        ] {
            let mut rt = App::new(AppSpec::new("Campfire", size, State::default, view))
                .headless_runtime(size, Env::new(true, 1.));
            rt.state.names = crate::names::Names::load(&game);
            let cards: Vec<_> = [
                ("EmptyMind", 1),
                ("ForeignInfluence", 0),
                ("ForeignInfluence", 1),
                ("MentalFortress", 1),
                ("MentalFortress", 1),
                ("Adaptation", 1),
                ("Adaptation", 1),
                ("TalkToTheHand", 1),
                ("Tantrum", 1),
                ("Strike_P", 0),
            ]
            .into_iter()
            .map(|(id, upgrades)| json!({"id":id,"upgrades":upgrades}))
            .collect();
            rt.state.book.points.push(Point {
                id:"watcher".into(),name:"WATCHER.autosave".into(),date:0.,digest:String::new(),
                state:json!({"floor_num":34,"seed":1,"current_health":53,"max_health":72,"gold":371,"cards":cards,"relics":[]}),
            });
            rt.frame(0.);
            click(&mut rt, "deck-uncommon");
            rt.frame(0.5);
            let [x, _, width, _] = rt.presented(above).unwrap().0;
            let [last_x, _, last_width, _] = rt.presented("card-Tantrum+-0").unwrap().0;
            assert_eq!(last_width, width, "{size:?}");
            assert_eq!(last_x, x, "{size:?}");
            let jar = game.join("desktop-1.0.jar");
            rt.state.art.frames = crate::card_frame::Frames::load(&jar);
            for id in ["MentalFortress", "EmptyMind", "Tantrum"] {
                let path = rt.state.names.preview(id, 0).unwrap().path;
                rt.state
                    .art
                    .insert(path.clone(), crate::preview::load(&jar, &path).unwrap());
            }
            click(&mut rt, "deck-grid");
            assert!(rt.find("grid-Strike_P-0").is_none());
            assert!(rt.find("stack-MentalFortress+-0").is_some());
            assert!(rt.find("stack-EmptyMind+-0").is_none());
            let [first, _, w, h] = rt.presented("grid-EmptyMind+-0").unwrap().0;
            let [end, _, ew, eh] = rt.presented("grid-Tantrum+-0").unwrap().0;
            assert_eq!((w, h), (ew, eh));
            assert!(((end - first) / (w + 10.) - ((end - first) / (w + 10.)).round()).abs() < 0.01);
            for warning in rt.overflow_warnings() {
                panic!("{size:?} {}", warning.message)
            }
            click(&mut rt, "deck-list");
            assert!(rt.find(above).is_some());
            assert!(rt.find("card-Strike_P-0").is_none());
        }
    }
    #[test]
    #[ignore = "requires installed game"]
    fn filter_interactions() {
        let mut rt = fixture();
        let game = crate::paths().unwrap().1;
        rt.state.names = crate::names::Names::load(&game);
        for id in ["Anchor", "Ginger"] {
            let path = rt.state.names.relic_info[id].path.clone();
            rt.state.art.insert(
                path.clone(),
                crate::preview::load(&game.join("desktop-1.0.jar"), &path).unwrap(),
            );
        }
        rt.frame(0.);
        let basic = "card-Strike_R-0";
        let rare = "card-Bludgeon-0";
        let before = rt.presented(basic).unwrap().0;
        let (x, y) = rt.find("deck-rare").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.4);
        assert_eq!(rt.presented(basic).unwrap().0, before);
        assert!(rt.presented(basic).unwrap().1 < 0.7);
        assert_eq!(rt.presented(rare).unwrap().1, 1.);
        click(&mut rt, "deck-rare");
        assert!(rt.find(basic).is_none() && rt.find(rare).is_some());
        click(&mut rt, "deck-rare");
        assert!(rt.find(basic).is_some());
        click(&mut rt, "deck-upgraded");
        assert!(rt.find("card-Strike_R+-0").is_some() && rt.find(rare).is_none());
        click(&mut rt, "relics-rare");
        assert!(rt.find("relic-0-Anchor").is_none() && rt.find("relic-1-Ginger").is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.find("relic-0-Anchor").is_some() && rt.find(basic).is_some());
        click(&mut rt, "deck-rare");
        click(&mut rt, "prior");
        assert!(rt.find(basic).is_some());
        assert!(rt.overflow_warnings().is_empty());
    }
}
