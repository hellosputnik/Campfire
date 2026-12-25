// Vanilla potion metadata mirrors the values set by each potion class in the game.
use crate::Hero;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub id: &'static str,
    pub rarity: &'static str,
    pub size: &'static str,
    /// Packed RGBA8888 tint values for the liquid, hybrid and spot layers.
    pub colors: [u32; 3],
    pub owner: Option<Hero>,
    pub potency: i64,
    pub template: &'static str,
}

fn owner(value: &str) -> Option<Hero> {
    match value {
        "Ironclad" => Some(Hero::Ironclad),
        "Silent" => Some(Hero::Silent),
        "Defect" => Some(Hero::Defect),
        "Watcher" => Some(Hero::Watcher),
        _ => None,
    }
}

fn parse(line: &'static str) -> Option<Meta> {
    let fields: Vec<_> = line.split('\t').collect();
    if fields.len() != 9 {
        return None;
    }
    let color = |value: &str| u32::from_str_radix(value, 16).ok();
    Some(Meta {
        id: fields[0],
        rarity: fields[1],
        size: fields[2],
        colors: [color(fields[3])?, color(fields[4])?, color(fields[5])?],
        owner: owner(fields[6]),
        potency: fields[7].parse().ok()?,
        template: fields[8],
    })
}

pub fn all() -> impl Iterator<Item = Meta> {
    include_str!("../assets/potions.tsv")
        .lines()
        .filter_map(parse)
}

pub fn lookup(id: &str) -> Option<Meta> {
    all().find(|meta| meta.id == id)
}

pub fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
