use crate::{El, Hero, Point, State, Style, col, el, floor, hero, line, preview, row, stage};
use rune::{Align, ScrollSpec, icon};
use std::collections::BTreeMap;

impl State {
    pub fn start_comparison(&mut self, id: &str) {
        self.select(id);
        self.compare_from = false;
        self.compare_gold = false;
        self.show_timeline = false;
        self.baseline = Some(id.into());
    }
    pub fn active_id(&self) -> &str {
        if self.compare_from
            && let Some(id) = &self.baseline
        {
            id
        } else {
            &self.selected
        }
    }
    pub fn choose_endpoint(&mut self, id: &str) {
        let Some(from) = &self.baseline else {
            self.select(id);
            return;
        };
        if self.compare_from && from == &self.selected {
            self.start_comparison(id);
            return;
        }
        let fixed = if self.compare_from {
            &self.selected
        } else {
            from
        };
        if fixed == id {
            return;
        }
        let find = |id: &str| self.book.points.iter().find(|p| p.id == id);
        let (Some(new), Some(old)) = (find(id), find(fixed)) else {
            return;
        };
        self.compare_from = new.capture_order(old).is_lt();
        let (a, b) = if self.compare_from {
            (new, old)
        } else {
            (old, new)
        };
        self.baseline = Some(a.id.clone());
        let to = b.id.clone();
        self.select(&to);
    }
    pub fn end_comparison(&mut self) {
        if self.compare_from {
            self.selected = self.active_id().to_owned();
        }
        self.compare_from = false;
        if self.baseline.take().is_some() {
            self.clear_preview();
            if self
                .history()
                .selected
                .is_none_or(|p| p.id != self.selected)
            {
                self.selected.clear();
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Ord, PartialOrd)]
struct Item {
    id: String,
    misc: i64,
}
impl std::ops::Deref for Item {
    type Target = str;
    fn deref(&self) -> &str {
        &self.id
    }
}
#[derive(Debug, PartialEq)]
struct Change {
    before: Option<Item>,
    after: Option<Item>,
    copies: usize,
}

fn items(p: &Point, deck: bool) -> Vec<Item> {
    if deck {
        p.cards()
            .into_iter()
            .enumerate()
            .map(|(i, id)| Item {
                id,
                misc: p.state["cards"][i]["misc"].as_i64().unwrap_or(0),
            })
            .collect()
    } else {
        p.state["relics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                v.as_str().map(|id| Item {
                    id: id.into(),
                    misc: 0,
                })
            })
            .collect()
    }
}

fn rank(id: &str) -> u32 {
    id.split_once('+')
        .map_or(0, |(_, n)| n.parse().unwrap_or(1))
}

// Cancel identical copies first. Pair the remaining ranks of the same card
// in either direction so swapping the two checkpoints reverses the diff.
fn changes(a: &Point, b: &Point, deck: bool) -> Vec<Change> {
    let mut groups: BTreeMap<String, [Vec<Item>; 2]> = BTreeMap::new();
    for (side, p) in [a, b].into_iter().enumerate() {
        for id in items(p, deck) {
            let base = if deck {
                id.split('+').next().unwrap_or(&id)
            } else {
                &id
            };
            groups.entry(base.into()).or_default()[side].push(id);
        }
    }
    let mut out = Vec::new();
    for (_, [mut before, mut after]) in groups {
        before.retain(|id| {
            if let Some(i) = after.iter().position(|other| other == id) {
                after.swap_remove(i);
                false
            } else {
                true
            }
        });
        before.sort_by_key(|v| (rank(v), v.misc));
        after.sort_by_key(|v| (rank(v), v.misc));
        let mut counts = BTreeMap::new();
        for i in 0..before.len().max(after.len()) {
            *counts
                .entry((before.get(i).cloned(), after.get(i).cloned()))
                .or_insert(0) += 1;
        }
        for ((before, after), copies) in counts {
            out.push(Change {
                before,
                after,
                copies,
            });
        }
    }
    out
}

