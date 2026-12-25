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
    targets: RefCell<HashSet<String>>,
}
impl Art {
    // Protect the entire displayed deck, even when it exceeds the hover cache.
    pub fn begin_frame(&self) {
        self.visible.borrow_mut().clear();
        self.targets.borrow_mut().clear();
    }
    pub fn register_target(&self, key: &str) {
        self.targets.borrow_mut().insert(key.into());
    }
    pub fn has_target(&self, key: &str) -> bool {
        self.targets.borrow().contains(key)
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
    if let Some(id) = path.strip_prefix("potions/") {
        return load_potion(jar, &crate::potion::lookup(id)?);
    }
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

fn load_potion_layer(jar: &Path, path: &str) -> Option<rune_image::RgbaImage> {
    let png = game_entry(jar, path)?;
    let image = rune_image::png_rgba8(&png).ok()?;
    (image.dimensions() == (64, 64)).then_some(image)
}

fn load_potion(jar: &Path, meta: &crate::potion::Meta) -> Option<Pixels> {
    let (container, liquid, hybrid, spots) = if meta.size.len() == 1 {
        let size = meta.size.to_ascii_lowercase();
        (
            format!("images/potion/potion_{size}_glass.png"),
            format!("images/potion/potion_{size}_liquid.png"),
            format!("images/potion/potion_{size}_hybrid.png"),
            format!("images/potion/potion_{size}_spots.png"),
        )
    } else {
        let shape = meta.size.to_ascii_lowercase();
        (
            format!("images/potion/{shape}/body.png"),
            format!("images/potion/{shape}/liquid.png"),
            format!("images/potion/{shape}/hybrid.png"),
            format!("images/potion/{shape}/spots.png"),
        )
    };
    let mut out = vec![0u8; 64 * 64 * 4];
    for (path, tint) in [
        (liquid.as_str(), meta.colors[0]),
        (hybrid.as_str(), meta.colors[1]),
        (spots.as_str(), meta.colors[2]),
    ] {
        if tint & 0xff == 0 {
            continue;
        }
        if let Some(layer) = load_potion_layer(jar, path) {
            composite_layer(&mut out, layer.as_raw(), tint);
        }
    }
    if let Some(layer) = load_potion_layer(jar, &container) {
        composite_layer(&mut out, layer.as_raw(), 0xffff_ffff);
    } else {
        let placeholder = "images/potion/potion_placeholder.png";
        let layer = load_potion_layer(jar, placeholder)?;
        composite_layer(&mut out, layer.as_raw(), 0xffff_ffff);
    }
    Some(Pixels::from_rgba(64, 64, out))
}

fn composite_layer(dst: &mut [u8], src: &[u8], tint: u32) {
    let tr = ((tint >> 24) & 0xff) as f32 / 255.;
    let tg = ((tint >> 16) & 0xff) as f32 / 255.;
    let tb = ((tint >> 8) & 0xff) as f32 / 255.;
    let ta = (tint & 0xff) as f32 / 255.;
    let (dest_pixels, _) = dst.as_chunks_mut::<4>();
    let (source_pixels, _) = src.as_chunks::<4>();
    for (d, s) in dest_pixels.iter_mut().zip(source_pixels) {
        let sa = (s[3] as f32 / 255.) * ta;
        if sa <= 0. {
            continue;
        }
        let sr = (s[0] as f32 / 255.) * tr * sa;
        let sg = (s[1] as f32 / 255.) * tg * sa;
        let sb = (s[2] as f32 / 255.) * tb * sa;
        let da = d[3] as f32 / 255.;
        let out_a = sa + da * (1. - sa);
        if out_a <= 0. {
            continue;
        }
        let inv = da * (1. - sa);
        d[0] = (((sr + (d[0] as f32 / 255.) * inv) / out_a) * 255.)
            .round()
            .clamp(0., 255.) as u8;
        d[1] = (((sg + (d[1] as f32 / 255.) * inv) / out_a) * 255.)
            .round()
            .clamp(0., 255.) as u8;
        d[2] = (((sb + (d[2] as f32 / 255.) * inv) / out_a) * 255.)
            .round()
            .clamp(0., 255.) as u8;
        d[3] = (out_a * 255.).round().clamp(0., 255.) as u8;
    }
}

#[derive(Clone)]
pub struct Preview {
    pub name: String,
    pub path: String,
    pub body: String,
    pub(crate) kind: Option<String>,
    relic: Option<Relic>,
    potion: Option<Potion>,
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
static POTION: Icon = Icon::svg("potion", include_str!("../assets/potion.svg"));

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
            potion: None,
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
            potion: None,
            cost: String::new(),
            trim: "common",
            upgraded: false,
        }
    }

