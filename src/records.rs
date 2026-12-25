//! Read-only index. The original run histories are the durable source of truth.
//! Enumerate only known profile folders; never follow a substituted directory.
use crate::{
    Book, Hero, Point, State,
    record::{self, Record},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, SystemTime},
};

type Key = (String, i64);
type Targets = HashSet<Key>;
type Request = (u64, Option<PathBuf>, Targets);
pub type Index = HashMap<Key, Option<Arc<Value>>>;

pub fn request(tx: &mpsc::Sender<Request>, generation: u64, game: Option<&Path>, book: &Book) {
    let targets = book
        .points
        .iter()
        .filter_map(|p| {
            Hero::parse(&p.name)?;
            Some((p.name.clone(), p.state["seed"].as_i64()?))
        })
        .collect();
    let _ = tx.send((generation, game.map(Path::to_owned), targets));
}

pub fn watch(handle: rune::AppHandle<State>) -> mpsc::Sender<Request> {
    let (tx, rx) = mpsc::channel::<Request>();
    std::thread::spawn(move || {
        let mut cache = Cache::default();
        let mut current = (0, None, Targets::new());
        let mut tick = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(4)) {
                Ok(next) => {
                    let next = rx.try_iter().last().unwrap_or(next);
                    if current != next {
                        current = next;
                        tick = 0;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let (generation, game, targets) = &current;
            let generation = *generation;
            if let Some(game) = game
                && let Some(index) = cache.scan(game, targets, tick == 0)
            {
                handle.update(move |s, _| {
                    if s.art_generation == generation {
                        s.records = index;
                        s.refresh_record();
                    }
                });
            }
            tick = (tick + 1) % 15;
        }
    });
    tx
}

struct File {
    stamp: (SystemTime, u64),
    seed: Option<i64>,
    data: Option<Arc<Value>>,
}

#[derive(Default)]
struct Cache {
    dirs: HashMap<PathBuf, SystemTime>,
    files: HashMap<PathBuf, File>,
}

fn directory(path: &Path) -> Option<SystemTime> {
    let m = fs::symlink_metadata(path).ok()?;
    m.is_dir().then(|| m.modified().ok())?
}

impl Cache {
    fn scan(&mut self, game: &Path, targets: &Targets, refresh: bool) -> Option<Index> {
        let root = game.join("runs");
        let mut dirs = HashMap::new();
        if directory(&root).is_some() {
            for name in targets.iter().map(|(name, _)| name).collect::<HashSet<_>>() {
                let stem = name.strip_suffix(".autosave")?;
                let dir = root.join(stem);
                if !dirs.contains_key(&dir)
                    && let Some(stamp) = directory(&dir)
                {
                    dirs.insert(dir, stamp);
                }
            }
        }
        if !refresh && dirs == self.dirs {
            return None;
        }
        let mut next = HashMap::new();
        let mut index = Index::new();
        for dir in dirs.keys() {
            let name = format!("{}.autosave", dir.file_name()?.to_str()?);
            let Ok(files) = fs::read_dir(dir) else {
                continue;
            };
            for entry in files.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .is_none_or(|ext| !ext.eq_ignore_ascii_case("run"))
                {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !meta.is_file() || meta.len() > 2_000_000 {
                    continue;
                }
                let Ok(time) = meta.modified() else { continue };
                let stamp = (time, meta.len());
                let mut file = match self.files.remove(&path) {
                    Some(file)
                        if file.stamp == stamp
                            && (file.data.is_some()
                                || !file.seed.is_some_and(|seed| {
                                    targets.contains(&(name.clone(), seed))
                                })) =>
                    {
                        file
                    }
                    _ => {
                        let mut data = record::read(&path).ok();
                        let seed = data.as_ref().and_then(record::seed);
                        // Discard unrelated mod payloads, final decks and player IDs.
                        if let Some(fields) = data.as_mut().and_then(Value::as_object_mut) {
                            fields.retain(|field, _| {
                                PREFIXES.contains(&field.as_str())
                                    || matches!(
                                        field.as_str(),
                                        "seed_played"
                                            | "character_chosen"
                                            | "timestamp"
                                            | "playtime"
                                            | "ascension_level"
                                            | "floor_reached"
                                            | "victory"
                                            | "is_daily"
                                    )
                            });
                        }
                        File {
                            stamp,
                            seed,
                            data: data.map(Arc::new),
                        }
                    }
                };
                if let Some(seed) = file.seed
                    && targets.contains(&(name.clone(), seed))
                {
                    // Even two byte-identical files may represent an ambiguous import.
                    index
                        .entry((name.clone(), seed))
                        .and_modify(|v| *v = None)
                        .or_insert_with(|| file.data.clone());
                } else {
                    file.data = None;
                }
                next.insert(path, file);
            }
        }
        self.dirs = dirs;
        self.files = next;
        Some(index)
    }
}

const PREFIXES: [&str; 16] = [
    "path_per_floor",
    "path_taken",
    "current_hp_per_floor",
    "max_hp_per_floor",
    "gold_per_floor",
    "card_choices",
    "boss_relics",
    "relics_obtained",
    "campfire_choices",
    "event_choices",
    "items_purchased",
    "item_purchase_floors",
    "items_purged",
    "items_purged_floors",
    "damage_taken",
    "potions_obtained",
];

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        // Save & Continue can turn a whole number into a JSON float.
        (Value::Number(_), Value::Number(_)) => {
            a == b || record::whole_i64(a).is_some_and(|n| record::whole_i64(b) == Some(n))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(u, v)| json_eq(u, v))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, u)| y.get(k).is_some_and(|v| json_eq(u, v)))
        }
        _ => a == b,
    }
}

