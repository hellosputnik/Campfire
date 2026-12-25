//! Manually selected run history. Keep its observations separate from captures:
//! several attempts can share the same seed and character.
use crate::{El, Hero, Point, State, Style, col, line};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{fs, io::Read, path::Path};

pub struct Record {
    source: String,
    summary: String,
    route: String,
    choices: Vec<Choice>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn signed_seed_and_recorded_alternatives() {
        let p = Point {
            id: "a".into(),
            digest: String::new(),
            date: 0.,
            name: "1_DEFECT.autosave".into(),
            state: json!({"seed":-9007199254740993i64,"ascension_level":8}),
        };
        let mut value = json!({"character_chosen":"DEFECT","seed_played":"-9007199254740993","ascension_level":8,"floor_reached":4,
            "path_per_floor":["M",null,"?","E"],"card_choices":[{"floor":1,"picked":"SKIP","not_picked":["Claw","Zap"]}],
            "boss_relics":[{"picked":"Snecko Eye","not_picked":["Tiny House"]}]});
        let parse = |v: &Value| Record::parse(v, &p, "example.run".into());
        let record = parse(&value).unwrap();
        assert_eq!(record.route, "1 Combat → 2 — → 3 ? → 4 Elite");
        assert_eq!(record.choices[0].others, ["Claw", "Zap"]);
        assert_eq!(record.choices[1].floor, None);
        value["seed_played"] = json!("-9007199254740992");
        assert!(parse(&value).is_err());
        value["seed_played"] = json!("-9007199254740993");
        value["card_choices"][0]["not_picked"] = Value::Null;
        assert!(parse(&value).is_err());
    }
}

struct Choice {
    floor: Option<u64>,
    picked: String,
    others: Vec<String>,
}

impl Record {
    pub fn load(path: &Path, p: &Point) -> Result<Self> {
        ensure!(
            path.extension().is_some_and(|ext| ext == "run")
                && fs::symlink_metadata(path)?.is_file(),
            "Choose a regular .run file"
        );
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(2_000_001)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 2_000_000, "Run file exceeds 2 MB");
        let value: Value = serde_json::from_slice(&bytes).context("Invalid run history JSON")?;
        Self::parse(
            &value,
            p,
            path.file_name().unwrap().to_string_lossy().into_owned(),
        )
    }
    fn parse(v: &Value, p: &Point, source: String) -> Result<Self> {
        let hero = match Hero::parse(&p.name).context("Unknown character")?.0 {
            Hero::Ironclad => "IRONCLAD",
            Hero::Silent => "THE_SILENT",
            Hero::Watcher => "WATCHER",
            Hero::Defect => "DEFECT",
        };
        let seed = v["seed_played"]
            .as_i64()
            .or_else(|| v["seed_played"].as_str()?.parse::<i64>().ok())
            .context("Missing signed run seed")?;
        ensure!(
            v["character_chosen"] == hero
                && p.state["seed"].as_i64() == Some(seed)
                && v["ascension_level"].as_i64()
                    == Some(p.state["ascension_level"].as_i64().unwrap_or(0)),
            "This file has a different character, seed or ascension."
        );
        let end = v["floor_reached"].as_u64().context("Missing final floor")?;
        let outcome = match v["victory"].as_bool() {
            Some(true) => "Victory",
            Some(false) => "No victory",
            None => "Result unavailable",
        };
        let summary = format!("{outcome} · Floor {end}");
        let mut route = vec![];
        if let Some(path) = v["path_per_floor"].as_array() {
            ensure!(path.len() <= 2000, "Route too long");
            for (i, room) in path.iter().enumerate() {
                let label = match room.as_str() {
                    Some("M") => "Combat",
                    Some("E") => "Elite",
                    Some("R") => "Campfire",
                    Some("T") => "Treasure",
                    Some("$") => "Shop",
                    Some("B") => "Boss",
                    Some("?") => "?",
                    Some(id) => id,
                    None => "—",
                };
                route.push(format!("{} {label}", i + 1));
            }
        }
        let mut choices = vec![];
        for key in ["card_choices", "boss_relics"] {
            for entry in v[key].as_array().into_iter().flatten() {
                let floor = if key == "card_choices" {
                    Some(
                        entry["floor"]
                            .as_u64()
                            .context("Missing card choice floor")?,
                    )
                } else {
                    None
                };
                let picked = entry["picked"]
                    .as_str()
                    .context("Missing recorded pick")?
                    .to_owned();
                let others = entry["not_picked"]
                    .as_array()
                    .context("Missing recorded alternatives")?
                    .iter()
                    .map(|id| id.as_str().map(str::to_owned).context("Invalid reward ID"))
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    choices.len() < 1000 && others.len() <= 100,
                    "Too many recorded choices"
                );
                choices.push(Choice {
                    floor,
                    picked,
                    others,
                });
            }
        }
        Ok(Self {
            source,
            summary,
            route: route.join(" → "),
            choices,
        })
    }

    pub fn view(&self, s: &State, t: &Style) -> El {
        let mut body = col()
            .w_full()
            .gap(8.)
            .child(line(&self.summary, 17., 650., t.ink))
            .child(
                t.sub(format!(
                    "{} · Check the attempt and profile. Other runs may share these settings.",
                    self.source
                ))
                .w_full()
                .wrap_anywhere(),
            );
        if !self.route.is_empty() {
            body = body.child(line(&self.route, 13., 500., t.ink).w_full().wrap_anywhere());
        }
        if self.choices.is_empty() {
            body = body.child(t.sub("No recorded card or boss relic choices."));
        }
        for c in &self.choices {
            let label = c
                .floor
                .map_or_else(|| "Boss relic".into(), |f| format!("Floor {f} · Card"));
            let name = |id: &str| {
                if c.floor.is_some() {
                    s.names.card(id)
                } else {
                    s.names.relic(id).to_owned()
                }
            };
            let picked = match c.picked.as_str() {
                "SKIP" => "Skipped".into(),
                id => format!("Picked {}", name(id)),
            };
            let others = c
                .others
                .iter()
                .map(|v| name(v))
                .collect::<Vec<_>>()
                .join(", ");
            body = body.child(t.divider()).child(
                line(format!("{label} · {picked}"), 14., 600., t.gold)
                    .w_full()
                    .wrap_anywhere(),
            );
            if !others.is_empty() {
                body = body.child(
                    t.sub(format!("Offered, not picked: {others}"))
                        .w_full()
                        .wrap_anywhere(),
                );
            }
        }
        body
    }
}
