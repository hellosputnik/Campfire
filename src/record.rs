//! Observations only. A checkpoint's metrics describe that snapshot, never
//! every capture grouped under the same seed.
use crate::{Hero, Point};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{collections::BTreeMap, fs, io::Read, path::Path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub picked: Option<String>,
    pub others: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloorOutcome {
    Encounter(String),
    Event {
        name: String,
        choice: Option<String>,
    },
    Campfire {
        action: String,
        data: Option<String>,
    },
    CardReward(Offer),
    Relic(String),
    Potion(String),
    Purchased(String),
    Removed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomStep {
    pub mystery: bool,
    pub room: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FloorData {
    pub route: Option<RoomStep>,
    pub hp: Option<i64>,
    pub max_hp: Option<i64>,
    pub gold: Option<i64>,
    pub outcomes: Vec<FloorOutcome>,
}

impl FloorData {
    pub fn has_visible_content(&self) -> bool {
        self.route.is_some() || !self.outcomes.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub source: String,
    pub outcome_label: Option<String>,
    pub floor_reached: Option<u64>,
    pub floors: BTreeMap<u64, FloorData>,
    pub pending_mystery_floor: Option<u64>,
    pub boss_relics: Vec<Offer>,
}

pub fn read(path: &Path) -> Result<Value> {
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("run"))
            && fs::symlink_metadata(path)?.is_file(),
        "Choose a regular .run file"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(2_000_001)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 2_000_000, "Run file exceeds 2 MB");
    serde_json::from_slice(&bytes).context("Invalid run history JSON")
}

pub fn seed(v: &Value) -> Option<i64> {
    v["seed_played"]
        .as_i64()
        .or_else(|| v["seed_played"].as_str()?.parse().ok())
}

fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 256 && !s.contains(char::is_control))
        .context("Invalid recorded text")
}

fn optional_text(v: Option<&Value>) -> Result<Option<String>> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(value) if value.as_str().is_some_and(|s| s.trim().is_empty()) => Ok(None),
        Some(value) => Ok(Some(text(value)?.to_owned())),
    }
}

pub(crate) fn floor_num(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| {
            let f = v.as_f64()?;
            (f.is_finite() && (0.0..=2000.0).contains(&f) && f.fract() == 0.0).then_some(f as u64)
        })
        .filter(|n| *n <= 2000)
}

fn floor(v: &Value) -> Result<u64> {
    floor_num(v).context("Invalid recorded floor")
}

pub(crate) fn whole_i64(v: &Value) -> Option<i64> {
    const EXACT_INT_MAX: i64 = 1i64 << 53;
    if let Some(n) = v.as_i64() {
        return (-EXACT_INT_MAX..=EXACT_INT_MAX).contains(&n).then_some(n);
    }
    let f = v.as_f64()?;
    (f.is_finite()
        && f.fract() == 0.0
        && f >= -(EXACT_INT_MAX as f64)
        && f <= (EXACT_INT_MAX as f64))
        .then_some(f as i64)
}

fn optional_stat(v: &Value) -> Result<Option<i64>> {
    if v.is_null() {
        Ok(None)
    } else {
        whole_i64(v)
            .map(Some)
            .context("Invalid recorded floor stat")
    }
}

fn map_room_code(code: &str) -> &str {
    match code {
        "M" => "Combat",
        "E" => "Elite",
        "R" => "Campfire",
        "T" => "Treasure",
        "$" => "Shop",
        "B" => "Boss",
        "?" => "Mystery",
        other => other,
    }
}