pub(crate) fn has_metrics(state: &Value) -> bool {
    state.as_object().is_some_and(|fields| {
        fields.iter().any(|(field, value)| {
            field
                .strip_prefix("metric_")
                .is_some_and(|k| PREFIXES.contains(&k))
                && !value.is_null()
                && value.as_array().is_none_or(|a| !a.is_empty())
        })
    })
}

pub(crate) fn metrics_prefix(a: &Value, b: &Value) -> bool {
    prefix(a, b, true)
}

fn prefix(a: &Value, b: &Value, other_save: bool) -> bool {
    PREFIXES.iter().all(|key| {
        let field = format!("metric_{key}");
        let Some(values) = a.get(&field).filter(|v| !v.is_null()) else {
            return true;
        };
        let Some(values) = values.as_array() else {
            return false;
        };
        values.is_empty()
            || b[if other_save { field.as_str() } else { *key }]
                .as_array()
                .is_some_and(|v| {
                    v.len() >= values.len() && values.iter().zip(v).all(|(x, y)| json_eq(x, y))
                })
    })
}

fn evidence(p: &Point) -> bool {
    let a = &p.state;
    [
        "metric_path_per_floor",
        "metric_gold_per_floor",
        "metric_current_hp_per_floor",
    ]
    .iter()
    .all(|&k| {
        a[k].as_array().is_some_and(|v| {
            v.len() >= 2
                && v.iter().take(2).all(|x| {
                    if k == "metric_path_per_floor" {
                        x.is_string()
                    } else {
                        record::whole_i64(x).is_some()
                    }
                })
        })
    }) && [
        "metric_card_choices",
        "metric_event_choices",
        "metric_campfire_choices",
    ]
    .iter()
    .any(|&k| a[k].as_array().is_some_and(|v| !v.is_empty()))
}

#[cfg(test)]
fn matching(index: &Index, book: &Book, p: &Point) -> Option<Record> {
    matching_group(index, book, &[p])
}

