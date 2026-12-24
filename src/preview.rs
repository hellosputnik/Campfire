// Asset paths and base/upgraded values refer to the vanilla Steam game.
// All illustrations and localized text come from the player's installation.
use crate::{State, Style, card_frame::font, hero::Hero, line, names::game_entry};
use rune::{Align, Color, El, Icon, Pixels, Side, col, el, icon, row};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::mpsc::Sender,
};

#[derive(Default)]
pub struct Art {
    pub frames: crate::card_frame::Frames,
    pub tx: Option<Sender<String>>,
    requested: RefCell<HashSet<String>>,
    pub images: HashMap<String, Pixels>,
    cards: VecDeque<String>,
    visible: RefCell<HashSet<String>>,
}
impl Art {
    // Protect the entire displayed deck, even when it exceeds the hover cache.
    pub fn begin_frame(&self) {
        self.visible.borrow_mut().clear();
    }
    pub fn insert(&mut self, path: String, image: Pixels) {
        if path.starts_with("images/1024Portraits/") && !self.images.contains_key(&path) {
            self.cards.push_back(path.clone());
            while self.cards.len() > 32 {
                let Some(i) = self
                    .cards
                    .iter()
                    .position(|k| !self.visible.borrow().contains(k) && *k != path)
                else {
                    break;
                };
                let old = self.cards.remove(i).unwrap();
                self.images.remove(&old);
                self.requested.get_mut().remove(&old);
            }
        }
        self.images.insert(path, image);
    }
    pub fn get(&self, path: &str) -> Option<&Pixels> {
        if path.starts_with("images/1024Portraits/") {
            self.visible.borrow_mut().insert(path.into());
        }
        if let Some(tx) = &self.tx
            && self.requested.borrow_mut().insert(path.into())
        {
            let _ = tx.send(path.into());
        }
        self.images.get(path)
    }
}

pub fn load(jar: &Path, path: &str) -> Option<Pixels> {
    let png = game_entry(jar, path)?;
    let image = rune_image::png_rgba8(&png).ok()?;
    // Relic frames are centered in 1920x1080 screens. Keep only the artwork.
    if path.starts_with("images/ui/relicFrame") && image.dimensions() == (1920, 1080) {
        let mut data = Vec::with_capacity(320 * 320 * 4);
        for y in 310..630 {
            let start = (y * 1920 + 800) * 4;
            data.extend_from_slice(&image.as_raw()[start..start + 320 * 4]);
        }
        return Some(Pixels::from_rgba(320, 320, data));
    }
    Some(Pixels::from_rgba(
        image.width(),
        image.height(),
        image.into_raw(),
    ))
}

#[derive(Clone)]
pub struct Preview {
    pub name: String,
    pub path: String,
    pub body: String,
    pub(crate) kind: Option<String>,
    relic: Option<Relic>,
    pub(crate) cost: String,
    pub(crate) trim: &'static str,
    pub(crate) upgraded: bool,
}

fn clean(text: &str) -> String {
    let mut s = text.replace(" NL ", " ").replace('*', "");
    for tag in ["#b", "#y", "#g", "#r", "#p"] {
        s = s.replace(tag, "")
    }
    for token in ["[E]", "[R]", "[G]", "[B]", "[W]"] {
        s = s.replace(token, "1 Energy")
    }
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" .", ".")
        .replace("1 Energy 1 Energy 1 Energy", "3 Energy")
        .replace("1 Energy 1 Energy", "2 Energy")
}

static ENERGY: Icon = Icon::svg("energy", include_str!("../assets/energy.svg"));

fn energy_orb(path: &str, cost: &str) -> El {
    let color = match path.split('/').nth(2) {
        Some("purple") => 0x883ec2,
        Some("green") => 0x328746,
        Some("blue") => 0x1878b8,
        Some("red") => 0xc23e28,
        _ => 0x646573,
    };
    el().key("card-energy")
        .size(34., 34.)
        .center()
        .label(format!("{cost} Energy"))
        .child(
            icon(&ENERGY, 34.)
                .color(Color::srgb(color))
                .absolute(0., 0.),
        )
        .child(line(cost, 18., 800., Color::WHITE))
}