fn extract_card(v: &serde_json::Value) -> (&str, i64, i64) {
    let Some(obj) = v.as_object() else {
        return ("?", 0, 0);
    };
    let mut title = None;
    let mut id = None;
    let mut upgrades = 0i64;
    let mut misc = 0i64;
    for (k, val) in obj {
        match k.as_str() {
            "title" => title = val.as_str(),
            "id" => id = val.as_str(),
            "upgrades" => upgrades = val.as_i64().unwrap_or(0),
            "misc" => misc = val.as_i64().unwrap_or(0),
            _ => {}
        }
    }
    (title.or(id).unwrap_or("?"), upgrades, misc)
}

fn format_card(raw_id: &str, upgrades: i64) -> String {
    match upgrades {
        0 => raw_id.to_owned(),
        1 => format!("{raw_id}+"),
        n => format!("{raw_id}+{n}"),
    }
}

fn card_raw_matches(raw_id: &str, upgrades: i64, term: &str) -> bool {
    let search_suffix = match upgrades {
        0 => false,
        1 => term.contains('+'),
        _ => term
            .bytes()
            .any(|b| b == b'+' || b == b'-' || b.is_ascii_digit()),
    };
    if search_suffix {
        crate::names::contains_lower(&format_card(raw_id, upgrades), term)
    } else {
        crate::names::contains_lower(raw_id, term)
    }
}

fn card_matches_term(s: &State, raw_id: &str, upgrades: i64, term: &str) -> bool {
    card_raw_matches(raw_id, upgrades, term) || s.names.card_matches_lower(raw_id, upgrades, term)
}

fn card_rank(raw_id: &str, upgrades: i64) -> u32 {
    if !raw_id.contains('+') {
        match upgrades {
            0 => 0,
            1 => 1,
            n if n > 0 && n <= u32::MAX as i64 => n as u32,
            _ => 1,
        }
    } else {
        rank(&format_card(raw_id, upgrades))
    }
}

fn matches_relic_change(s: &State, a: &Point, b: &Point, kind: &str, term: &str) -> bool {
    if !matches!(kind, "gained" | "lost") {
        return false;
    }
    let relics_a = a.state["relics"].as_array();
    let relics_b = b.state["relics"].as_array();
    if relics_a == relics_b {
        return false;
    }
    let slice_a = relics_a.map_or(&[][..], Vec::as_slice);
    let slice_b = relics_b.map_or(&[][..], Vec::as_slice);
    let target = if kind == "gained" { slice_b } else { slice_a };
    let mut checked: Vec<&str> = Vec::new();
    for v in target {
        let Some(id) = v.as_str() else {
            continue;
        };
        if !crate::names::contains_lower(id, term) && !s.names.relic_matches_lower(id, term) {
            continue;
        }
        if checked.contains(&id) {
            continue;
        }
        checked.push(id);
        let count_a = slice_a.iter().filter(|x| x.as_str() == Some(id)).count();
        let count_b = slice_b.iter().filter(|x| x.as_str() == Some(id)).count();
        if (kind == "gained" && count_b > count_a) || (kind == "lost" && count_a > count_b) {
            return true;
        }
    }
    false
}