struct Metrics<'a>(&'a Value, bool);
impl<'a> Metrics<'a> {
    fn array(&self, key: &str) -> Result<&'a [Value]> {
        let field = if self.1 {
            format!("metric_{key}")
        } else {
            key.to_owned()
        };
        match self.0.get(&field) {
            None | Some(Value::Null) => Ok(&[]),
            Some(v) => v
                .as_array()
                .filter(|a| a.len() <= 2000)
                .map(Vec::as_slice)
                .with_context(|| format!("Invalid {field}")),
        }
    }

    fn route(&self, floors: &mut BTreeMap<u64, FloorData>) -> Result<Option<u64>> {
        let rooms = self.array("path_per_floor")?;
        let map = self.array("path_taken")?;
        // Boss treasure / missing floors have no corresponding map step.
        // Only pair the sequences when every ordinary step agrees.
        let mut steps = map.iter();
        let aligned = rooms.iter().filter(|r| !r.is_null()).all(|r| {
            steps
                .next()
                .is_some_and(|m| m == r || m == "?" || (m == "BOSS" && r == "B"))
        }) && (steps.len() == 0 || self.1 && steps.len() == 1);
        let mut steps = map.iter();
        for (index, r) in rooms.iter().enumerate() {
            if r.is_null() {
                continue;
            }
            let step = steps.next();
            let raw = text(r)?;
            let room = map_room_code(raw).to_owned();
            let mystery = aligned && step.is_some_and(|m| m == "?") && raw != "?";
            floors.entry((index + 1) as u64).or_default().route = Some(RoomStep { mystery, room });
        }
        let pending_mystery = if aligned && self.1 && steps.next().is_some_and(|m| m == "?") {
            Some((rooms.len() + 1) as u64)
        } else {
            None
        };
        Ok(pending_mystery)
    }

    fn stats(&self, floors: &mut BTreeMap<u64, FloorData>) -> Result<()> {
        for (key, kind) in [
            ("current_hp_per_floor", 0u8),
            ("max_hp_per_floor", 1u8),
            ("gold_per_floor", 2u8),
        ] {
            for (index, value) in self.array(key)?.iter().enumerate() {
                if let Some(stat) = optional_stat(value)? {
                    let entry = floors.entry((index + 1) as u64).or_default();
                    match kind {
                        0 => entry.hp = Some(stat),
                        1 => entry.max_hp = Some(stat),
                        _ => entry.gold = Some(stat),
                    }
                }
            }
        }
        Ok(())
    }
}