impl Preview {
    pub fn card(fields: &[&str], data: &serde_json::Value, upgraded: bool) -> Self {
        let path = fields[1];
        let kind = path.split('/').rev().nth(1).unwrap_or("");
        let mut title = kind.to_string();
        if let Some(first) = title.get_mut(..1) {
            first.make_ascii_uppercase()
        }
        let stats: Vec<_> = fields[2 + usize::from(upgraded)].split(',').collect();
        let base = data["DESCRIPTION"].as_str().unwrap_or("");
        let text = data["UPGRADE_DESCRIPTION"]
            .as_str()
            .filter(|v| {
                upgraded && !v.is_empty() && !v.contains("DEPRECATED") && !v.starts_with(" NL (")
            })
            .unwrap_or(base);
        let mut body = text.to_owned();
        for (token, n) in ["!D!", "!B!", "!M!"].iter().zip(&stats[1..]) {
            if !n.is_empty() {
                body = body.replace(token, n)
            }
        }
        Self {
            name: data["NAME"].as_str().unwrap_or(fields[0]).into(),
            path: format!("images/1024Portraits/{path}.png"),
            kind: Some(title),
            relic: None,
            cost: stats[0].into(),
            trim: match fields[4] {
                "rare" => "rare",
                "uncommon" => "uncommon",
                _ => "common",
            },
            body: body.split(" NL ").map(clean).collect::<Vec<_>>().join("\n"),
            upgraded,
        }
    }

    pub fn relic(fields: &[&str], data: &serde_json::Value) -> Self {
        let parts = &data["DESCRIPTIONS"];
        let part = |i: usize| parts[i].as_str().unwrap_or("");
        let mut body = part(0).to_owned();
        if body.starts_with(' ') {
            let i = if fields[0] == "Velvet Choker" { 2 } else { 1 };
            body.insert_str(0, part(i));
        }
        if matches!(
            fields[0],
            "Ring of the Serpent" | "Lantern" | "Gremlin Horn" | "Art of War"
        ) {
            body.push_str(part(1))
        }
        for (i, num) in fields[2].split(',').filter(|n| !n.is_empty()).enumerate() {
            body.push_str(num);
            body.push_str(part(i + 1));
        }
        Self {
            name: data["NAME"].as_str().unwrap_or(fields[0]).into(),
            path: format!("images/relics/{}", fields[1]),
            body: clean(&body),
            kind: None,
            relic: Some(Relic::new(fields, data, &body)),
            cost: String::new(),
            trim: "common",
            upgraded: false,
        }
    }

    fn render(&self, s: &State, t: &Style, key: &str) -> El {
        let art = s.art.get(&self.path);
        if let Some(relic) = &self.relic {
            return relic.render(self, s, art, key);
        }
        if let Some(kind) = &self.kind
            && let Some(card) = s.art.frames.render(self, kind, art, key)
        {
            return card;
        }
        let mut panel = col()
            .key("item-preview")
            .w(246.)
            .gap(9.)
            .padding(12.)
            .fill(t.bar)
            .border(1.5, t.gold.alpha(0.8))
            .radius(12.)
            .anchored(key, Side::Left, Align::Center, 10.);
        if let Some(kind) = &self.kind {
            let mut title = row().center_y().w_full();
            let has_cost = self.cost != "-";
            if has_cost {
                title = title.child(energy_orb(&self.path, &self.cost));
            }
            let ink = if self.upgraded { t.upgrade } else { t.ink };
            title = title.child(
                line(&self.name, 16., 700., ink)
                    .w(0.)
                    .grow(1.)
                    .align(Align::Center)
                    .wrap(),
            );
            // Balance the orb so short titles stay centered over the illustration.
            if has_cost {
                title = title.child(el().w(34.));
            }
            let mut painting = el().key("card-art").w_full().h(166.).radius(6.);
            if let Some(image) = art {
                painting = painting.pixels(image);
            } else {
                painting = painting.center().child(icon(&crate::CARDS, 80.));
            }
            panel = panel.child(title).child(painting);
            return panel
                .child(
                    line(kind, 13., 650., t.gold)
                        .key("card-type")
                        .w_full()
                        .align(Align::Center),
                )
                .child(crate::card_frame::description(
                    line(&self.body, 14., 450., t.ink)
                        .w_full()
                        .align(Align::Center)
                        .wrap_anywhere(),
                    key,
                ));
        }
        panel
    }
}

#[derive(Clone)]
struct Relic {
    tier: String,
    owner: Option<Hero>,
    flavor: String,
    keywords: Vec<String>,
}

impl Relic {
    fn new(fields: &[&str], data: &serde_json::Value, raw: &str) -> Self {
        let mut tier = fields.get(3).unwrap_or(&"common").to_string();
        if let Some(c) = tier.get_mut(..1) {
            c.make_ascii_uppercase()
        }
        let owner = Hero::ALL
            .into_iter()
            .find(|h| fields.get(4) == Some(&h.name()));
        let mut keywords: Vec<_> = raw
            .split_whitespace()
            .filter_map(|word| word.strip_prefix("#y"))
            .map(|word| word.trim_end_matches(['.', ',', '!', ';', ':']).to_string())
            .filter(|w| !w.is_empty())
            .collect();
        keywords.sort();
        keywords.dedup();
        Self {
            tier,
            owner,
            keywords,
            flavor: clean(data["FLAVOR"].as_str().unwrap_or("")),
        }
    }