fn matches_card_change(s: &State, a: &Point, b: &Point, kind: &str, term: &str) -> bool {
    let cards_a = a.state["cards"].as_array();
    let cards_b = b.state["cards"].as_array();
    if cards_a == cards_b {
        return false;
    }
    let slice_a = cards_a.map_or(&[][..], Vec::as_slice);
    let slice_b = cards_b.map_or(&[][..], Vec::as_slice);
    let target = if kind == "lost" { slice_a } else { slice_b };
    let mut checked_bases: Vec<&str> = Vec::new();
    for v in target {
        let (raw_id, upgrades, _) = extract_card(v);
        if !card_matches_term(s, raw_id, upgrades, term) {
            continue;
        }
        let base = raw_id.split('+').next().unwrap_or(raw_id);
        if checked_bases.contains(&base) {
            continue;
        }
        checked_bases.push(base);

        // Diff only cards belonging to this base group, matching `changes(a, b, true)` exactly.
        let mut has_plus_in_raw = raw_id.contains('+');
        let mut before: Vec<(&str, i64, i64, u32)> = Vec::new();
        for va in slice_a {
            let (id, up, misc) = extract_card(va);
            if id.split('+').next().unwrap_or(id) == base {
                has_plus_in_raw |= id.contains('+');
                before.push((id, up, misc, card_rank(id, up)));
            }
        }
        let mut after: Vec<(&str, i64, i64, u32)> = Vec::new();
        for vb in slice_b {
            let (id, up, misc) = extract_card(vb);
            if id.split('+').next().unwrap_or(id) == base {
                has_plus_in_raw |= id.contains('+');
                after.push((id, up, misc, card_rank(id, up)));
            }
        }

        if has_plus_in_raw {
            // Exact fallback for rare card IDs containing '+'.
            let mut before_items: Vec<Item> = before
                .iter()
                .map(|&(id, up, misc, _)| Item {
                    id: format_card(id, up),
                    misc,
                })
                .collect();
            let mut after_items: Vec<Item> = after
                .iter()
                .map(|&(id, up, misc, _)| Item {
                    id: format_card(id, up),
                    misc,
                })
                .collect();
            before_items.retain(|item| {
                if let Some(i) = after_items.iter().position(|other| other == item) {
                    after_items.swap_remove(i);
                    false
                } else {
                    true
                }
            });
            before_items.sort_by_key(|v| (rank(v), v.misc));
            after_items.sort_by_key(|v| (rank(v), v.misc));
            for i in 0..before_items.len().max(after_items.len()) {
                let item = match (kind, before_items.get(i), after_items.get(i)) {
                    ("gained", None, Some(y)) => y,
                    ("lost", Some(x), None) => x,
                    ("upgraded", Some(x), Some(y)) if rank(x) < rank(y) => y,
                    ("value", Some(x), Some(y)) if x.misc != y.misc => y,
                    _ => continue,
                };
                if item.to_lowercase().contains(term)
                    || s.names.card(item).to_lowercase().contains(term)
                {
                    return true;
                }
            }
            continue;
        }

        // Fast zero-allocation diff when raw IDs contain no '+'.
        before.retain(|&(id, up, misc, _)| {
            if let Some(i) = after
                .iter()
                .position(|&(oid, oup, omisc, _)| oid == id && oup == up && omisc == misc)
            {
                after.swap_remove(i);
                false
            } else {
                true
            }
        });
        before.sort_by_key(|&(_, _, misc, r)| (r, misc));
        after.sort_by_key(|&(_, _, misc, r)| (r, misc));
        for i in 0..before.len().max(after.len()) {
            let matched = match (kind, before.get(i), after.get(i)) {
                ("gained", None, Some(&(id, up, _, _))) => card_matches_term(s, id, up, term),
                ("lost", Some(&(id, up, _, _)), None) => card_matches_term(s, id, up, term),
                ("upgraded", Some(&(_, _, _, rx)), Some(&(id, up, _, ry))) if rx < ry => {
                    card_matches_term(s, id, up, term)
                }
                ("value", Some(&(_, _, mx, _)), Some(&(id, up, my, _))) if mx != my => {
                    card_matches_term(s, id, up, term)
                }
                _ => false,
            };
            if matched {
                return true;
            }
        }
    }
    false
}

pub fn matches_change(s: &State, a: &Point, b: &Point, kind: &str, term: &str) -> bool {
    if matches!(kind, "hp" | "gold") {
        let field = if kind == "hp" {
            "current_health"
        } else {
            "gold"
        };
        return match (
            a.state[field].as_i64(),
            b.state[field].as_i64(),
            term.parse::<i64>(),
        ) {
            (Some(x), Some(y), Ok(n)) => y.checked_sub(x) == Some(n),
            _ => false,
        };
    }
    matches_card_change(s, a, b, kind, term) || matches_relic_change(s, a, b, kind, term)
}

