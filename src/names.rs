// Read display names from the player's own game. Never change archived identifiers.
use crate::preview::Preview;
use std::{collections::HashMap, path::Path, process::Command};

#[derive(Default)]
pub struct Names {
    card_names: HashMap<String, String>,
    card_names_lower: HashMap<String, String>,
    card_info: HashMap<String, [Preview; 2]>,
    card_tiers: HashMap<&'static str, &'static str>,
    tiers: HashMap<&'static str, &'static str>,
    pub relic_info: HashMap<String, Preview>,
    relic_names: HashMap<String, String>,
    relic_names_lower: HashMap<String, String>,
    potion_info: HashMap<String, Preview>,
    potion_names: HashMap<String, String>,
    potion_aliases: HashMap<String, String>,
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
        let potions = read("localization/eng/potions.json");
        Self::with_potions(cards, relics, potions)
    }
    pub fn offline() -> Self {
        Self::with_text(serde_json::Value::Null, serde_json::Value::Null)
    }
    pub(crate) fn with_text(cards: serde_json::Value, relics: serde_json::Value) -> Self {
        Self::with_potions(cards, relics, serde_json::Value::Null)
    }
    pub(crate) fn with_potions(
        cards: serde_json::Value,
        relics: serde_json::Value,
        potions: serde_json::Value,
    ) -> Self {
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
        let mut card_names = HashMap::new();
        let mut card_names_lower = HashMap::new();
        if let Some(map) = cards.as_object() {
            card_names.reserve(map.len());
            card_names_lower.reserve(map.len());
            for (id, value) in map {
                if let Some(name) = value["NAME"].as_str() {
                    card_names.insert(id.clone(), name.to_owned());
                    card_names_lower.insert(id.clone(), name.to_lowercase());
                }
            }
        }
        let mut relic_names = HashMap::new();
        let mut relic_names_lower = HashMap::new();
        if let Some(map) = relics.as_object() {
            relic_names.reserve(map.len());
            relic_names_lower.reserve(map.len());
            for (id, value) in map {
                if let Some(name) = value["NAME"].as_str() {
                    relic_names.insert(id.clone(), name.to_owned());
                    relic_names_lower.insert(id.clone(), name.to_lowercase());
                }
            }
        }
        let mut potion_info = HashMap::new();
        let mut potion_names = HashMap::new();
        let mut potion_aliases = HashMap::new();
        for meta in crate::potion::all() {
            let data = potions.get(meta.id);
            let display = data
                .and_then(|value| value["NAME"].as_str())
                .unwrap_or(meta.id)
                .to_owned();
            let canonical = meta.id.to_owned();
            if let Some(data) = data {
                potion_info.insert(canonical.clone(), Preview::potion(&meta, data));
            }
            potion_names.insert(canonical.clone(), display.clone());
            potion_aliases
                .entry(crate::potion::normalize(&canonical))
                .or_insert_with(|| canonical.clone());
            potion_aliases
                .entry(crate::potion::normalize(&display))
                .or_insert(canonical);
        }
        Self {
            card_names,
            card_names_lower,
            card_info,
            card_tiers,
            tiers,
            relic_info,
            relic_names,
            relic_names_lower,
            potion_info,
            potion_names,
            potion_aliases,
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
        match self.card_names.get(id) {
            Some(name) => format!("{name}{upgrade}"),
            None => card.to_owned(),
        }
    }

    pub fn relic<'a>(&'a self, id: &'a str) -> &'a str {
        self.relic_names.get(id).map_or(id, String::as_str)
    }

    pub fn relic_preview(&self, id: &str) -> Option<Preview> {
        self.relic_info.get(id).cloned()
    }

    pub fn potion(&self, id: &str) -> String {
        let canonical = self
            .potion_aliases
            .get(&crate::potion::normalize(id))
            .map(String::as_str);
        canonical
            .and_then(|id| self.potion_names.get(id))
            .or_else(|| self.potion_names.get(id))
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }

    pub fn potion_preview(&self, id: &str) -> Option<Preview> {
        if let Some(info) = self.potion_info.get(id) {
            return Some(info.clone());
        }
        let canonical = self.potion_aliases.get(&crate::potion::normalize(id))?;
        self.potion_info.get(canonical).cloned()
    }

    pub fn item(&self, id: &str) -> String {
        let (base, upgrade) = id.split_at(id.find('+').unwrap_or(id.len()));
        if let Some(name) = self.card_names.get(base) {
            format!("{name}{upgrade}")
        } else if upgrade.is_empty()
            && let Some(name) = self.relic_names.get(id)
        {
            name.clone()
        } else if upgrade.is_empty()
            && self
                .potion_aliases
                .contains_key(&crate::potion::normalize(id))
        {
            self.potion(id)
        } else {
            id.to_owned()
        }
    }

    pub fn item_preview(&self, id: &str) -> Option<Preview> {
        self.preview(id, 0)
            .or_else(|| self.relic_preview(id))
            .or_else(|| self.potion_preview(id))
    }

    pub(crate) fn card_display_lower(&self, id: &str) -> Option<&str> {
        self.card_names_lower.get(id).map(String::as_str)
    }

    pub(crate) fn relic_display_lower(&self, id: &str) -> Option<&str> {
        self.relic_names_lower.get(id).map(String::as_str)
    }

    pub(crate) fn card_matches_lower(
        &self,
        raw_id: &str,
        upgrades: i64,
        query_lower: &str,
    ) -> bool {
        if raw_id.contains('+') {
            let formatted = match upgrades {
                0 => raw_id.to_owned(),
                1 => format!("{raw_id}+"),
                n => format!("{raw_id}+{n}"),
            };
            return self.card(&formatted).to_lowercase().contains(query_lower);
        }
        let check_upgrade = query_lower
            .bytes()
            .any(|b| b == b'+' || b == b'-' || b.is_ascii_digit());
        if let Some(display_lower) = self.card_names_lower.get(raw_id) {
            if upgrades == 0 || !check_upgrade || (upgrades == 1 && !query_lower.contains('+')) {
                display_lower.contains(query_lower)
            } else if upgrades == 1 {
                format!("{display_lower}+").contains(query_lower)
            } else {
                format!("{display_lower}+{upgrades}").contains(query_lower)
            }
        } else if upgrades == 0 || !check_upgrade || (upgrades == 1 && !query_lower.contains('+')) {
            contains_lower(raw_id, query_lower)
        } else if upgrades == 1 {
            contains_lower(&format!("{raw_id}+"), query_lower)
        } else {
            contains_lower(&format!("{raw_id}+{upgrades}"), query_lower)
        }
    }

    pub(crate) fn relic_matches_lower(&self, id: &str, query_lower: &str) -> bool {
        match self.relic_names_lower.get(id) {
            Some(display_lower) => display_lower.contains(query_lower),
            None => contains_lower(id, query_lower),
        }
    }

    pub fn matches(&self, p: &campfire_core::Point, query: &str) -> bool {
        if let Some(cards) = p.state["cards"].as_array() {
            for v in cards {
                let (id, upgrades) = extract_card_id_upgrades(v);
                if self.card_matches_lower(id, upgrades, query) {
                    return true;
                }
            }
        }
        if let Some(relics) = p.state["relics"].as_array() {
            for v in relics {
                if let Some(id) = v.as_str()
                    && self.relic_matches_lower(id, query)
                {
                    return true;
                }
            }
        }
        false
    }
}

