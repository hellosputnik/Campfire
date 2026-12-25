//! Observations only. A checkpoint's metrics describe that snapshot, never
//! every capture grouped under the same seed.
use crate::{El, Hero, Point, Style, col, line};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{fs, io::Read, path::Path};

pub struct Record {
    source: String,
    pub summary: String,
    route: String,
    entries: Vec<(Option<u64>, Entry)>,
}

#[derive(Debug, PartialEq)]
enum Entry {
    Detail(String),
    Offer {
        card: bool,
        picked: String,
        others: Vec<String>,
    },
}

impl Entry {
    fn label(&self, names: &crate::names::Names) -> String {
        let (card, picked, others) = match self {
            Self::Detail(detail) => return detail.clone(),
            Self::Offer {
                card,
                picked,
                others,
            } => (card, picked, others),
        };
        let name = |id: &str| {
            if *card {
                names.card(id)
            } else {
                names.relic(id).to_owned()
            }
        };
        let kind = if *card { "Card" } else { "Boss relic" };
        let action = if picked == "SKIP" {
            "Skipped".to_owned()
        } else {
            format!("Picked {}", name(picked))
        };
        let mut label = format!("{kind} · {action}");
        if !others.is_empty() {
            let offered = others
                .iter()
                .map(|id| name(id))
                .collect::<Vec<_>>()
                .join(", ");
            label.push_str(&format!(" · Offered, not picked: {offered}"));
        }
        label
    }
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
    fn route(&self) -> Result<String> {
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
        let mut result = Vec::new();
        for (index, r) in rooms.iter().enumerate() {
            let step = if r.is_null() { None } else { steps.next() };
            let label = if r.is_null() {
                "—"
            } else {
                match text(r)? {
                    "M" => "Combat",
                    "E" => "Elite",
                    "R" => "Campfire",
                    "T" => "Treasure",
                    "$" => "Shop",
                    "B" => "Boss",
                    s => s,
                }
            };
            let mystery = if aligned && step.is_some_and(|m| m == "?") && r != "?" {
                "? → "
            } else {
                ""
            };
            result.push(format!("{} {mystery}{label}", index + 1));
        }
        Ok(result.join(" · "))
    }
}