fn cell(node: El) -> El {
    node.grow(1.).w(0.)
}
const MIDDLE: f32 = 132.;
fn comparison_row() -> El {
    row().w_full().center_y().gap(6.).px(8.).radius(5.)
}
fn endpoint(s: &State, t: &Style, p: &Point, label: &str) -> El {
    let character = Hero::parse(&p.name).map(|v| v.0);
    let shade = character.map_or(t.gold, |h| h.color(t.dark));
    let mut content = col()
        .gap(5.)
        .child(
            row()
                .center_y()
                .w_full()
                .gap(9.)
                .child(s.avatar(character, 38.))
                .child(cell(
                    col()
                        .gap(2.)
                        .child(line(label, 12., 550., t.secondary))
                        .child(line(hero(p), 14., 650., shade).w_full().wrap()),
                )),
        )
        .child(line(floor(p), 18., 700., t.ink).w_full().wrap())
        .child(t.sub(stage(p)))
        .child(t.sub(p.when()).w_full().wrap())
        .child(
            t.sub(format!(
                "A{}  ·  {}",
                p.state["ascension_level"].as_i64().unwrap_or(0),
                p.seed()
            ))
            .w_full()
            .wrap_anywhere(),
        );
    let label = s.book.label(p);
    if !label.is_empty() {
        content = content.child(line(label, 12., 500., t.gold).wrap_anywhere().w_full());
    }
    cell(content)
}

fn starter(s: &State, p: &Point) -> El {
    let hero = Hero::parse(&p.name).map(|v| v.0);
    let id = match hero {
        Some(Hero::Ironclad) => "Burning Blood",
        Some(Hero::Silent) => "Ring of the Snake",
        Some(Hero::Watcher) => "PureWater",
        Some(Hero::Defect) => "Cracked Core",
        None => return s.avatar(None, 18.),
    };
    if let Some(img) = s
        .names
        .relic_info
        .get(id)
        .and_then(|info| s.art.get(&info.path))
    {
        el().size(20., 20.)
            .child(el().size(30., 30.).absolute(-5., -5.).pixels(img))
    } else {
        s.avatar(hero, 20.)
    }
}
fn delta(t: &Style, d: i64) -> El {
    let (text, color) = if d == 0 {
        ("—".into(), t.secondary)
    } else {
        (format!("{d:+}"), if d > 0 { t.upgrade } else { t.health })
    };
    line(text, 14., 650., color)
}
fn stats(s: &State, t: &Style, a: &Point, b: &Point) -> El {
    let column = |node: El| cell(row().center_y().child(el().grow(1.)).child(node));
    let title =
        |label: &str, p: &Point| column(t.sub(format!("{label}  {}", p.state["floor_num"])));
    let mut table = col().w_full().child(
        comparison_row()
            .h(26.)
            .child(t.sub("Run stats").w(MIDDLE))
            .child(title("From", a))
            .child(title("To", b))
            .child(column(t.sub("Change"))),
    );
    let split = Hero::parse(&a.name).map(|v| v.0) != Hero::parse(&b.name).map(|v| v.0);
    for (field, title, symbol) in [
        ("current_health", "HP", Some(&crate::HEART)),
        ("max_health", "Max HP", Some(&crate::HEART)),
        ("gold", "Gold", Some(&crate::COIN)),
        ("cards", "Cards", Some(&crate::CARDS)),
        ("relics", "Relics", None),
    ] {
        let value = |p: &Point| {
            p.state[field]
                .as_i64()
                .or_else(|| p.state[field].as_array().map(|v| v.len() as i64))
        };
        let (Some(x), Some(y)) = (value(a), value(b)) else {
            continue;
        };
        if field == "max_health" && x == y {
            continue;
        }
        let mut label = row().w(MIDDLE).gap(8.).center_y();
        if let Some(sym) = symbol {
            label = label.child(icon(sym, 18.))
        } else if !split {
            label = label.child(starter(s, a))
        }
        let number = |v: i64, p: &Point, bold: bool| {
            let text = if field == "current_health" && p.state["max_health"].is_number() {
                format!("{v} / {}", p.state["max_health"])
            } else {
                v.to_string()
            };
            let mut content = row().gap(6.).center_y();
            if split && field == "relics" {
                content = content.child(starter(s, p))
            }
            column(content.child(line(
                text,
                14.,
                if bold { 650. } else { 500. },
                if bold { t.ink } else { t.secondary },
            )))
        };
        table = table.child(t.divider()).child(
            comparison_row()
                .key(format!("metric-{field}"))
                .h(31.)
                .child(label.child(line(title, 13., 550., t.ink)))
                .child(number(x, a, false))
                .child(number(y, b, true))
                .child(column(delta(t, y - x))),
        );
    }
    table
}