pub(crate) fn extract_card_id_upgrades(v: &serde_json::Value) -> (&str, i64) {
    let Some(obj) = v.as_object() else {
        return ("?", 0);
    };
    let mut title = None;
    let mut id = None;
    let mut upgrades = 0i64;
    for (k, val) in obj {
        match k.as_str() {
            "title" => title = val.as_str(),
            "id" => id = val.as_str(),
            "upgrades" => upgrades = val.as_i64().unwrap_or(0),
            _ => {}
        }
    }
    (title.or(id).unwrap_or("?"), upgrades)
}

pub(crate) fn contains_lower(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if needle_lower.is_ascii() && haystack.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        let first = n[0];
        let limit = h.len() - n.len();
        for i in 0..=limit {
            if h[i].to_ascii_lowercase() == first
                && h[i + 1..i + n.len()]
                    .iter()
                    .zip(&n[1..])
                    .all(|(&a, &b)| a.to_ascii_lowercase() == b)
            {
                return true;
            }
        }
        return false;
    }
    haystack.to_lowercase().contains(needle_lower)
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
    fn potion_aliases_resolve_display_names_and_previews() {
        let names = Names::with_potions(
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::json!({
                "Fire Potion": {"NAME": "Fire Potion", "DESCRIPTIONS": ["Deal #b", " damage."]},
                "SpeedPotion": {"NAME": "Speed Potion", "DESCRIPTIONS": ["Gain #b", " #yDexterity. At the end of your turn, lose #b", " #yDexterity."]},
            }),
        );
        assert_eq!(names.potion("Fire Potion"), "Fire Potion");
        assert_eq!(names.potion("FirePotion"), "Fire Potion");
        assert_eq!(names.potion("SpeedPotion"), "Speed Potion");
        assert_eq!(names.potion("Speed Potion"), "Speed Potion");
        assert_eq!(names.item("Speed Potion"), "Speed Potion");
        assert_eq!(
            names.potion_preview("FirePotion").unwrap().body,
            "Deal 20 damage."
        );
        assert_eq!(
            names.potion_preview("Speed Potion").unwrap().body,
            "Gain 5 Dexterity. At the end of your turn, lose 5 Dexterity."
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