    fn render(&self, item: &Preview, s: &State, small: Option<&Pixels>, key: &str) -> El {
        let (trim, tint) = match self.tier.as_str() {
            "Rare" => ("Rare", 0xffdf7c),
            "Uncommon" => ("Uncommon", 0x9ae6f5),
            "Boss" => ("Boss", 0xffbb98),
            _ => ("Common", 0x9ae6f5),
        };
        let frame = s.art.get(&format!("images/ui/relicFrame{trim}.png"));
        let art = s
            .art
            .get(&item.path.replace("images/relics/", "images/largeRelics/"))
            .or(small);
        let white = Color::srgb(0xf9f5ed);
        let shade = Color::srgb(0x253938);
        let label = |v: &str, size: f32, ink: Color| {
            rune::text(v.to_owned())
                .font(font(size))
                .color(ink)
                .w_full()
                .align(Align::Center)
                .wrap()
                .text_shadow(1., 1., 0., shade)
        };
        let mut header = col()
            .w_full()
            .gap(3.)
            .child(label(&item.name, 23., white))
            .child(
                label(&format!("{} Relic", self.tier), 15., Color::srgb(tint)).key("relic-tier"),
            );
        if let Some(owner) = self.owner {
            header = header.child(
                label(&format!("{} Only", owner.name()), 14., owner.color(true)).key("relic-owner"),
            );
        }
        let mut portrait = el().size(172., 172.).center().child(
            el().size(142., 137.)
                .radius(12.)
                .fill(Color::srgb(0x293d3d))
                .border(3., shade)
                .absolute(15., 17.),
        );
        if let Some(img) = frame {
            portrait = portrait.child(el().size(172., 172.).pixels(img).absolute(0., 0.));
        }
        if let Some(img) = art {
            portrait = portrait.child(el().size(138., 138.).pixels(img).absolute(17., 17.));
        } else {
            portrait = portrait.child(icon(&crate::RELIC, 88.).absolute(42., 42.));
        }
        let mut spans = Vec::new();
        for word in &self.keywords {
            for (i, _) in item.body.match_indices(word) {
                if item.body[..i].ends_with(char::is_alphanumeric)
                    || item.body[i + word.len()..].starts_with(char::is_alphanumeric)
                {
                    continue;
                }
                spans.push(rune::Span::new(i, i + word.len()).color(Color::srgb(0xffd560)));
            }
        }
        let long = item.body.len() + self.flavor.len() > 150;
        let size = if long { 14. } else { 15. };
        let mut panel = col()
            .key("item-preview")
            .w(274.)
            .px(22.)
            .py(17.)
            .gap(11.)
            .fill(Color::srgb(0x426563))
            .border(1., Color::srgb(0x73918a))
            .radius(10.)
            .anchored(key, Side::Left, Align::Center, 10.)
            .child(header)
            .child(row().w_full().center().child(portrait))
            .child(
                rune::rich(item.body.clone(), spans)
                    .font(font(size).lh(size * 1.34))
                    .color(white)
                    .text_shadow(0., 1., 0., shade)
                    .w_full()
                    .wrap(),
            );
        if !self.flavor.is_empty() {
            panel = panel.child(
                label(&self.flavor, size - 0.5, Color::srgb(0xe0ebe6))
                    .pt(5.)
                    .key("relic-flavor"),
            );
        }
        panel
    }
}