    pub(crate) fn potion(meta: &crate::potion::Meta, data: &serde_json::Value) -> Self {
        let mut raw = String::new();
        let mut rest = meta.template;
        while let Some(start) = rest.find('{') {
            raw.push_str(&rest[..start]);
            let Some(end) = rest[start..].find('}') else {
                raw.push_str(&rest[start..]);
                rest = "";
                break;
            };
            let token = &rest[start + 1..start + end];
            if token == "p" {
                raw.push_str(&meta.potency.to_string());
            } else if let Ok(index) = token.parse::<usize>()
                && let Some(part) = data["DESCRIPTIONS"]
                    .as_array()
                    .and_then(|parts| parts.get(index))
                    .and_then(serde_json::Value::as_str)
            {
                raw.push_str(part);
            }
            rest = &rest[start + end + 1..];
        }
        raw.push_str(rest);
        let mut keywords: Vec<_> = raw
            .split_whitespace()
            .filter_map(|word| word.strip_prefix("#y"))
            .map(|word| word.trim_end_matches(['.', ',', '!', ';', ':']).to_owned())
            .filter(|word| !word.is_empty())
            .collect();
        keywords.sort();
        keywords.dedup();
        let mut rarity = meta.rarity.to_owned();
        if let Some(first) = rarity.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        Self {
            name: data["NAME"].as_str().unwrap_or(meta.id).into(),
            path: format!("potions/{}", meta.id),
            body: clean(&raw),
            kind: None,
            relic: None,
            potion: Some(Potion {
                rarity,
                owner: meta.owner,
                keywords,
            }),
            cost: String::new(),
            trim: "common",
            upgraded: false,
        }
    }