fn timeline(s: &State, t: &Style, points: &[&Point]) -> El {
    let mut list = col().gap(10.).w_full().key("floor-list");
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let mut header = row()
            .w_full()
            .gap(8.)
            .center_y()
            .child(line(floor(b), 14., 650., t.ink).shrink().wrap())
            .child(t.sub(stage(b)))
            .child(el().grow(1.));
        for (field, sym) in [("current_health", &crate::HEART), ("gold", &crate::COIN)] {
            if let (Some(x), Some(y)) = (a.state[field].as_i64(), b.state[field].as_i64())
                && x != y
            {
                header = header.child(icon(sym, 16.)).child(delta(t, y - x));
            }
        }
        list = list.child(t.divider()).child(header);
        for deck in [true, false] {
            for (i, c) in changes(a, b, deck).iter().enumerate() {
                let (action, id) = match (&c.before, &c.after) {
                    (None, Some(id)) => ("Added", id),
                    (Some(id), None) => ("Removed", id),
                    (Some(x), Some(y)) => (
                        if x.id == y.id {
                            "Value changed"
                        } else if rank(x) < rank(y) {
                            "Upgraded"
                        } else {
                            "Lower rank"
                        },
                        y,
                    ),
                    _ => continue,
                };
                list = list.child(
                    row()
                        .w_full()
                        .center_y()
                        .child(t.sub(action).w(95.))
                        .child(entry(
                            s,
                            t,
                            deck,
                            Some(id),
                            c.copies,
                            format!("step-{}-{deck}-{i}", b.id),
                        ))
                        .child(el().grow(1.)),
                );
            }
        }
    }
    list
}

fn entry(s: &State, t: &Style, deck: bool, id: Option<&Item>, copies: usize, key: String) -> El {
    let Some(id) = id else {
        return cell(line("—", 13., 400., t.secondary).align(Align::Center));
    };
    let mut node = row().gap(6.).center().py(4.).radius(4.);
    let (name, info) = if deck {
        let mut name = s.names.card(id);
        if id.misc != 0
            || matches!(
                id.split('+').next(),
                Some("RitualDagger" | "Genetic Algorithm")
            )
        {
            name.push_str(&format!(" · {}", id.misc));
        }
        (name, s.names.preview(id, id.misc))
    } else {
        let info = s.names.relic_info.get(id.id.as_str()).cloned();
        if let Some(image) = info.as_ref().and_then(|v| s.art.get(&v.path)) {
            node = node.child(el().size(30., 30.).pixels(image));
        } else {
            node = node.child(icon(&crate::RELIC, 22.));
        }
        (s.names.relic(id).to_owned(), info)
    };
    let name = if copies > 1 {
        format!("{name} ×{copies}")
    } else {
        name
    };
    node = node.child(
        line(
            name,
            13.,
            600.,
            if deck && rank(id) > 0 {
                t.upgrade
            } else {
                t.ink
            },
        )
        .align(Align::Center)
        .shrink()
        .wrap_anywhere(),
    );
    if let Some(info) = info {
        node = preview::target(s, node.hover(t.control), key, info);
    }
    cell(node)
}