pub fn target(item: El, key: String, preview: Preview) -> El {
    let hover_key = key.clone();
    let hover = preview.clone();
    item.key(key.clone())
        .label(&preview.name)
        .description(&preview.body)
        .focusable(true)
        .on_hover_change(move |s: &mut State, enter, _| {
            if enter {
                s.hover = Some((hover_key.clone(), hover.clone()))
            } else if s.hover.as_ref().is_some_and(|(k, _)| k == &hover_key) {
                s.hover = None
            }
        })
        .on_focus_change(move |s: &mut State, focus, _| {
            if focus {
                s.focus_preview = Some((key.clone(), preview.clone()))
            } else if s.focus_preview.as_ref().is_some_and(|(k, _)| k == &key) {
                s.focus_preview = None
            }
        })
}
pub fn overlay(root: El, s: &State, t: &Style) -> El {
    if s.pending.is_none()
        && let Some((key, item)) = s.hover.as_ref().or(s.focus_preview.as_ref())
    {
        let mut panel = item.render(s, t, key);
        if item.kind.is_some() {
            panel = panel.instant_changes().transition(rune::Transition::none());
        }
        return root.child(panel);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn card_cost_effect_and_upgrade() {
        let data = json!({"NAME":"Eruption","DESCRIPTION":"Deal !D! damage. NL Enter Wrath.", "UPGRADE_DESCRIPTION":""});
        let fields = include_str!("../assets/cards.tsv")
            .lines()
            .find(|l| l.starts_with("Eruption\t"))
            .unwrap()
            .split('\t')
            .collect::<Vec<_>>();
        let base = Preview::card(&fields, &data, false);
        let plus = Preview::card(&fields, &data, true);
        assert_eq!(base.cost, "2");
        assert_eq!(plus.cost, "1");
        assert_eq!(plus.body, "Deal 9 damage.\nEnter Wrath.");
    }

    #[test]
    fn rarity_and_separate_keyword_lines() {
        for (id, trim) in [
            ("Strike_P", "common"),
            ("ForeignInfluence", "uncommon"),
            ("Scrawl", "rare"),
        ] {
            let row = include_str!("../assets/cards.tsv")
                .lines()
                .find(|row| row.split_once('\t').unwrap().0 == id)
                .unwrap();
            let data = json!({"DESCRIPTION":"Draw cards. NL Exhaust."});
            let preview = Preview::card(&row.split('\t').collect::<Vec<_>>(), &data, false);
            assert_eq!(preview.trim, trim);
            assert_eq!(preview.body, "Draw cards.\nExhaust.");
        }
    }

    #[test]
    fn relic_numbers_and_energy() {
        let anchor = Preview::relic(
            &["Anchor", "anchor.png", "10"],
            &json!({"DESCRIPTIONS":["Start each combat with #b"," #yBlock."]}),
        );
        assert_eq!(anchor.body, "Start each combat with 10 Block.");
        let horn = Preview::relic(
            &["Gremlin Horn", "horn.png", ""],
            &json!({"DESCRIPTIONS":["Gain ","[E] and draw #b1 card."]}),
        );
        assert_eq!(horn.body, "Gain 1 Energy and draw 1 card.");
    }

    #[test]
    fn damaru_shows_its_owner_keyword_and_flavor() {
        let row = include_str!("../assets/relics.tsv")
            .lines()
            .find(|line| line.starts_with("Damaru\t"))
            .unwrap();
        let preview = Preview::relic(
            &row.split('\t').collect::<Vec<_>>(),
            &json!({
                "NAME":"Damaru", "DESCRIPTIONS":["Gain #b"," #yMantra."],"FLAVOR":"A small drum."
            }),
        );
        let details = preview.relic.unwrap();
        assert_eq!(details.tier, "Common");
        assert_eq!(details.owner, Some(Hero::Watcher));
        assert_eq!(details.keywords, ["Mantra"]);
        assert_eq!(details.flavor, "A small drum.");
        assert_eq!(preview.body, "Gain 1 Mantra.");
    }

    #[test]
    fn metadata_has_unique_ids_and_complete_fields() {
        for (text, cards) in [
            (include_str!("../assets/cards.tsv"), true),
            (include_str!("../assets/relics.tsv"), false),
        ] {
            let mut ids = HashSet::new();
            for row in text.lines() {
                let fields: Vec<_> = row.split('\t').collect();
                assert_eq!(fields.len(), 5);
                assert!(ids.insert(fields[0]));
                assert!(!fields[1].is_empty());
                if cards {
                    for stats in &fields[2..4] {
                        assert_eq!(stats.split(',').count(), 4);
                        assert_ne!(stats.split(',').next(), Some("-1"));
                    }
                } else {
                    assert!(matches!(
                        fields[4],
                        "shared" | "Ironclad" | "Defect" | "Silent" | "Watcher"
                    ));
                    assert!(matches!(
                        fields[3],
                        "common" | "uncommon" | "rare" | "boss" | "starter" | "shop" | "special"
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod interaction {
    use super::*;
    use rune::{App, AppSpec, Env};
    #[test]
    fn hover_opens_and_closes_preview() {
        let size = (840., 560.);
        let mut rt = App::new(AppSpec::new(
            "Preview",
            size,
            State::default,
            |s: &State, _: &mut rune::Cx<State>| {
                let t = Style::new(true);
                let item = Preview::relic(
                    &["Anchor", "anchor.png", "10"],
                    &serde_json::json!({"NAME":"Anchor","DESCRIPTIONS":["Gain #b"," Block."]}),
                );
                let root = col().w_full().h_full().center().child(target(
                    el().size(44., 44.),
                    "test-relic".into(),
                    item,
                ));
                overlay(root, s, &t)
            },
        ))
        .headless_runtime(size, Env::new(true, 1.));
        rt.frame(0.);
        let (x, y) = rt.find("test-relic").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.pointer_move(10., 10.);
        rt.frame(0.2);
        assert!(rt.find("item-preview").is_none());
    }
}

#[cfg(test)]
mod characters;