    fn render(&self, s: &State, t: &Style, key: &str) -> El {
        let art = s.art.get(&self.path);
        if let Some(potion) = &self.potion {
            return potion.render(self, s, art, key);
        }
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
struct Potion {
    rarity: String,
    owner: Option<Hero>,
    keywords: Vec<String>,
}

impl Potion {
    fn render(&self, item: &Preview, s: &State, art: Option<&Pixels>, key: &str) -> El {
        let white = Color::srgb(0xf9f5ed);
        let shade = Color::srgb(0x1d2f2e);
        let accent = Color::srgb(0x9ae6f5);
        let label = |v: &str, size: f32, ink: Color| {
            rune::text(v.to_owned())
                .font(font(size))
                .color(ink)
                .w_full()
                .align(Align::Center)
                .wrap()
                .text_shadow(1., 1., 0., shade)
        };
        let owner = self.owner.map_or_else(
            || "Any Character".to_owned(),
            |hero| format!("{} Only", hero.name()),
        );
        let header = col()
            .w_full()
            .gap(2.)
            .child(label(&item.name, 22., white))
            .child(label(&format!("{} Potion", self.rarity), 14.5, accent).key("potion-rarity"))
            .child(label(&owner, 13.5, accent).key("potion-owner"));
        let frame = s.art.get("images/ui/event/imgFrame.png");
        let mut painting = el().key("potion-art").size(196., 196.).center();
        if let Some(img) = frame {
            painting = painting.child(el().size(196., 196.).pixels(img).absolute(0., 0.));
        }
        if let Some(img) = art {
            painting = painting.child(el().size(108., 108.).pixels(img).absolute(44., 44.));
        } else {
            painting = painting.child(icon(&POTION, 78.).color(white).absolute(59., 59.));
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
        let body = rune::rich(item.body.clone(), spans)
            .font(font(14.5))
            .color(white)
            .text_shadow(0., 1., 0., shade)
            .w_full()
            .wrap();
        col()
            .key("item-preview")
            .w(246.)
            .px(16.)
            .py(14.)
            .gap(8.)
            .fill(Color::srgb(0x3f6362))
            .border(1., Color::srgb(0x73918a))
            .radius(12.)
            .anchored(key, Side::Left, Align::Center, 10.)
            .child(header)
            .child(row().w_full().center().child(painting))
            .child(body)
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

pub fn on_scroll(s: &mut State, pos: rune::ScrollPos, tx: &mut rune::Tx) {
    if pos.source == rune::ScrollSource::None {
        tx.live_only();
        return;
    }
    let mut cleared = false;
    if let Some((key, _)) = &s.hover
        && !tx.is_hovered(key)
    {
        s.hover = None;
        cleared = true;
    }
    if matches!(
        pos.source,
        rune::ScrollSource::Direct | rune::ScrollSource::Momentum | rune::ScrollSource::EdgeReturn
    ) && s.focus_preview.is_some()
    {
        s.focus_preview = None;
        cleared = true;
    }
    if !cleared {
        tx.live_only();
    }
}

pub fn target(s: &State, item: El, key: String, preview: Preview) -> El {
    s.art.register_target(&key);
    let hover_key = key.clone();
    let hover = preview.clone();
    let focus_key = key.clone();
    let vis_key = key.clone();
    item.key(key)
        .label(&preview.name)
        .description(&preview.body)
        .focusable(true)
        .keyboard_focus_only()
        .hover_tracks_bounds()
        .on_hover_change(move |s: &mut State, enter, tx| {
            if enter {
                if tx.is_hovered(&hover_key) {
                    s.focus_preview = None;
                    s.hover = Some((hover_key.clone(), hover.clone()));
                } else if s.hover.as_ref().is_some_and(|(k, _)| k == &hover_key) {
                    s.hover = None;
                }
            } else if s
                .hover
                .as_ref()
                .is_some_and(|(k, _)| k == &hover_key || !tx.is_hovered(k))
            {
                s.hover = None;
            }
        })
        .on_focus_change(move |s: &mut State, focus, tx| {
            if focus && tx.focus_visible() {
                s.focus_preview = Some((focus_key.clone(), preview.clone()));
            } else if s
                .focus_preview
                .as_ref()
                .is_some_and(|(k, _)| k == &focus_key)
            {
                s.focus_preview = None;
            }
        })
        .on_visible(move |s: &mut State, visible, _| {
            if !visible {
                if s.hover.as_ref().is_some_and(|(k, _)| k == &vis_key) {
                    s.hover = None;
                }
                if s.focus_preview.as_ref().is_some_and(|(k, _)| k == &vis_key) {
                    s.focus_preview = None;
                }
            }
        })
}
pub fn overlay(root: El, s: &State, t: &Style) -> El {
    if !s.about
        && s.pending.is_none()
        && s.health.is_none()
        && s.plan.is_none()
        && s.journey
            .as_ref()
            .is_none_or(crate::journey::Page::preview_allowed)
        && s.note.is_none()
        && let Some((key, item)) = s.hover.as_ref().or(s.focus_preview.as_ref())
        && s.art.has_target(key)
    {
        let mut panel = item
            .render(s, t, key)
            .hover_passes_below()
            .wheel_passes_below();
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
    fn potion_preview_joins_potency_and_highlights_keywords() {
        let meta = crate::potion::lookup("AttackPotion").unwrap();
        assert_eq!(meta.rarity, "common");
        assert_eq!(meta.size, "card");
        assert_eq!(meta.owner, None);
        let preview = Preview::potion(
            &meta,
            &json!({
                "NAME": "Attack Potion",
                "DESCRIPTIONS": [
                    "Choose #b1 of #b3 random #yAttack cards to add to your hand, it costs #b0 this turn.",
                    "Choose #b1 of #b3 random #yAttack cards and add #b2 copies to their hand, they cost #b0 this turn."
                ]
            }),
        );
        assert_eq!(preview.name, "Attack Potion");
        assert_eq!(
            preview.body,
            "Choose 1 of 3 random Attack cards to add to your hand, it costs 0 this turn."
        );
        let details = preview.potion.unwrap();
        assert_eq!(details.rarity, "Common");
        assert_eq!(details.owner, None);
        assert_eq!(details.keywords, ["Attack"]);

        let fire = crate::potion::lookup("Fire Potion").unwrap();
        let preview = Preview::potion(
            &fire,
            &json!({"NAME": "Fire Potion", "DESCRIPTIONS": ["Deal #b", " damage."]}),
        );
        assert_eq!(preview.body, "Deal 20 damage.");
        assert_eq!(preview.potion.unwrap().owner, None);

        let speed = crate::potion::lookup("SpeedPotion").unwrap();
        let preview = Preview::potion(
            &speed,
            &json!({
                "NAME": "Speed Potion",
                "DESCRIPTIONS": [
                    "Gain #b",
                    " #yDexterity. At the end of your turn, lose #b",
                    " #yDexterity."
                ]
            }),
        );
        assert_eq!(
            preview.body,
            "Gain 5 Dexterity. At the end of your turn, lose 5 Dexterity."
        );
    }

    #[test]
    fn potion_metadata_has_complete_fields() {
        let mut ids = HashSet::new();
        for row in include_str!("../assets/potions.tsv").lines() {
            let fields: Vec<_> = row.split('\t').collect();
            assert_eq!(fields.len(), 9);
            assert!(ids.insert(fields[0]));
            assert!(matches!(fields[1], "common" | "uncommon" | "rare"));
            assert!(!fields[2].is_empty());
            for color in &fields[3..6] {
                assert_eq!(color.len(), 8);
                assert!(color.bytes().all(|b| b.is_ascii_hexdigit()));
            }
            assert!(matches!(
                fields[6],
                "shared" | "Ironclad" | "Silent" | "Defect" | "Watcher"
            ));
            assert!(fields[7].parse::<i64>().is_ok());
            assert!(!fields[8].is_empty());
        }
        assert!(crate::potion::lookup("AttackPotion").is_some());
        assert_eq!(
            crate::potion::lookup("BottledMiracle").unwrap().owner,
            Some(Hero::Watcher)
        );
    }

    #[test]
    #[ignore = "requires Slay the Spire installed or CAMPFIRE_GAME_PATH set"]
    fn potion_art_composes_from_installed_game() {
        let (_, game) = crate::paths().unwrap();
        let jar = game.join("desktop-1.0.jar");
        for id in ["AttackPotion", "Fire Potion", "Block Potion", "Ambrosia"] {
            let image = load(&jar, &format!("potions/{id}")).unwrap_or_else(|| panic!("{id}"));
            assert!(image.size().0 > 0 && image.size().1 > 0);
        }
        let names = crate::names::Names::load(&game);
        for id in ["AttackPotion", "Fire Potion", "SpeedPotion", "ElixirPotion"] {
            assert!(names.potion_preview(id).is_some(), "{id}");
        }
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
                    s,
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

    fn preview_fixture() -> rune::Runtime<State> {
        use crate::{App, AppSpec, Point, history, names, toast, view};
        use rune::Env;
        use serde_json::json;

        let size = (970., 690.);
        let mut rt = App::new(AppSpec {
            on_key: Some(history::key),
            poll: Some(toast::poll),
            ..AppSpec::new("Campfire", size, State::default, view)
        })
        .headless_runtime(size, Env::new(true, 1.));
        rt.state.set_names(names::Names::with_text(
            json!({
                "Strike_R": {"NAME": "Strike", "DESCRIPTION": "Deal !D! damage."},
                "Inflame": {"NAME": "Inflame", "DESCRIPTION": "Gain !M! Strength."},
                "Bludgeon": {"NAME": "Bludgeon", "DESCRIPTION": "Deal !D! damage."}
            }),
            json!({
                "Anchor": {
                    "NAME": "Anchor",
                    "DESCRIPTIONS": ["Start each combat with #b", " #yBlock."],
                    "FLAVOR": "Heavy."
                },
                "Ginger": {
                    "NAME": "Ginger",
                    "DESCRIPTIONS": ["You can no longer become Weakened."],
                    "FLAVOR": "Spicy."
                },
                "Nilry's Codex": {
                    "NAME": "Nilry's Codex",
                    "DESCRIPTIONS": ["At the end of each turn, you can choose 1 of 3 random cards to shuffle into your draw pile."],
                    "FLAVOR": "A book."
                }
            }),
        ));
        let mut cards = vec![json!({"id": "Strike_R"})];
        let mut relics = vec![json!("Anchor")];
        for floor in 1..=20 {
            if floor == 5 {
                relics.push(json!("Nilry's Codex"));
            } else if floor % 2 == 0 {
                cards.push(json!({"id": "Inflame"}));
            } else {
                cards.push(json!({"id": "Bludgeon"}));
            }
            rt.state.book.points.insert(
                0,
                Point {
                    id: format!("f{floor}"),
                    name: "IRONCLAD.autosave".into(),
                    date: floor as f64,
                    digest: String::new(),
                    state: json!({
                        "seed": 42,
                        "floor_num": floor,
                        "current_health": 70,
                        "max_health": 80,
                        "gold": 100 + floor * 10,
                        "cards": cards,
                        "relics": relics,
                    }),
                },
            );
        }
        rt.frame(0.);
        rt
    }

    fn open_floor_by_floor(rt: &mut rune::Runtime<State>) {
        rt.state.start_comparison("f1");
        rt.state.select("f20");
        rt.frame(0.1);
        rt.try_click("timeline").unwrap();
        rt.frame(0.2);
        rt.wheel(600., 400., -300.);
        rt.frame(0.2);
    }

    #[test]
    fn menu_panels_dismiss_and_suppress_previews() {
        let mut rt = preview_fixture();
        open_floor_by_floor(&mut rt);
        let (x, y) = rt.find("step-f5-false-0").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        let preview = rt.state.hover.clone().unwrap();
        rt.update(|s, tx| assert!(crate::about_menu_item().invoke(s, tx)));
        assert!(rt.state.hover.is_none());
        rt.pointer_move(5., 5.);
        // A late focus event must not expose the preview through the dialog.
        rt.update(|s, _| s.focus_preview = Some(preview.clone()));
        rt.frame(0.1);
        assert!(rt.find("about-dialog").is_some());
        assert!(rt.find("item-preview").is_none());
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        rt.frame(0.1);
        assert!(!rt.state.about);
        assert!(rt.state.focus_preview.is_none());
        assert!(rt.find("item-preview").is_none());

        let (sender, receiver) = std::sync::mpsc::channel();
        rt.state.tx = Some(sender);
        let menu = crate::file_menu_items();
        let open_history = menu
            .iter()
            .find(|item| !item.is_separator() && item.item_id() == "open-run-history")
            .expect("Open Run History menu item");
        let export = menu
            .iter()
            .find(|item| !item.is_separator() && item.item_id() == "export-run")
            .expect("Export menu item");
        let capture = menu
            .iter()
            .find(|item| !item.is_separator() && item.item_id() == "capture-recovery")
            .expect("Capture & Recovery menu item");

        rt.update(|s, _| s.focus_preview = Some(preview.clone()));
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.update(|s, tx| assert!(open_history.invoke(s, tx)));
        assert!(rt.state.focus_preview.is_none());
        assert!(rt.state.journey.is_some());
        assert!(rt.file_dialog().is_some());
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());
        rt.state.journey = None;

        open_floor_by_floor(&mut rt);
        rt.update(|s, _| s.focus_preview = Some(preview.clone()));
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.update(|s, tx| assert!(export.invoke(s, tx)));
        assert!(rt.state.focus_preview.is_none());
        assert!(rt.state.journey.is_some());
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());
        rt.state.journey = None;

        open_floor_by_floor(&mut rt);
        rt.update(|s, _| s.focus_preview = Some(preview));
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(matches!(receiver.try_recv(), Ok(crate::Job::Health)));
        assert!(rt.state.focus_preview.is_none());
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());
    }

    #[test]
    fn comparison_floor_by_floor_relic_and_card_preview_dismissal() {
        let mut rt = preview_fixture();
        open_floor_by_floor(&mut rt);

        // Intended hover works for both Nilry's Codex (relic) and a card row,
        // and Nilry's Codex spans across sidebar and main as anchored left.
        for key in ["step-f5-false-0", "step-f4-true-0"] {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.1);
            let ([px, _py, pw, ph], _) = rt.presented("item-preview").unwrap();
            assert!(pw > 0. && ph > 0.);
            if key == "step-f5-false-0" {
                assert!(px < crate::SIDEBAR_WIDTH && px + pw > crate::SIDEBAR_WIDTH);
            }

            // Clicking the hovered item must not latch focus_preview when moving away.
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            rt.pointer_move(5., 5.);
            rt.frame(0.1);
            assert!(rt.state.hover.is_none());
            assert!(rt.state.focus_preview.is_none());
            assert!(rt.find("item-preview").is_none());

            // Pressing and dragging off bounds dismisses hover before release.
            rt.pointer_move(x, y);
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_some());
            rt.pointer_down(x, y);
            rt.frame(0.05);
            rt.pointer_move(5., 5.);
            rt.frame(0.05);
            assert!(rt.state.hover.is_none());
            assert!(rt.find("item-preview").is_none());
            rt.pointer_leave();
            rt.pointer_up(5., 5.);
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_none());

            // Wheel scrolling over the floating preview passes through to the comparison list
            // and dismisses hover once the item moves away from the pointer.
            rt.pointer_move(x, y);
            rt.frame(0.1);
            let ([ox, oy, ow, oh], _) = rt.presented("item-preview").unwrap();
            let over_main_x = (ox + ow - 10.).max(crate::SIDEBAR_WIDTH + 10.);
            let over_main_y = oy + oh * 0.5;
            let (_, before_y) = rt.scroll_offset_f64("diff-scroll-f1-f20").unwrap();
            rt.wheel(over_main_x, over_main_y, -180.);
            rt.frame(0.05);
            rt.frame(0.05);
            let (_, after_y) = rt.scroll_offset_f64("diff-scroll-f1-f20").unwrap();
            assert!(after_y > before_y + 100., "{before_y} -> {after_y}");
            assert!(rt.state.hover.is_none());
            assert!(rt.find("item-preview").is_none());

            // Scroll back to baseline for the next check.
            rt.update(|_, tx| tx.scroll_to_instant("diff-scroll-f1-f20", 0., 300.));
            rt.frame(0.1);
            rt.frame(0.1);
        }

        // Fast multi-item sweep off the list leaves no preview open.
        let (x1, y1) = rt.find("step-f5-false-0").unwrap();
        let (x2, y2) = rt.find("step-f4-true-0").unwrap();
        rt.pointer_move(x1, y1);
        rt.pointer_move(x2, y2);
        rt.pointer_move(5., 5.);
        rt.frame(0.1);
        assert!(rt.state.hover.is_none());
        assert!(rt.find("item-preview").is_none());

        // Trackpad phased scroll under a stationary pointer dismisses hover.
        rt.pointer_move(x1, y1);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.wheel_began();
        rt.wheel_xy(x1, y1, 0., -240.);
        rt.frame(0.016);
        rt.wheel_ended();
        rt.frame(0.05);
        rt.frame(0.05);
        assert!(rt.state.hover.is_none());
        assert!(rt.find("item-preview").is_none());

        // Leaving the window and losing window focus both dismiss the preview.
        rt.update(|_, tx| tx.scroll_to_instant("diff-scroll-f1-f20", 0., 300.));
        rt.frame(0.1);
        let (x1, y1) = rt.find("step-f5-false-0").unwrap();
        rt.pointer_move(x1, y1);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.pointer_leave();
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());

        rt.pointer_move(x1, y1);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.window_focus(false);
        rt.frame(0.1);
        assert!(rt.state.hover.is_none());
        assert!(rt.find("item-preview").is_none());

        // Late art arrival does not resurrect a dismissed preview, while it still populates
        // an actively hovered preview.
        rt.update(|s, _| {
            s.art.insert(
                "images/largeRelics/codex.png".into(),
                rune::Pixels::from_rgba(2, 2, vec![255; 16]),
            );
        });
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());

