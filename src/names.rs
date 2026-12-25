// Read display names from the player's own game. Never change archived identifiers.
use crate::preview::Preview;
use std::{collections::HashMap, path::Path, process::Command};

#[derive(Default)]
pub struct Names {
    cards: serde_json::Value,
    card_info: HashMap<String, [Preview; 2]>,
    card_tiers: HashMap<&'static str, &'static str>,
    tiers: HashMap<&'static str, &'static str>,
    pub relic_info: HashMap<String, Preview>,
    relics: serde_json::Value,
}

pub fn game_entry(jar: &Path, entry: &str) -> Option<Vec<u8>> {
    if !jar.is_file() {
        return None;
    }
    #[cfg(windows)]
    let mut reader = {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("tar.exe");
        cmd.creation_flags(0x08000000).arg("-xOf");
        cmd
    };
    #[cfg(not(windows))]
    let mut reader = {
        let mut cmd = Command::new("/usr/bin/unzip");
        cmd.arg("-p");
        cmd
    };
    let output = reader.arg(jar).arg(entry).output().ok()?;
    output.status.success().then_some(output.stdout)
}

impl Names {
    pub fn load(game: &Path) -> Self {
        let jar = game.join("desktop-1.0.jar");
        let read = |entry| -> serde_json::Value {
            game_entry(&jar, entry)
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        };
        let cards = read("localization/eng/cards.json");
        let relics = read("localization/eng/relics.json");
        Self::with_text(cards, relics)
    }
    pub fn offline() -> Self {
        Self::with_text(serde_json::Value::Null, serde_json::Value::Null)
    }
    pub(crate) fn with_text(cards: serde_json::Value, relics: serde_json::Value) -> Self {
        let mut card_tiers = HashMap::new();
        let card_info = include_str!("../assets/cards.tsv")
            .lines()
            .filter_map(|line| {
                let f: Vec<_> = line.split('\t').collect();
                card_tiers.insert(
                    f[0],
                    if f[1].starts_with("status/") {
                        "status"
                    } else {
                        f[4]
                    },
                );
                let data = cards.get(f[0])?;
                Some((
                    f[0].to_string(),
                    [false, true].map(|plus| Preview::card(&f, data, plus)),
                ))
            })
            .collect();
        let mut tiers = HashMap::new();
        let relic_info = include_str!("../assets/relics.tsv")
            .lines()
            .filter_map(|line| {
                let f: Vec<_> = line.split('\t').collect();
                tiers.insert(f[0], f[3]);
                Some((f[0].to_string(), Preview::relic(&f, relics.get(f[0])?)))
            })
            .collect();
        Self {
            cards,
            relics,
            card_info,
            card_tiers,
            tiers,
            relic_info,
        }
    }
    pub fn card_tier(&self, id: &str) -> &'static str {
        self.card_tiers
            .get(id.split('+').next().unwrap_or(id))
            .copied()
            .unwrap_or("other")
    }
    pub fn relic_tier(&self, id: &str) -> &'static str {
        self.tiers.get(id).copied().unwrap_or("other")
    }
    pub fn card_counts(&self, cards: &[String]) -> Vec<(&'static str, usize)> {
        let ids = cards
            .iter()
            .map(|card| card.split('+').next().unwrap_or_default());
        Self::counts(
            ids,
            &self.card_tiers,
            &[
                "basic", "common", "uncommon", "rare", "special", "curse", "status", "other",
            ],
        )
    }

    pub fn relic_counts(&self, ids: &[&str]) -> Vec<(&'static str, usize)> {
        Self::counts(
            ids.iter().copied(),
            &self.tiers,
            &[
                "common", "uncommon", "rare", "boss", "starter", "shop", "special", "other",
            ],
        )
    }

    fn counts<'a>(
        ids: impl Iterator<Item = &'a str>,
        tiers: &HashMap<&'static str, &'static str>,
        order: &[&'static str],
    ) -> Vec<(&'static str, usize)> {
        let mut counts = HashMap::new();
        for id in ids {
            let tier = tiers.get(id).copied().unwrap_or("other");
            *counts.entry(tier).or_insert(0) += 1;
        }
        order
            .iter()
            .copied()
            .filter_map(|tier| {
                let n = counts.get(tier).copied().unwrap_or(0);
                (n > 0 || matches!(tier, "common" | "uncommon" | "rare")).then_some((tier, n))
            })
            .collect()
    }

    pub fn preview(&self, card: &str, misc: i64) -> Option<Preview> {
        let (id, n) = card.split_once('+').map_or((card, 0), |(id, n)| {
            (id, n.parse::<i64>().unwrap_or(1).clamp(1, 100000))
        });
        let mut info = self.card_info.get(id)?[usize::from(n > 0)].clone();
        info.name = self.card(card);
        if id == "Searing Blow" {
            info.body = format!(
                "Deal {} damage. Can be upgraded any number of times.",
                12 + n * (n + 7) / 2
            )
        }
        if id == "RitualDagger" {
            info.body = format!(
                "Deal {} damage. If Fatal, permanently increase this card’s damage by {}. Exhaust.",
                if misc > 0 { misc } else { 15 },
                if n > 0 { 5 } else { 3 }
            )
        }
        if id == "Genetic Algorithm" {
            info.body = format!(
                "Gain {} Block. Permanently increase this card’s Block by {}. Exhaust.",
                misc.max(1),
                if n > 0 { 3 } else { 2 }
            )
        }
        Some(info)
    }
    pub fn card(&self, card: &str) -> String {
        let (id, upgrade) = card.split_at(card.find('+').unwrap_or(card.len()));
        match self.cards[id]["NAME"].as_str() {
            Some(name) => format!("{name}{upgrade}"),
            None => card.to_owned(),
        }
    }

    pub fn relic<'a>(&'a self, id: &'a str) -> &'a str {
        self.relics[id]["NAME"].as_str().unwrap_or(id)
    }

    pub fn matches(&self, p: &campfire_core::Point, query: &str) -> bool {
        p.cards()
            .iter()
            .any(|v| self.card(v).to_lowercase().contains(query))
            || p.state["relics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .any(|v| self.relic(v).to_lowercase().contains(query))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_count_each_copy_independent_of_upgrade() {
        let names = Names::load(Path::new("Cargo.toml"));
        let cards = [
            "Strike_P",
            "Strike_P+",
            "Strike_P",
            "Searing Blow+4",
            "Scrawl",
            "Burn",
            "Unknown",
        ]
        .map(String::from);
        assert_eq!(
            names.card_counts(&cards),
            [
                ("basic", 3),
                ("common", 0),
                ("uncommon", 1),
                ("rare", 1),
                ("status", 1),
                ("other", 1)
            ]
        );
    }
    #[test]
    fn relic_counts_cover_every_copy_and_unknown_tiers() {
        let names = Names::load(Path::new("Cargo.toml"));
        let counts =
            names.relic_counts(&["Anchor", "Anchor", "Frozen Egg 2", "PureWater", "Modded"]);
        assert_eq!(
            counts,
            [
                ("common", 2),
                ("uncommon", 1),
                ("rare", 0),
                ("starter", 1),
                ("other", 1)
            ]
        );
        assert_eq!(names.relic_counts(&["FossilizedHelix"])[2], ("rare", 1));
    }
}