impl Record {
    pub fn load(path: &Path, p: &Point) -> Result<Self> {
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "run history".into());
        Self::completed(&read(path)?, p, filename)
    }

    pub fn completed(v: &Value, p: &Point, source: String) -> Result<Self> {
        Hero::parse(&p.name).context("Unknown character")?;
        let hero = p
            .name
            .trim_end_matches(".autosave")
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .trim_start_matches('_');
        ensure!(
            v["character_chosen"] == hero
                && seed(v).context("Missing signed run seed")?
                    == p.state["seed"].as_i64().context("Missing save seed")?
                && v["ascension_level"].as_i64()
                    == Some(p.state["ascension_level"].as_i64().unwrap_or(0)),
            "This file has a different character, seed or ascension."
        );
        let end = floor(&v["floor_reached"])?;
        let outcome = match v["victory"].as_bool() {
            Some(true) => "Victory",
            Some(false) => "No victory",
            None => "Result unavailable",
        };
        Self::parse(
            Metrics(v, false),
            source,
            Some(outcome.to_owned()),
            Some(end),
        )
    }

    pub fn active(p: &Point) -> Option<Self> {
        let record = Self::parse(
            Metrics(&p.state, true),
            "Checkpoint autosave metrics".into(),
            None,
            floor_num(&p.state["floor_num"]),
        )
        .ok()?;
        record.has_content().then_some(record)
    }

    fn parse(
        m: Metrics,
        source: String,
        outcome_label: Option<String>,
        floor_reached: Option<u64>,
    ) -> Result<Self> {
        let mut floors = BTreeMap::<u64, FloorData>::new();
        let pending_mystery_floor = m.route(&mut floors)?;
        m.stats(&mut floors)?;

        let mut decision_count = 0usize;
        let mut push_outcome = |at: u64, outcome: FloorOutcome| -> Result<()> {
            decision_count += 1;
            ensure!(decision_count <= 2000, "Too many recorded decisions");
            floors.entry(at).or_default().outcomes.push(outcome);
            Ok(())
        };

        for e in m.array("damage_taken")? {
            let at = floor(&e["floor"])?;
            push_outcome(at, FloorOutcome::Encounter(text(&e["enemies"])?.to_owned()))?;
        }
        for e in m.array("event_choices")? {
            let at = floor(&e["floor"])?;
            let name = text(&e["event_name"])?.to_owned();
            let choice = optional_text(e.get("player_choice"))?;
            push_outcome(at, FloorOutcome::Event { name, choice })?;
        }
        for e in m.array("campfire_choices")? {
            let at = floor(&e["floor"])?;
            let action = text(&e["key"])?.to_owned();
            let data = optional_text(e.get("data"))?;
            push_outcome(at, FloorOutcome::Campfire { action, data })?;
        }
        for e in m.array("card_choices")? {
            let at = floor(&e["floor"])?;
            let picked_raw = text(&e["picked"])?;
            let picked = (picked_raw != "SKIP").then(|| picked_raw.to_owned());
            let offers = e["not_picked"]
                .as_array()
                .filter(|a| a.len() <= 100)
                .context("Invalid recorded alternatives")?;
            let others = offers
                .iter()
                .map(|v| text(v).map(str::to_owned))
                .collect::<Result<Vec<_>>>()?;
            push_outcome(at, FloorOutcome::CardReward(Offer { picked, others }))?;
        }
        for e in m.array("relics_obtained")? {
            let at = floor(&e["floor"])?;
            push_outcome(at, FloorOutcome::Relic(text(&e["key"])?.to_owned()))?;
        }
        for e in m.array("potions_obtained")? {
            let at = floor(&e["floor"])?;
            push_outcome(at, FloorOutcome::Potion(text(&e["key"])?.to_owned()))?;
        }
        for (items, item_floors, is_purge) in [
            ("items_purchased", "item_purchase_floors", false),
            ("items_purged", "items_purged_floors", true),
        ] {
            let (ids, places) = (m.array(items)?, m.array(item_floors)?);
            ensure!(ids.len() == places.len(), "Unpaired shop history");
            for (id, at) in ids.iter().zip(places) {
                let item = text(id)?.to_owned();
                push_outcome(
                    floor(at)?,
                    if is_purge {
                        FloorOutcome::Removed(item)
                    } else {
                        FloorOutcome::Purchased(item)
                    },
                )?;
            }
        }

        let mut boss_relics = Vec::new();
        for e in m.array("boss_relics")? {
            // Slay the Spire omits `picked` when a boss relic offer is skipped.
            let picked = if e.get("picked").is_none_or(Value::is_null) {
                None
            } else {
                let raw = text(&e["picked"])?;
                (raw != "SKIP").then(|| raw.to_owned())
            };
            let offers = e["not_picked"]
                .as_array()
                .filter(|a| a.len() <= 100)
                .context("Invalid recorded alternatives")?;
            let others = offers
                .iter()
                .map(|v| text(v).map(str::to_owned))
                .collect::<Result<Vec<_>>>()?;
            decision_count += 1;
            ensure!(decision_count <= 2000, "Too many recorded decisions");
            boss_relics.push(Offer { picked, others });
        }

        Ok(Self {
            source,
            outcome_label,
            floor_reached,
            floors,
            pending_mystery_floor,
            boss_relics,
        })
    }

    pub fn has_content(&self) -> bool {
        self.floors.values().any(FloorData::has_visible_content) || !self.boss_relics.is_empty()
    }

    pub fn informativeness(&self) -> (usize, usize, usize) {
        let mut outcomes = self.boss_relics.len();
        let mut routes = 0usize;
        let mut stats = 0usize;
        for data in self.floors.values() {
            outcomes += data.outcomes.len();
            if data.route.is_some() {
                routes += 1;
            }
            if data.hp.is_some() || data.gold.is_some() {
                stats += 1;
            }
        }
        (outcomes, routes, stats)
    }

    pub fn max_visible_floor(&self) -> Option<u64> {
        self.floors
            .iter()
            .rev()
            .find_map(|(&floor, data)| data.has_visible_content().then_some(floor))
    }

    pub fn floor_hp_delta(&self, floor: u64) -> Option<i64> {
        if floor < 2 {
            return None;
        }
        let curr = self.floors.get(&floor)?.hp?;
        let prev = self.floors.get(&(floor - 1))?.hp?;
        curr.checked_sub(prev)
    }

    pub fn floor_gold_delta(&self, floor: u64) -> Option<i64> {
        if floor < 2 {
            return None;
        }
        let curr = self.floors.get(&floor)?.gold?;
        let prev = self.floors.get(&(floor - 1))?.gold?;
        curr.checked_sub(prev)
    }

    pub fn floor_room_title(&self, floor: u64, capture_room: Option<&str>) -> String {
        let data = self.floors.get(&floor);
        let has_event = data.is_some_and(|d| {
            d.outcomes
                .iter()
                .any(|o| matches!(o, FloorOutcome::Event { .. }))
        });
        if let Some(step) = data.and_then(|d| d.route.as_ref()) {
            if step.mystery {
                return format!("Mystery → {}", step.room);
            }
            if step.room == "Mystery" {
                if has_event || capture_room == Some("Event") {
                    return "Mystery → Event".into();
                }
                if let Some(room) = capture_room.filter(|r| !matches!(*r, "Room" | "Mystery")) {
                    return format!("Mystery → {room}");
                }
                return "Mystery".into();
            }
            return step.room.clone();
        }
        if let Some(room) = capture_room {
            if self.pending_mystery_floor == Some(floor)
                && !matches!(
                    room,
                    "Room" | "Mystery" | "Neow" | "Boss treasure" | "Victory"
                )
            {
                return format!("Mystery → {room}");
            }
            return room.to_owned();
        }
        "Unlisted room".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn captures_and_histories_share_only_metric_fields() {
        let mut p = Point {
            id: "one".into(),
            name: "1_DEFECT.autosave".into(),
            digest: String::new(),
            date: 0.,
            state: json!({"seed":-9007199254740993i64,"floor_num":4,"ascension_level":8,"boss_relics":["pool only"]}),
        };
        assert!(Record::active(&p).is_none());
        let mut v = json!({
            "seed_played": "-9007199254740993",
            "character_chosen": "DEFECT",
            "ascension_level": 8,
            "floor_reached": 4,
            "path_per_floor": ["M", null, "T", "?"],
            "path_taken": ["M", "?", "?"],
            "current_hp_per_floor": [70, 70, 70, 62],
            "gold_per_floor": [114, 114, 140, 140],
            "card_choices": [{"floor": 1, "picked": "SKIP", "not_picked": ["Zap", "Claw"]}],
            "event_choices": [{"floor": 4, "event_name": "Library", "player_choice": "Read"}],
            "relics_obtained": [{"floor": 3, "key": "Anchor"}],
            "campfire_choices": [{"floor": 2, "key": "SMITH", "data": "Zap"}],
            "items_purchased": ["Skim"],
            "item_purchase_floors": [3],
            "items_purged": ["Strike_B"],
            "items_purged_floors": [3],
            "boss_relics": [{"picked": "Astrolabe", "not_picked": ["Tiny House"]}]
        });
        for (k, value) in v.as_object().unwrap() {
            p.state[format!("metric_{k}")] = value.clone();
        }
        let a = Record::active(&p).unwrap();
        let parse = |v: &Value| Record::completed(v, &p, String::new());
        let c = parse(&v).unwrap();
        assert_eq!(a.floors, c.floors);
        assert_eq!(a.boss_relics, c.boss_relics);
        assert_eq!(a.floor_room_title(1, None), "Combat");
        assert_eq!(a.floor_room_title(2, None), "Unlisted room");
        assert_eq!(a.floor_room_title(3, None), "Mystery → Treasure");
        assert_eq!(a.floor_room_title(4, None), "Mystery → Event");
        assert_eq!(a.floor_hp_delta(1), None);
        assert_eq!(a.floor_hp_delta(4), Some(-8));
        assert_eq!(a.floor_gold_delta(3), Some(26));
        assert_eq!(
            a.floors[&1].outcomes,
            vec![FloorOutcome::CardReward(Offer {
                picked: None,
                others: vec!["Zap".into(), "Claw".into()],
            })]
        );
        assert_eq!(
            a.floors[&3].outcomes,
            vec![
                FloorOutcome::Relic("Anchor".into()),
                FloorOutcome::Purchased("Skim".into()),
                FloorOutcome::Removed("Strike_B".into()),
            ]
        );
        assert_eq!(
            a.boss_relics,
            vec![Offer {
                picked: Some("Astrolabe".into()),
                others: vec!["Tiny House".into()],
            }]
        );
        v["seed_played"] = json!("-9007199254740992");
        assert!(parse(&v).is_err());
        v["seed_played"] = p.state["seed"].clone();
        v["card_choices"][0]["not_picked"] = Value::Null;
        assert!(parse(&v).is_err());
    }

    #[test]
    fn parses_gson_float_floors_skipped_boss_relics_and_empty_optional_fields() {
        let mut p = Point {
            id: "continued".into(),
            name: "1_DEFECT.autosave".into(),
            digest: String::new(),
            date: 0.,
            state: json!({
                "seed": 42,
                "floor_num": 17,
                "ascension_level": 10,
                "metric_path_per_floor": ["M", "?", "R", "$", "B", null],
                "metric_path_taken": ["M", "?", "R", "$", "BOSS"],
                "metric_current_hp_per_floor": [64.0, 70.0, 70.0, 70.0, 52.0],
                "metric_gold_per_floor": [115.0, 115.0, 115.0, 40.0, 140.0],
                "metric_card_choices": [
                    {"floor": 1.0, "picked": "Zap", "not_picked": ["Claw"]},
                    {"floor": 1.0, "picked": "SKIP", "not_picked": ["Leap", "Streamline"]}
                ],
                "metric_boss_relics": [
                    {"not_picked": ["Black Star", "Snecko Eye", "Astrolabe"]},
                    {"picked": null, "not_picked": ["Tiny House", "Empty Cage"]}
                ],
                "metric_relics_obtained": [{"floor": 9.0, "key": "Anchor"}],
                "metric_potions_obtained": [{"floor": 1.0, "key": "Fire Potion"}],
                "metric_campfire_choices": [{"floor": 3.0, "key": "REST", "data": "   "}],
                "metric_event_choices": [{"floor": 2.0, "event_name": "Big Fish", "player_choice": ""}],
                "metric_damage_taken": [{"floor": 1.0, "enemies": "Jaw Worm", "damage": 6.0, "turns": 3.0}],
                "metric_items_purchased": ["Skim"],
                "metric_item_purchase_floors": [4.0],
                "metric_items_purged": null,
                "metric_items_purged_floors": null
            }),
        };
        let active = Record::active(&p)
            .expect("active record should parse Gson floats and skipped boss relics");
        assert_eq!(active.floor_hp_delta(2), Some(6));
        assert_eq!(active.floor_gold_delta(4), Some(-75));
        assert_eq!(active.floor_hp_delta(5), Some(-18));
        assert_eq!(
            active.floors[&1].outcomes,
            vec![
                FloorOutcome::Encounter("Jaw Worm".into()),
                FloorOutcome::CardReward(Offer {
                    picked: Some("Zap".into()),
                    others: vec!["Claw".into()],
                }),
                FloorOutcome::CardReward(Offer {
                    picked: None,
                    others: vec!["Leap".into(), "Streamline".into()],
                }),
                FloorOutcome::Potion("Fire Potion".into()),
            ]
        );
        assert_eq!(
            active.floors[&2].outcomes,
            vec![FloorOutcome::Event {
                name: "Big Fish".into(),
                choice: None,
            }]
        );
        assert_eq!(
            active.floors[&3].outcomes,
            vec![FloorOutcome::Campfire {
                action: "REST".into(),
                data: None,
            }]
        );
        assert_eq!(
            active.floors[&4].outcomes,
            vec![FloorOutcome::Purchased("Skim".into())]
        );
        assert_eq!(
            active.floors[&9].outcomes,
            vec![FloorOutcome::Relic("Anchor".into())]
        );
        assert_eq!(
            active.boss_relics,
            vec![
                Offer {
                    picked: None,
                    others: vec!["Black Star".into(), "Snecko Eye".into(), "Astrolabe".into()],
                },
                Offer {
                    picked: None,
                    others: vec!["Tiny House".into(), "Empty Cage".into()],
                },
            ]
        );

        let mut completed = json!({
            "seed_played": "42",
            "character_chosen": "DEFECT",
            "ascension_level": 10,
            "floor_reached": 17.0,
            "victory": false
        });
        for (k, value) in p.state.as_object().unwrap() {
            if let Some(field) = k.strip_prefix("metric_") {
                completed[field] = value.clone();
            }
        }
        let parsed = Record::completed(&completed, &p, String::new()).unwrap();
        assert_eq!(parsed.floors, active.floors);
        assert_eq!(parsed.boss_relics, active.boss_relics);

        // Fractional, negative, and out-of-range floors remain rejected.
        for bad_floor in [json!(1.5), json!(-1.0), json!(2001.0), json!("1")] {
            let mut bad = completed.clone();
            bad["card_choices"][0]["floor"] = bad_floor;
            assert!(Record::completed(&bad, &p, String::new()).is_err());
        }
        // Malformed non-string optional choice remains rejected.
        let mut bad_choice = completed.clone();
        bad_choice["event_choices"][0]["player_choice"] = json!(123);
        assert!(Record::completed(&bad_choice, &p, String::new()).is_err());

        // Missing card choice `picked` remains rejected (only boss_relics omits picked on skip).
        p.state["metric_card_choices"][0]
            .as_object_mut()
            .unwrap()
            .remove("picked");
        assert!(Record::active(&p).is_none());
    }

    #[test]
    fn pending_active_mystery_step_annotates_only_when_aligned() {
        let p = Point {
            id: "active-event".into(),
            name: "IRONCLAD.autosave".into(),
            digest: String::new(),
            date: 0.,
            state: json!({
                "seed": 7,
                "floor_num": 3,
                "ascension_level": 0,
                "metric_path_per_floor": ["M", "M"],
                "metric_path_taken": ["M", "M", "?"]
            }),
        };
        let active = Record::active(&p).unwrap();
        assert_eq!(active.pending_mystery_floor, Some(3));
        assert_eq!(active.floor_room_title(3, Some("Event")), "Mystery → Event");
        assert_eq!(
            active.floor_room_title(3, Some("Combat")),
            "Mystery → Combat"
        );
        // Unaligned path_taken suppresses mystery annotation.
        let mut unaligned = p;
        unaligned.state["metric_path_taken"] = json!(["E", "M", "?"]);
        let active = Record::active(&unaligned).unwrap();
        assert_eq!(active.pending_mystery_floor, None);
        assert_eq!(active.floor_room_title(3, Some("Event")), "Event");
    }
}