pub fn matching_group(index: &Index, book: &Book, points: &[&Point]) -> Option<Record> {
    let p = *points.last()?;
    let a = &p.state;
    let seed = a["seed"].as_i64()?;
    let v = index.get(&(p.name.clone(), seed))?.as_ref()?;
    let end = v["timestamp"].as_i64()?;
    let duration = v["playtime"].as_i64()?;
    let last_floor = record::floor_num(&v["floor_reached"])?;
    let ascension = v["ascension_level"].as_i64()?;
    if v["is_daily"] != false {
        return None;
    }
    // One capture must provide enough evidence. Every capture, even a sparse
    // one, must fit the completed run's floor, settings and remaining time.
    let compatible = |q: &Point| -> Option<i64> {
        let state = &q.state;
        let saved = state["save_date"].as_i64()? / 1000;
        let elapsed = state["metric_playtime"].as_i64()?;
        if state["is_daily"] != false
            || state["daily_date"].as_i64().unwrap_or(0) != 0
            || state["ascension_level"].as_i64()? != ascension
            || record::floor_num(&state["floor_num"])? > last_floor
            || !(1..=end).contains(&saved)
            || !(0..=duration).contains(&elapsed)
            || end - saved < (duration - elapsed).saturating_sub(2)
            || !prefix(state, v, false)
        {
            return None;
        }
        Some((end - saved) - (duration - elapsed))
    };
    let mut witness = false;
    for q in points {
        if !q.same_settings(p) {
            return None;
        }
        let idle = compatible(q)?;
        witness |= idle <= 300 && evidence(q);
    }
    if !witness {
        return None;
    }
    // A restore, conflicting observations, or a later retry under this seed
    // invalidates the group as a source of automatic completion evidence.
    let mut newer = None;
    for q in book
        .points
        .iter()
        .filter(|q| q.name == p.name && q.state["seed"].as_i64() == Some(seed))
    {
        let playtime = q.state["metric_playtime"].as_i64()?;
        if !book.attempts(q).is_empty()
            || newer.is_some_and(|n| playtime > n)
            || compatible(q).is_none()
        {
            return None;
        }
        newer = Some(playtime);
    }
    let source = "Matched profile, time, and recorded history. Verify the attempt before relying on the result.";
    Record::completed(v, p, source.into()).ok()
}

// A comparison of observed decisions, never a parent/child link. Require a
// single restore, matching history through its root and the same first offer
// after that root, with different picks on opposite sides of the restore.
pub fn alternate(book: &Book, p: &Point) -> Option<u64> {
    let group = || book.points.iter().filter(|q| q.same_settings(p));
    let mut loads = group().flat_map(|q| book.attempts(q).iter().map(move |a| (q, a)));
    let (root, load) = loads.next()?;
    let stamp = |q: &Point| q.when().replace("  ", " ");
    let when = load.started.as_str();
    if loads.next().is_some()
        || !evidence(root)
        || !fresh(root)
        || when.len() != 23
        || !when.ends_with(" UTC")
        || stamp(root).as_str() >= when
        || stamp(p).as_str() <= when
        || !prefix(&root.state, &p.state, true)
        || !fresh(p)
    {
        return None;
    }
    let n = root.state["metric_card_choices"].as_array()?.len();
    let choice = |q: &Point| -> Option<(u64, String, Vec<String>)> {
        let c = q.state["metric_card_choices"].get(n)?;
        let pick = c["picked"].as_str()?.to_owned();
        let mut offers = c["not_picked"]
            .as_array()?
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        if pick != "SKIP" {
            offers.push(pick.clone());
        }
        offers.sort();
        Some((record::floor_num(&c["floor"])?, pick, offers))
    };
    let (at, pick, offers) = choice(p)?;
    if offers.is_empty()
        || at < record::floor_num(&root.state["floor_num"])?
        || at > record::floor_num(&p.state["floor_num"])?
    {
        return None;
    }
    let mut before = None;
    for q in group().filter(|q| q.date > root.date && q.date <= p.date) {
        if !prefix(&root.state, &q.state, true)
            || !fresh(q)
            || q.state["metric_card_choices"].as_array()?.len() < n
        {
            return None;
        }
        if q.state["metric_card_choices"].get(n).is_some() {
            let (floor, other, set) = choice(q)?;
            if at != floor || offers != set {
                return None;
            }
            match stamp(q).as_str().cmp(when) {
                std::cmp::Ordering::Less if before.as_ref().is_none_or(|v| v == &other) => {
                    before = Some(other)
                }
                std::cmp::Ordering::Greater if other == pick => {}
                _ => return None,
            }
        }
    }
    (before? != pick).then_some(at)
}