fn change_label(
    s: &State,
    a: &Point,
    b: &Point,
    c: &Change,
    t: &Style,
) -> (&'static str, rune::Color) {
    if matches!((&c.before,&c.after),(Some(x),Some(y)) if x.id==y.id) {
        ("Saved value", t.gold)
    } else if crate::history::Run::of(s, a) != crate::history::Run::of(s, b) {
        match (&c.before, &c.after) {
            (None, _) => ("Extra in To", t.secondary),
            (_, None) => ("Extra in From", t.secondary),
            _ => ("Different rank", t.gold),
        }
    } else {
        match (&c.before, &c.after) {
            (None, _) => ("Added", t.upgrade),
            (_, None) => ("Removed", t.health),
            (Some(x), Some(y)) if rank(x) < rank(y) => ("Upgraded", t.gold),
            _ => ("Lower rank", t.secondary),
        }
    }
}

fn section(s: &State, t: &Style, a: &Point, b: &Point, deck: bool) -> El {
    let name = if deck { "Deck" } else { "Relics" };
    let mut diff = changes(a, b, deck);
    diff.sort_by_key(|c| {
        let id = c.after.as_ref().or(c.before.as_ref()).unwrap();
        if deck {
            s.names.card(id)
        } else {
            s.names.relic(id).to_owned()
        }
    });
    let mut section = col().w_full().gap(6.).child(line(name, 17., 700., t.ink));
    if diff.is_empty() {
        return section.child(t.sub("No changes"));
    }
    for (i, c) in diff.iter().enumerate() {
        let (label, ink) = change_label(s, a, b, c, t);
        let key = format!("diff-{name}-{i}");
        section = section.child(
            comparison_row()
                .key(key.clone())
                .py(4.)
                .fill(t.tile)
                .child(entry(
                    s,
                    t,
                    deck,
                    c.before.as_ref(),
                    c.copies,
                    format!("{key}-from"),
                ))
                .child(line(label, 12., 650., ink).align(Align::Center).w(MIDDLE))
                .child(entry(
                    s,
                    t,
                    deck,
                    c.after.as_ref(),
                    c.copies,
                    format!("{key}-to"),
                )),
        );
    }
    section
}