impl Record {
    pub fn load(path: &Path, p: &Point) -> Result<Self> {
        Self::completed(
            &read(path)?,
            p,
            format!(
                "{} · Check the profile and attempt; settings may repeat.",
                path.file_name().unwrap().to_string_lossy()
            ),
        )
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
            format!("{outcome} · Floor {end}"),
        )
    }
    pub fn active(p: &Point) -> Option<Self> {
        let record = Self::parse(
            Metrics(&p.state, true),
            "Recorded through the selected checkpoint. Some floors may be incomplete.".into(),
            format!("Autosave · Floor {}", p.state["floor_num"]),
        )
        .ok()?;
        (!record.route.is_empty() || !record.entries.is_empty()).then_some(record)
    }
    fn parse(m: Metrics, source: String, summary: String) -> Result<Self> {
        let route = m.route()?;
        let mut entries = Vec::new();
        for key in ["card_choices", "boss_relics"] {
            for e in m.array(key)? {
                let at = if key == "card_choices" {
                    Some(floor(&e["floor"])?)
                } else {
                    None
                };
                // Slay the Spire omits `picked` when a boss relic offer is skipped.
                let picked = if key == "boss_relics" && e.get("picked").is_none_or(Value::is_null) {
                    "SKIP".to_owned()
                } else {
                    text(&e["picked"])?.to_owned()
                };
                let offers = e["not_picked"]
                    .as_array()
                    .filter(|a| a.len() <= 100)
                    .context("Invalid recorded alternatives")?;
                let others = offers
                    .iter()
                    .map(|v| text(v).map(str::to_owned))
                    .collect::<Result<Vec<_>>>()?;
                entries.push((
                    at,
                    Entry::Offer {
                        card: at.is_some(),
                        picked,
                        others,
                    },
                ));
            }
        }
        for (key, kind) in [
            ("relics_obtained", "Relic"),
            ("potions_obtained", "Potion"),
            ("campfire_choices", "Campfire"),
            ("event_choices", "Event"),
            ("damage_taken", "Combat"),
        ] {
            for e in m.array(key)? {
                let at = floor(&e["floor"])?;
                let detail = match key {
                    "event_choices" => {
                        let mut s = text(&e["event_name"])?.to_owned();
                        if let Some(choice) = e.get("player_choice").filter(|c| {
                            !c.is_null() && c.as_str().is_none_or(|v| !v.trim().is_empty())
                        }) {
                            s.push_str(&format!(" · {}", text(choice)?));
                        }
                        s
                    }
                    "damage_taken" => text(&e["enemies"])?.into(),
                    "campfire_choices" => {
                        let mut s = text(&e["key"])?.to_owned();
                        if let Some(data) = e.get("data").filter(|d| {
                            !d.is_null() && d.as_str().is_none_or(|v| !v.trim().is_empty())
                        }) {
                            s.push_str(&format!(" · {}", text(data)?));
                        }
                        s
                    }
                    _ => text(&e["key"])?.into(),
                };
                entries.push((Some(at), Entry::Detail(format!("{kind} · {detail}"))));
            }
        }
        for (items, floors, kind) in [
            ("items_purchased", "item_purchase_floors", "Purchased"),
            ("items_purged", "items_purged_floors", "Purged"),
        ] {
            let (ids, places) = (m.array(items)?, m.array(floors)?);
            ensure!(ids.len() == places.len(), "Unpaired shop history");
            for (id, at) in ids.iter().zip(places) {
                entries.push((
                    Some(floor(at)?),
                    Entry::Detail(format!("{kind} · {}", text(id)?)),
                ));
            }
        }
        ensure!(entries.len() <= 2000, "Too many recorded decisions");
        entries.sort_by_key(|(at, _)| at.unwrap_or(u64::MAX));
        Ok(Self {
            source,
            summary,
            route,
            entries,
        })
    }
    pub fn view(&self, s: &crate::State, t: &Style) -> El {
        let mut body = col()
            .w_full()
            .gap(8.)
            .child(line(&self.summary, 17., 650., t.ink))
            .child(t.sub(&self.source).w_full().wrap_anywhere());
        if !self.route.is_empty() {
            body = body.child(line(&self.route, 13., 500., t.ink).w_full().wrap_anywhere());
        }
        for (at, detail) in &self.entries {
            let prefix = at.map_or_else(String::new, |f| format!("Floor {f} · "));
            body = body.child(
                line(
                    format!("{prefix}{}", detail.label(&s.names)),
                    14.,
                    500.,
                    t.ink,
                )
                .w_full()
                .wrap_anywhere(),
            );
        }
        body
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
        let mut v = json!({"seed_played":"-9007199254740993","character_chosen":"DEFECT","ascension_level":8,"floor_reached":4,
            "path_per_floor":["M",null,"T","?"],"path_taken":["M","?","?"],
            "card_choices":[{"floor":1,"picked":"SKIP","not_picked":["Zap","Claw"]}],
            "event_choices":[{"floor":4,"event_name":"Library","player_choice":"Read"}],
            "relics_obtained":[{"floor":3,"key":"Anchor"}],
            "campfire_choices":[{"floor":2,"key":"SMITH","data":"Zap"}],
            "items_purchased":["Skim"],"item_purchase_floors":[3],
            "boss_relics":[{"picked":"Astrolabe","not_picked":["Tiny House"]}]});
        for (k, value) in v.as_object().unwrap() {
            p.state[format!("metric_{k}")] = value.clone();
        }
        let a = Record::active(&p).unwrap();
        let parse = |v: &Value| Record::completed(v, &p, String::new());
        assert_eq!(a.entries, parse(&v).unwrap().entries);
        assert_eq!(a.route, "1 Combat · 2 — · 3 ? → Treasure · 4 ?");
        assert_eq!(a.entries.len(), 6);
        assert!(
            a.entries[0]
                .1
                .label(&Default::default())
                .contains("Skipped · Offered, not picked: Zap, Claw")
        );
        assert_eq!(a.entries.last().unwrap().0, None);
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
                "metric_card_choices": [{"floor": 1.0, "picked": "Zap", "not_picked": ["Claw"]}],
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
        assert_eq!(active.entries.len(), 9);
        let names = Default::default();
        let labels: Vec<_> = active
            .entries
            .iter()
            .map(|(at, e)| (*at, e.label(&names)))
            .collect();
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(1) && l.contains("Picked Zap"))
        );
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(1) && l == "Combat · Jaw Worm")
        );
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(1) && l == "Potion · Fire Potion")
        );
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(9) && l == "Relic · Anchor")
        );
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(2) && l == "Event · Big Fish")
        );
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(3) && l == "Campfire · REST")
        );
        assert!(
            labels
                .iter()
                .any(|(at, l)| *at == Some(4) && l == "Purchased · Skim")
        );
        assert!(labels.iter().any(|(at, l)| {
            at.is_none()
                && l == "Boss relic · Skipped · Offered, not picked: Black Star, Snecko Eye, Astrolabe"
        }));
        assert!(labels.iter().any(|(at, l)| {
            at.is_none()
                && l == "Boss relic · Skipped · Offered, not picked: Tiny House, Empty Cage"
        }));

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
        assert_eq!(parsed.entries, active.entries);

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
}