fn fresh(p: &Point) -> bool {
    p.state["save_date"]
        .as_i64()
        .is_some_and(|ms| (ms as f64 / 1000. - 978307200. - p.date).abs() < 2.)
}

impl State {
    pub fn refresh_record(&mut self) {
        if let Some(page) = self.journey.take() {
            let mut page = page;
            page.refresh(self);
            self.journey = Some(page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (Point, Value) {
        let p = Point {
            id: "root".into(),
            name: "1_THE_SILENT.autosave".into(),
            date: 100.,
            digest: String::new(),
            state: json!({"seed":-9007199254740993i64,"ascension_level":4,"floor_num":3,"is_daily":false,
                "save_date":978307300000i64,"metric_playtime":100,"metric_path_per_floor":["M","M"],
                "metric_current_hp_per_floor":[70,67],"metric_gold_per_floor":[110,124],
                "metric_card_choices":[{"floor":1,"picked":"SKIP","not_picked":["Slice"]}]}),
        };
        let mut v = json!({"seed_played":"-9007199254740993","character_chosen":"THE_SILENT","ascension_level":4,
            "timestamp":978307400,"playtime":200,"floor_reached":5,"is_daily":false,"victory":false});
        for (k, x) in p.state.as_object().unwrap() {
            if let Some(field) = k.strip_prefix("metric_")
                && x.is_array()
            {
                v[field] = x.clone();
            }
        }
        (p, v)
    }
    #[test]
    fn discovery_restarts_and_invalidates_without_crossing_profiles() {
        let root = std::env::temp_dir().join(format!("campfire-watch-{}", std::process::id()));
        let dir = root.join("runs/1_THE_SILENT");
        fs::create_dir_all(&dir).unwrap();
        let (p, v) = fixture();
        let key = (p.name.clone(), record::seed(&v).unwrap());
        let targets = HashSet::from([key.clone()]);
        let mut book = Book::default();
        book.points.push(p.clone());
        let file = dir.join("history.run");
        let mut cache = Cache::default();
        fs::create_dir_all(root.join("runs/THE_SILENT")).unwrap();
        fs::write(root.join("runs/THE_SILENT/wrong.run"), v.to_string()).unwrap();
        fs::write(&file, "{").unwrap();
        assert!(cache.scan(&root, &targets, true).unwrap().is_empty());
        assert!(cache.scan(&root, &targets, false).is_none());
        fs::write(&file, v.to_string()).unwrap();
        let index = cache.scan(&root, &targets, true).unwrap();
        assert!(matching(&index, &book, &p).is_some());
        let again = cache.scan(&root, &targets, true).unwrap();
        assert!(Arc::ptr_eq(
            index[&key].as_ref().unwrap(),
            again[&key].as_ref().unwrap()
        ));
        assert!(
            matching(
                &Cache::default().scan(&root, &targets, true).unwrap(),
                &book,
                &p
            )
            .is_some()
        );
        fs::write(dir.join("retry.run"), v.to_string()).unwrap();
        assert!(matching(&cache.scan(&root, &targets, true).unwrap(), &book, &p).is_none());
        fs::remove_file(&file).unwrap();
        fs::remove_file(dir.join("retry.run")).unwrap();
        assert!(cache.scan(&root, &targets, true).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn settings_alone_and_conflicting_histories_do_not_match() {
        let (p, v) = fixture();
        let key = (p.name.clone(), record::seed(&v).unwrap());
        let index = HashMap::from([(key, Some(Arc::new(v)))]);
        let mut book = Book::default();
        for (field, value) in [
            ("metric_card_choices", json!([])),
            ("metric_gold_per_floor", json!([110, 123])),
            ("is_daily", json!(true)),
            ("save_date", json!(978300000000i64)),
            ("ascension_level", json!(5)),
        ] {
            let mut q = p.clone();
            q.state[field] = value;
            assert!(matching(&index, &book, &q).is_none(), "{field}");
        }
        let mut retry = p.clone();
        retry.state["metric_current_hp_per_floor"] = json!([70, 60]);
        book.points.push(retry);
        assert!(matching(&index, &book, &p).is_none());
    }
    #[test]
    fn matching_rejects_conflicting_captures_even_when_an_earlier_one_matches() {
        let (p, v) = fixture();
        let key = (p.name.clone(), record::seed(&v).unwrap());
        let index = HashMap::from([(key, Some(Arc::new(v)))]);
        for (field, value) in [
            ("floor_num", json!(6)),
            ("is_daily", json!(true)),
            ("save_date", json!(978307390000i64)),
        ] {
            let mut later = p.clone();
            later.id = "later".into();
            later.date += 10.;
            later.state["save_date"] = json!(978307310000i64);
            later.state["metric_playtime"] = json!(110);
            later.state[field] = value;
            let mut book = Book::default();
            book.points = vec![later.clone(), p.clone()];
            assert!(
                matching_group(&index, &book, &[&p, &later]).is_none(),
                "{field}"
            );
        }
    }

    #[test]
    fn matching_uses_the_same_optional_arrays_and_whole_stats_as_the_parser() {
        let (mut p, v) = fixture();
        let key = (p.name.clone(), record::seed(&v).unwrap());
        let index = HashMap::from([(key, Some(Arc::new(v)))]);
        p.state["metric_potions_obtained"] = Value::Null;
        p.state["metric_current_hp_per_floor"] = json!([70.0, 67.0]);
        let mut book = Book::default();
        book.points.push(p.clone());
        assert!(matching(&index, &book, &p).is_some());
        assert!(metrics_prefix(&p.state, &p.state));
        p.state["metric_potions_obtained"] = json!("invalid");
        assert!(matching(&index, &book, &p).is_none());
    }

    #[test]
    fn alternate_pick_requires_a_known_restore_and_identical_offer() {
        let root = std::env::temp_dir().join(format!("campfire-alternate-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("labels.json"),
            r#"{"root":{"attempts":[{"started":"2001-01-01 00:02:30 UTC","visits":[]}]}}"#,
        )
        .unwrap();
        let mut store = campfire_core::Store::open(root.clone(), None).unwrap();
        let (start, _) = fixture();
        let visit = |date: i64, pick: &str, other: &str| {
            let mut p = start.clone();
            p.id = date.to_string();
            p.date = date as f64;
            p.state["save_date"] = json!((978307200 + date) * 1000);
            p.state["metric_card_choices"]
                .as_array_mut()
                .unwrap()
                .push(json!({"floor":3,"picked":pick,"not_picked":[other]}));
            p
        };
        let before = visit(120, "Slice", "Dodge");
        let after = visit(180, "Dodge", "Slice");
        store.book.points = vec![after.clone(), before, start];
        assert_eq!(alternate(&store.book, &after), Some(3));
        store.book.points[1].state["metric_card_choices"][1]["not_picked"] = json!(["Other"]);
        assert_eq!(alternate(&store.book, &after), None);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn matching_and_alternate_survive_gson_float_round_trip() {
        let (mut p, mut v) = fixture();
        p.state["metric_damage_taken"] =
            json!([{"floor": 1, "enemies": "Jaw Worm", "damage": 6, "turns": 3}]);
        v["card_choices"] = json!([{"floor": 1.0, "picked": "SKIP", "not_picked": ["Slice"]}]);
        v["damage_taken"] =
            json!([{"floor": 1.0, "enemies": "Jaw Worm", "damage": 6.0, "turns": 3.0}]);
        let key = (p.name.clone(), record::seed(&v).unwrap());
        let index = HashMap::from([(key.clone(), Some(Arc::new(v.clone())))]);
        let mut book = Book::default();
        book.points.push(p.clone());
        assert!(matching(&index, &book, &p).is_some());

        // Different or fractional numbers must still fail prefix matching.
        let mut wrong = v.clone();
        wrong["damage_taken"][0]["damage"] = json!(6.5);
        let wrong_index = HashMap::from([(key, Some(Arc::new(wrong)))]);
        assert!(matching(&wrong_index, &book, &p).is_none());

        // Alternate pick across a restore survives Gson float round-trip in the post-restore save.
        let root = std::env::temp_dir().join(format!("campfire-alt-float-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("labels.json"),
            r#"{"root":{"attempts":[{"started":"2001-01-01 00:02:30 UTC","visits":[]}]}}"#,
        )
        .unwrap();
        let mut store = campfire_core::Store::open(root.clone(), None).unwrap();
        let mut before = p.clone();
        before.id = "120".into();
        before.date = 120.;
        before.state["save_date"] = json!((978307200i64 + 120) * 1000);
        before.state["metric_card_choices"]
            .as_array_mut()
            .unwrap()
            .push(json!({"floor": 3, "picked": "Slice", "not_picked": ["Dodge"]}));

        let mut after = p.clone();
        after.id = "180".into();
        after.date = 180.;
        after.state["save_date"] = json!((978307200i64 + 180) * 1000);
        after.state["metric_damage_taken"] =
            json!([{"floor": 1.0, "enemies": "Jaw Worm", "damage": 6.0, "turns": 3.0}]);
        after.state["metric_card_choices"] = json!([
            {"floor": 1.0, "picked": "SKIP", "not_picked": ["Slice"]},
            {"floor": 3.0, "picked": "Dodge", "not_picked": ["Slice"]}
        ]);

        store.book.points = vec![after.clone(), before, p];
        assert_eq!(alternate(&store.book, &after), Some(3));
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn matching_group_matches_even_when_anchored_on_early_checkpoint() {
        let (mid, v) = fixture();
        let mut early = mid.clone();
        early.id = "early".into();
        early.date = 50.;
        early.state["floor_num"] = json!(1);
        early.state["save_date"] = json!(978307250000i64);
        early.state["metric_playtime"] = json!(50);
        early.state["metric_path_per_floor"] = json!([]);
        early.state["metric_current_hp_per_floor"] = json!([]);
        early.state["metric_gold_per_floor"] = json!([]);
        early.state["metric_card_choices"] = json!([]);

        let key = (mid.name.clone(), record::seed(&v).unwrap());
        let index = HashMap::from([(key, Some(Arc::new(v)))]);
        let mut book = Book::default();
        book.points = vec![mid.clone(), early.clone()];

        // Single-point matching on the early floor lacks evidence, while group matching succeeds safely.
        assert!(matching(&index, &book, &early).is_none());
        let matched = matching_group(&index, &book, &[&early, &mid])
            .expect("group with later compatible evidence should match");
        assert_eq!(matched.floor_reached, Some(5));

        // Conflicting early metric still suppresses group matching.
        book.points[1].state["metric_gold_per_floor"] = json!([999]);
        let bad_early = book.points[1].clone();
        assert!(matching_group(&index, &book, &[&bad_early, &mid]).is_none());
    }
}