pub fn view(s: &State, t: &Style, from: &Point, to: Option<&Point>, width: f32) -> El {
    let mut header = row().w_full().gap(20.).child(endpoint(s, t, from, "From"));
    let mut body = col().w_full().padding(22.).gap(15.);
    if let Some(to) = to {
        let points = crate::graph::series(s, from, to);
        if points.is_empty() {
            header = header.child(endpoint(s, t, to, "To"));
            body = body
                .child(line("Different runs", 20., 700., t.ink).key("different-runs"))
                .child(header);
        } else {
            body = body.child(crate::graph::graph(s, t, &points, width - 44.));
        }
        body = body.child(stats(s, t, from, to)).child(t.divider());
        if points.len() > 2 {
            body = body.child(
                row()
                    .gap(4.)
                    .child(crate::graph::toggle(
                        t,
                        "net-changes",
                        "Changes",
                        !s.show_timeline,
                        |s| {
                            s.show_timeline = false;
                            s.clear_preview();
                        },
                    ))
                    .child(crate::graph::toggle(
                        t,
                        "timeline",
                        "Floor by floor",
                        s.show_timeline,
                        |s| {
                            s.show_timeline = true;
                            s.clear_preview();
                        },
                    )),
            );
        }
        if points.len() > 2 && s.show_timeline {
            body = body.child(timeline(s, t, &points));
        } else {
            body = body
                .child(section(s, t, from, to, true))
                .child(t.divider())
                .child(section(s, t, from, to, false));
        }
    } else {
        body=body.child(header).child(t.divider()).child(line("Choose a second checkpoint",18.,650.,t.ink))
            .child(line("Select another checkpoint in History or Archived. You can search or switch characters without losing the first checkpoint.",14.,400.,t.secondary).w_full().wrap());
    }
    let key = format!("diff-scroll-{}-{}", from.id, to.map_or("", |p| &p.id));
    col().key("comparison").grow(1.).w(0.).h_full().child(
        col()
            .key(key)
            .w_full()
            .grow(1.)
            .shrink()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset_state(preview::on_scroll)
            .child(body),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn matches_change_matches_reference_across_all_kinds() {
        let mut s = State::default();
        s.set_names(crate::names::Names::with_text(
            json!({
                "Strike_R": {"NAME": "Strike"},
                "Adaptation": {"NAME": "Rushdown"},
                "RitualDagger": {"NAME": "Ritual Dagger"},
                "Genetic Algorithm": {"NAME": "Genetic Algorithm"},
                "Searing Blow": {"NAME": "Searing Blow"},
                "Bash": {"NAME": "Bash"}
            }),
            json!({
                "PureWater": {"NAME": "Pure Water"},
                "Lantern": {"NAME": "Lantern"},
                "Anchor": {"NAME": "Anchor"}
            }),
        ));

        let a = Point {
            id: "a".into(),
            name: "IRONCLAD.autosave".into(),
            date: 1.,
            digest: String::new(),
            state: json!({
                "current_health": 70,
                "gold": 100,
                "cards": [
                    {"id": "Strike_R"},
                    {"id": "Strike_R"},
                    {"id": "Bash"},
                    {"id": "Searing Blow", "upgrades": 2},
                    {"id": "Genetic Algorithm", "misc": 3},
                    {"id": "Genetic Algorithm", "misc": 1},
                    {"id": "Foo+Bar", "upgrades": 0}
                ],
                "relics": ["PureWater", "Anchor", "Anchor"]
            }),
        };
        let b = Point {
            id: "b".into(),
            name: "IRONCLAD.autosave".into(),
            date: 2.,
            digest: String::new(),
            state: json!({
                "current_health": 56,
                "gold": 145,
                "cards": [
                    {"id": "Strike_R"},
                    {"id": "Strike_R", "upgrades": 1},
                    {"id": "Bash", "upgrades": 1},
                    {"id": "Searing Blow", "upgrades": 3},
                    {"id": "Genetic Algorithm", "misc": 3},
                    {"id": "Genetic Algorithm", "misc": 7},
                    {"id": "Adaptation"},
                    {"id": "RitualDagger", "misc": 15}
                ],
                "relics": ["PureWater", "Anchor", "Lantern"]
            }),
        };

        let reference = |s: &State, a: &Point, b: &Point, kind: &str, term: &str| -> bool {
            if matches!(kind, "hp" | "gold") {
                let field = if kind == "hp" {
                    "current_health"
                } else {
                    "gold"
                };
                return match (
                    a.state[field].as_i64(),
                    b.state[field].as_i64(),
                    term.parse::<i64>(),
                ) {
                    (Some(x), Some(y), Ok(n)) => y.checked_sub(x) == Some(n),
                    _ => false,
                };
            }
            [true, false].into_iter().any(|deck| {
                changes(a, b, deck).into_iter().any(|c| {
                    let item = match (kind, c.before, c.after) {
                        ("gained", None, Some(y)) => y,
                        ("lost", Some(x), None) => x,
                        ("upgraded", Some(x), Some(y)) if rank(&x) < rank(&y) => y,
                        ("value", Some(x), Some(y)) if x.misc != y.misc => y,
                        _ => return false,
                    };
                    item.to_lowercase().contains(term)
                        || if deck {
                            s.names.card(&item).to_lowercase().contains(term)
                        } else {
                            s.names.relic(&item).to_lowercase().contains(term)
                        }
                })
            })
        };

        let pairs = [(&a, &b), (&b, &a), (&a, &a)];
        let kinds = ["gained", "lost", "upgraded", "value", "hp", "gold"];
        let terms = [
            "",
            "strike",
            "strike+",
            "strike_r",
            "bash",
            "bash+",
            "rushdown",
            "adaptation",
            "searing",
            "+3",
            "genetic",
            "ritual dagger",
            "ritualdagger",
            "foo+bar",
            "lantern",
            "anchor",
            "pure water",
            "-14",
            "+14",
            "+45",
            "-45",
            "0",
            "notanumber",
            "zzzz",
        ];

        for (p1, p2) in pairs {
            for kind in kinds {
                for term in terms {
                    assert_eq!(
                        matches_change(&s, p1, p2, kind, term),
                        reference(&s, p1, p2, kind, term),
                        "mismatch for kind={kind:?} term={term:?} ({} -> {})",
                        p1.id,
                        p2.id
                    );
                }
            }
        }
    }
    #[test]
    fn saved_values_match_exact_duplicate_first() {
        let mut a = Point {
            id: "a".into(),
            name: "DEFECT.autosave".into(),
            date: 0.,
            digest: String::new(),
            state: json!({"cards":[{"id":"Genetic Algorithm","misc":3},{"id":"Genetic Algorithm","misc":1}]}),
        };
        let b = a.clone();
        a.state["cards"][1]["misc"] = json!(5);
        let d = changes(&b, &a, true);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].before.as_ref().unwrap().misc, 1);
        assert_eq!(d[0].after.as_ref().unwrap().misc, 5);
        assert_eq!(changes(&a, &b, true)[0].after, d[0].before);
        assert!(matches_change(
            &State::default(),
            &b,
            &a,
            "value",
            "genetic"
        ));
    }
    #[test]
    fn duplicates_and_reverse() {
        let a = Point {
            id: "a".into(),
            name: "IRONCLAD.autosave".into(),
            date: 0.,
            digest: String::new(),
            state: json!({"cards":[{"id":"Strike_R"},{"id":"Strike_R"},{"id":"Bash"},{"id":"Bash"}],"relics":["Anchor","Ginger"]}),
        };
        let mut b = a.clone();
        b.state = json!({"cards":[{"id":"Strike_R"},{"id":"Strike_R","upgrades":1},{"id":"Inflame"}],"relics":["Ginger","Dead Branch"]});
        let diff = changes(&a, &b, true);
        assert_eq!(diff.len(), 3);
        assert_eq!(diff[0].copies, 2);
        assert_eq!(diff[2].after.as_deref(), Some("Strike_R+"));
        assert_eq!(changes(&b, &a, true)[2].before, diff[2].after);
        assert_eq!(changes(&a, &b, false).len(), 2);
        assert!(changes(&a, &a, true).is_empty());
    }
    #[test]
    fn different_runs_use_side_by_side_labels() {
        let a = Point {
            id: "a".into(),
            name: "IRONCLAD.autosave".into(),
            date: 1.,
            digest: String::new(),
            state: json!({
                "seed": 1,
                "cards": [
                    {"id": "Bash"},
                    {"id": "Strike_R"},
                    {"id": "Genetic Algorithm", "misc": 3}
                ]
            }),
        };
        let b = Point {
            id: "b".into(),
            name: "IRONCLAD.autosave".into(),
            date: 2.,
            digest: String::new(),
            state: json!({
                "seed": 1,
                "cards": [
                    {"id": "Bash", "upgrades": 1},
                    {"id": "Inflame"},
                    {"id": "Genetic Algorithm", "misc": 7}
                ]
            }),
        };
        let s = State::default();
        let t = Style::new(true);
        let diff = changes(&a, &b, true);
        let labels = |s: &State| {
            diff.iter()
                .map(|c| change_label(s, &a, &b, c, &t).0)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&s), ["Upgraded", "Saved value", "Added", "Removed"]);
        let mut b = b.clone();
        b.name = "WATCHER.autosave".into();
        let labels = |s: &State| {
            diff.iter()
                .map(|c| change_label(s, &a, &b, c, &t).0)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(&s),
            [
                "Different rank",
                "Saved value",
                "Extra in To",
                "Extra in From"
            ]
        );
    }
}