        rt.window_focus(true);
        rt.pointer_move(x1, y1);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.update(|s, _| {
            s.art.insert(
                "images/ui/relicFrameSpecial.png".into(),
                rune::Pixels::from_rgba(2, 2, vec![255; 16]),
            );
        });
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());

        // Switching views clears and suppresses previews cleanly.
        rt.try_click("net-changes").unwrap();
        rt.frame(0.1);
        assert!(rt.state.hover.is_none());
        assert!(rt.find("item-preview").is_none());

        rt.try_click("timeline").unwrap();
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());

        // Background health overlay hides any preview immediately without unresolved anchors.
        rt.update(|_, tx| tx.scroll_to_instant("diff-scroll-f1-f20", 0., 300.));
        rt.frame(0.1);
        let (x1, y1) = rt.find("step-f5-false-0").unwrap();
        rt.pointer_move(x1, y1);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.update(|s, _| {
            s.health = Some(crate::restore::Health {
                last_scan: None,
                last_success: None,
                game: None,
                warnings: vec![],
                copies: vec![],
            });
        });
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());
        assert!(rt.overflow_warnings().is_empty());
    }

    #[test]
    fn keyboard_focus_preview_dismisses_on_scroll_blur_and_pointer_hover() {
        let mut rt = preview_fixture();
        open_floor_by_floor(&mut rt);
        rt.pointer_move(5., 5.);
        rt.frame(0.1);

        let key = "step-f5-false-0";
        rt.update(|_, tx| tx.focus(key, true));
        rt.frame(0.1);
        assert_eq!(
            rt.state.focus_preview.as_ref().map(|(k, _)| k.as_str()),
            Some(key)
        );
        assert!(rt.find("item-preview").is_some());

        // User wheel scroll dismisses the keyboard-focused preview.
        rt.wheel(500., 400., -300.);
        rt.frame(0.1);
        rt.frame(0.1);
        assert!(rt.state.focus_preview.is_none());
        assert!(rt.find("item-preview").is_none());

        // Programmatic scroll that carries a focused item offscreen also dismisses via on_visible.
        rt.update(|_, tx| {
            tx.blur();
            tx.scroll_to_instant("diff-scroll-f1-f20", 0., 300.);
        });
        rt.frame(0.1);
        rt.update(|_, tx| tx.focus(key, true));
        rt.frame(0.1);
        assert_eq!(
            rt.state.focus_preview.as_ref().map(|(k, _)| k.as_str()),
            Some(key)
        );
        assert!(rt.find("item-preview").is_some());
        rt.update(|_, tx| tx.scroll_to_instant("diff-scroll-f1-f20", 0., 900.));
        rt.frame(0.1);
        rt.frame(0.1);
        assert!(rt.state.focus_preview.is_none());
        assert!(rt.find("item-preview").is_none());

        // Window blur dismisses keyboard focus preview.
        rt.update(|_, tx| {
            tx.blur();
            tx.scroll_to_instant("diff-scroll-f1-f20", 0., 300.);
        });
        rt.frame(0.1);
        rt.update(|_, tx| tx.focus(key, true));
        rt.frame(0.1);
        assert_eq!(
            rt.state.focus_preview.as_ref().map(|(k, _)| k.as_str()),
            Some(key)
        );
        assert!(rt.find("item-preview").is_some());
        rt.window_focus(false);
        rt.frame(0.1);
        assert!(rt.state.focus_preview.is_none());
        assert!(rt.find("item-preview").is_none());

        // Switching from keyboard focus to pointer hover and leaving does not resurrect focus_preview.
        rt.window_focus(true);
        rt.update(|_, tx| tx.blur());
        rt.frame(0.05);
        rt.update(|_, tx| tx.focus(key, true));
        rt.frame(0.1);
        assert_eq!(
            rt.state.focus_preview.as_ref().map(|(k, _)| k.as_str()),
            Some(key)
        );
        assert!(rt.find("item-preview").is_some());
        let (cx, cy) = rt.find("step-f4-true-0").unwrap();
        rt.pointer_move(cx, cy);
        rt.frame(0.1);
        assert_eq!(
            rt.state.hover.as_ref().map(|(k, _)| k.as_str()),
            Some("step-f4-true-0")
        );
        assert!(rt.state.focus_preview.is_none());
        rt.pointer_move(5., 5.);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());
    }

    #[test]
    fn deck_detail_and_comparison_changes_cards_and_relics_dismiss_cleanly() {
        let mut rt = preview_fixture();
        // Give Anchor art so both pixel-icon and fallback-label relic targets are exercised.
        rt.state.art.insert(
            "images/relics/anchor.png".into(),
            rune::Pixels::from_rgba(2, 2, vec![255; 16]),
        );
        rt.frame(0.1);

        // Detail view: illustrated deck cards and both relic target variants.
        for key in ["card-Strike_R-0", "relic-0-Anchor", "relic-1-Nilry's Codex"] {
            rt.update(|_, tx| tx.scroll_into_view(key));
            rt.frame(0.2);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_some(), "{key}");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            rt.pointer_move(5., 5.);
            rt.frame(0.1);
            assert!(rt.state.hover.is_none(), "{key}");
            assert!(rt.state.focus_preview.is_none(), "{key}");
            assert!(rt.find("item-preview").is_none(), "{key}");
        }

        // Switching deck list -> grid while hovered clears preview cleanly.
        rt.update(|_, tx| tx.scroll_to_instant("deck-f20", 0., 0.));
        rt.frame(0.1);
        let (x, y) = rt.find("card-Strike_R-0").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_some());
        rt.try_click("deck-grid").unwrap();
        rt.frame(0.1);
        assert!(rt.find("item-preview").is_none());
        rt.try_click("deck-list").unwrap();
        rt.frame(0.1);

        // Comparison Changes surface: cards and relics.
        rt.state.start_comparison("f1");
        rt.state.select("f20");
        rt.frame(0.2);
        for key in ["diff-Deck-0-to", "diff-Relics-0-to"] {
            rt.update(|_, tx| tx.scroll_into_view(key));
            rt.frame(0.2);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_some(), "{key}");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.1);
            rt.pointer_move(5., 5.);
            rt.frame(0.1);
            assert!(rt.state.hover.is_none(), "{key}");
            assert!(rt.state.focus_preview.is_none(), "{key}");
            assert!(rt.find("item-preview").is_none(), "{key}");
        }
        assert!(rt.overflow_warnings().is_empty());
    }
}

#[cfg(test)]
mod characters;
