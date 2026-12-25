use crate::{El, Hero, Point, State, Style, hero, line, notes, row};
use campfire_core::Book;
use rune::{Key, KeyEvent, Tx};
use std::collections::HashMap;

// No persistent run UUID is present in vanilla autosaves.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Run(String, i64, i64, i64, pub String);
impl Run {
    pub(crate) fn of(s: &State, p: &Point) -> Self {
        RunKey::of(&s.book, p).to_owned()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RunKey<'a>(&'a str, i64, i64, i64, &'a str);
impl<'a> RunKey<'a> {
    fn of(book: &'a Book, p: &'a Point) -> Self {
        let n = |k: &str| p.state[k].as_i64().unwrap_or_default();
        Self(
            p.name.as_str(),
            n("seed"),
            n("ascension_level"),
            n("daily_date"),
            book.collection(p),
        )
    }
    fn to_owned(self) -> Run {
        Run(self.0.to_owned(), self.1, self.2, self.3, self.4.to_owned())
    }
}

struct RunMeta {
    run: Run,
    oldest_idx: usize,
}

struct Entry {
    run_id: u32,
    hero: Option<Hero>,
    cleared: bool,
    bookmarked: bool,
    prior_idx: Option<u32>,
    hp: Option<i64>,
    gold: Option<i64>,
}

struct TextIndex {
    blob: String,
    // [collection_start, core_start, names_start, end]
    offsets: Vec<[usize; 4]>,
}

impl TextIndex {
    fn build(book: &Book, names: &crate::names::Names) -> Self {
        use std::fmt::Write as _;

        let points = &book.points;
        let mut blob = String::with_capacity(points.len().saturating_mul(420));
        let mut offsets = Vec::with_capacity(points.len());
        let mut scratch = String::with_capacity(512);
        let mut seen_localized: Vec<(&str, i64)> = Vec::new();

        for p in points {
            let col_start = blob.len();
            let col = book.collection(p);
            if !col.is_empty() {
                push_lower(&mut blob, col);
            }
            let core_start = blob.len();

            // Build exact Book::matches haystack: "{title} {seed} {room} {label} {cards} {relics}"
            scratch.clear();
            let stem = p.name.trim_end_matches(".autosave");
            let floor_val = &p.state["floor_num"];
            match (stem.split_once("THE_SILENT"), floor_val.as_i64()) {
                (Some((prefix, rest)), Some(floor)) => {
                    let _ = write!(scratch, "{prefix}Silent{rest}   /   Floor {floor}");
                }
                (None, Some(floor)) => {
                    let _ = write!(scratch, "{stem}   /   Floor {floor}");
                }
                (Some((prefix, rest)), None) => {
                    let _ = write!(scratch, "{prefix}Silent{rest}   /   Floor {floor_val}");
                }
                (None, None) => {
                    let _ = write!(scratch, "{stem}   /   Floor {floor_val}");
                }
            }
            scratch.push(' ');
            // Seed
            let mut seed_n = p.state["seed"].as_i64().unwrap_or(0) as u64;
            let mut seed_buf = [0u8; 16];
            let mut pos = seed_buf.len();
            loop {
                pos -= 1;
                seed_buf[pos] = b"0123456789ABCDEFGHIJKLMNPQRSTUVWXYZ"[(seed_n % 35) as usize];
                seed_n /= 35;
                if seed_n == 0 {
                    break;
                }
            }
            scratch.push_str(std::str::from_utf8(&seed_buf[pos..]).unwrap());
            scratch.push(' ');
            // Room
            let raw_room = p.state["current_room"]
                .as_str()
                .unwrap_or("Room")
                .rsplit('.')
                .next()
                .unwrap();
            let room_kind = match raw_room {
                "MonsterRoom" => "Combat",
                "MonsterRoomElite" => "Elite",
                "MonsterRoomBoss" => "Boss",
                "RestRoom" => "Campfire",
                "ShopRoom" => "Shop",
                "EventRoom" => "Event",
                "TreasureRoom" => "Treasure",
                _ => raw_room,
            };
            scratch.push_str(room_kind);
            if p.state["post_combat"] == true {
                scratch.push_str(" · After combat");
            } else if raw_room.starts_with("MonsterRoom") {
                scratch.push_str(" · Before combat");
            }
            scratch.push(' ');
            // Label
            scratch.push_str(book.label(p));
            scratch.push(' ');
            // Cards
            if let Some(cards) = p.state["cards"].as_array() {
                for (ci, v) in cards.iter().enumerate() {
                    if ci > 0 {
                        scratch.push(' ');
                    }
                    let (id, upgrades) = crate::names::extract_card_id_upgrades(v);
                    scratch.push_str(id);
                    match upgrades {
                        0 => {}
                        1 => scratch.push('+'),
                        n => {
                            let _ = write!(scratch, "+{n}");
                        }
                    }
                }
            }
            scratch.push(' ');
            // Relics JSON (identical to Value::fmt)
            let relics_val = &p.state["relics"];
            let fast_relics = relics_val.as_array().is_some_and(|arr| {
                arr.iter().all(|v| {
                    v.as_str()
                        .is_some_and(|s| !s.bytes().any(|b| b == b'"' || b == b'\\' || b < 0x20))
                })
            });
            if fast_relics {
                let arr = relics_val.as_array().unwrap();
                scratch.push('[');
                for (ri, v) in arr.iter().enumerate() {
                    if ri > 0 {
                        scratch.push(',');
                    }
                    scratch.push('"');
                    scratch.push_str(v.as_str().unwrap());
                    scratch.push('"');
                }
                scratch.push(']');
            } else {
                let _ = write!(scratch, "{relics_val}");
            }
            push_lower(&mut blob, &scratch);

            let names_start = blob.len();
            // Store only localized display names that differ from raw IDs, separated by '\0'.
            seen_localized.clear();
            if let Some(cards) = p.state["cards"].as_array() {
                for v in cards {
                    let (raw_id, upgrades) = crate::names::extract_card_id_upgrades(v);
                    if raw_id.contains('+') {
                        let formatted = match upgrades {
                            0 => raw_id.to_owned(),
                            1 => format!("{raw_id}+"),
                            n => format!("{raw_id}+{n}"),
                        };
                        blob.push('\0');
                        push_lower(&mut blob, &names.card(&formatted));
                        continue;
                    }
                    let Some(display_lower) = names.card_display_lower(raw_id) else {
                        continue;
                    };
                    if display_lower.eq_ignore_ascii_case(raw_id) && raw_id.is_ascii() {
                        continue;
                    }
                    if seen_localized.contains(&(raw_id, upgrades)) {
                        continue;
                    }
                    seen_localized.push((raw_id, upgrades));
                    blob.push('\0');
                    blob.push_str(display_lower);
                    match upgrades {
                        0 => {}
                        1 => blob.push('+'),
                        n => {
                            let _ = write!(blob, "+{n}");
                        }
                    }
                }
            }
            if let Some(relics) = relics_val.as_array() {
                for v in relics {
                    if let Some(id) = v.as_str()
                        && let Some(display_lower) = names.relic_display_lower(id)
                        && !(display_lower.eq_ignore_ascii_case(id) && id.is_ascii())
                    {
                        blob.push('\0');
                        blob.push_str(display_lower);
                    }
                }
            }
            let end = blob.len();
            offsets.push([col_start, core_start, names_start, end]);
        }

        Self { blob, offsets }
    }
}

fn push_lower(dst: &mut String, src: &str) {
    if src.is_ascii() {
        let start = dst.len();
        dst.push_str(src);
        // SAFETY: source is pure ASCII, so lowercasing bytes preserves valid UTF-8.
        dst[start..].make_ascii_lowercase();
    } else {
        for ch in src.chars() {
            if ch.is_ascii() {
                dst.push(ch.to_ascii_lowercase());
            } else {
                for lc in ch.to_lowercase() {
                    dst.push(lc);
                }
            }
        }
    }
}

pub(crate) struct HistoryIndex {
    runs: Vec<RunMeta>,
    entries: Vec<Entry>,
    id_to_idx: HashMap<String, usize>,
    text: Option<TextIndex>,
}

impl HistoryIndex {
    fn build_meta(book: &Book) -> Self {
        let n = book.points.len();
        let mut runs: Vec<RunMeta> = Vec::new();
        let mut run_map: HashMap<RunKey<'_>, u32> = HashMap::new();
        let mut entries: Vec<Entry> = Vec::with_capacity(n);
        let mut id_to_idx: HashMap<String, usize> = HashMap::with_capacity(n);

        for (idx, p) in book.points.iter().enumerate() {
            id_to_idx.entry(p.id.clone()).or_insert(idx);
            let key = RunKey::of(book, p);
            let run_id = match run_map.get(&key) {
                Some(&id) => {
                    runs[id as usize].oldest_idx = idx;
                    id
                }
                None => {
                    let id = runs.len() as u32;
                    runs.push(RunMeta {
                        run: key.to_owned(),
                        oldest_idx: idx,
                    });
                    run_map.insert(key, id);
                    id
                }
            };
            let tag = book.tag_ref(p);
            entries.push(Entry {
                run_id,
                hero: Hero::parse(&p.name).map(|v| v.0),
                cleared: tag.is_some_and(|t| t.cleared),
                bookmarked: book.is_bookmarked(p),
                prior_idx: None,
                hp: p.state["current_health"].as_i64(),
                gold: p.state["gold"].as_i64(),
            });
        }

        // Precompute each checkpoint's preceding capture in the same run (oldest -> newest).
        let mut last_seen: Vec<Option<u32>> = vec![None; runs.len()];
        for idx in (0..n).rev() {
            let run_id = entries[idx].run_id as usize;
            entries[idx].prior_idx = last_seen[run_id];
            last_seen[run_id] = Some(idx as u32);
        }

        Self {
            runs,
            entries,
            id_to_idx,
            text: None,
        }
    }
}

pub struct Group<'a> {
    pub(crate) run: Run,
    pub points: Vec<&'a Point>,
    pub(crate) indices: Vec<usize>,
    pub open: bool,
    pub oldest: &'a str,
}

pub struct History<'a> {
    pub groups: Vec<Group<'a>>,
    pub visible: Vec<&'a Point>,
    pub selected: Option<&'a Point>,
    pub count: usize,
}

impl State {
    pub fn history(&self) -> History<'_> {
        let q = self.query.text.trim().to_lowercase();
        let change = q.split_once(':').filter(|(kind, _)| {
            matches!(
                *kind,
                "gained" | "lost" | "value" | "upgraded" | "hp" | "gold"
            )
        });
        if self.index_enabled {
            return self.history_indexed(&q, change);
        }
        self.history_live(&q, change)
    }

    fn history_indexed(&self, q: &str, change: Option<(&str, &str)>) -> History<'_> {
        let need_text = change.is_none() && !q.is_empty() && !matches!(q, "is:bookmark");

        let mut cache = self.history_index.borrow_mut();
        let rebuild = cache
            .as_ref()
            .is_none_or(|idx| idx.entries.len() != self.book.points.len());
        if rebuild {
            *cache = Some(HistoryIndex::build_meta(&self.book));
        }
        let idx = cache.as_mut().unwrap();
        if need_text && idx.text.is_none() {
            idx.text = Some(TextIndex::build(&self.book, &self.names));
        }

        let selected_run_id = if self.active_id().is_empty() {
            None
        } else {
            idx.id_to_idx
                .get(self.active_id())
                .map(|&i| idx.entries[i].run_id)
        };
        let numeric_change = match change {
            Some(("hp", term)) => Some((true, term.trim().parse::<i64>().ok())),
            Some(("gold", term)) => Some((false, term.trim().parse::<i64>().ok())),
            _ => None,
        };
        let has_nul = q.contains('\0');

        let mut groups: Vec<Group> = Vec::new();
        let mut group_for_run: Vec<usize> = vec![usize::MAX; idx.runs.len()];
        let mut count = 0;

        for (point_idx, entry) in idx.entries.iter().enumerate() {
            if self.filter.is_some_and(|h| entry.hero != Some(h)) || entry.cleared != self.cleared {
                continue;
            }
            let matched = match change {
                Some((kind, term)) => match numeric_change {
                    Some((is_hp, Some(delta))) => entry.prior_idx.is_some_and(|pi| {
                        let prev = &idx.entries[pi as usize];
                        let (x, y) = if is_hp {
                            (prev.hp, entry.hp)
                        } else {
                            (prev.gold, entry.gold)
                        };
                        matches!((x, y), (Some(x), Some(y)) if y.checked_sub(x) == Some(delta))
                    }),
                    Some((_, None)) => false,
                    None => entry.prior_idx.is_some_and(|pi| {
                        crate::compare::matches_change(
                            self,
                            &self.book.points[pi as usize],
                            &self.book.points[point_idx],
                            kind,
                            term.trim(),
                        )
                    }),
                },
                None if q == "is:bookmark" => entry.bookmarked,
                None if q.is_empty() => true,
                None => {
                    let text = idx.text.as_ref().unwrap();
                    let [c0, c1, c2, c3] = text.offsets[point_idx];
                    let blob = text.blob.as_str();
                    blob[c0..c1].contains(q)
                        || blob[c1..c2].contains(q)
                        || if has_nul {
                            self.names.matches(&self.book.points[point_idx], q)
                        } else {
                            blob[c2..c3].contains(q)
                        }
                }
            };
            if !matched {
                continue;
            }
            let run_id = entry.run_id as usize;
            let gi = if group_for_run[run_id] != usize::MAX {
                group_for_run[run_id]
            } else {
                let gi = groups.len();
                let run_meta = &idx.runs[run_id];
                let open = !q.is_empty()
                    || self
                        .expanded
                        .get(&run_meta.run)
                        .copied()
                        .unwrap_or(gi == 0 || selected_run_id == Some(entry.run_id));
                groups.push(Group {
                    run: run_meta.run.clone(),
                    points: Vec::new(),
                    indices: Vec::new(),
                    open,
                    oldest: self.book.points[run_meta.oldest_idx].id.as_str(),
                });
                group_for_run[run_id] = gi;
                gi
            };
            groups[gi].points.push(&self.book.points[point_idx]);
            groups[gi].indices.push(point_idx);
            count += 1;
        }

        let visible: Vec<_> = groups
            .iter()
            .filter(|g| g.open)
            .flat_map(|g| g.points.iter().copied())
            .collect();
        let selected = if self.active_id().is_empty() {
            visible.first().copied()
        } else {
            visible
                .iter()
                .copied()
                .find(|p| p.id == self.active_id())
                .or_else(|| visible.first().copied())
        };
        History {
            groups,
            visible,
            selected,
            count,
        }
    }

    fn history_live(&self, q: &str, change: Option<(&str, &str)>) -> History<'_> {
        let mut prior: Vec<Option<&Point>> = Vec::new();
        if change.is_some() {
            prior.resize(self.book.points.len(), None);
            let mut previous: HashMap<RunKey<'_>, &Point> = HashMap::new();
            for (idx, p) in self.book.points.iter().enumerate().rev() {
                if let Some(a) = previous.insert(RunKey::of(&self.book, p), p) {
                    prior[idx] = Some(a);
                }
            }
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut index: HashMap<RunKey<'_>, usize> = HashMap::new();
        let mut count = 0;
        let mut oldest: HashMap<RunKey<'_>, &str> = HashMap::new();
        let selected_run = if self.active_id().is_empty() {
            None
        } else {
            self.book
                .points
                .iter()
                .find(|p| p.id == self.active_id())
                .map(|p| RunKey::of(&self.book, p))
        };
        for (point_idx, p) in self.book.points.iter().enumerate() {
            // Older captures still count as comparison targets when hidden by a filter.
            let run_key = RunKey::of(&self.book, p);
            oldest.insert(run_key, p.id.as_str());
            if self
                .filter
                .is_some_and(|h| Hero::parse(&p.name).map(|v| v.0) != Some(h))
                || self.book.is_cleared(p) != self.cleared
                || !match change {
                    Some((kind, term)) => prior[point_idx].is_some_and(|a| {
                        crate::compare::matches_change(self, a, p, kind, term.trim())
                    }),
                    None if q == "is:bookmark" => self.book.is_bookmarked(p),
                    None => {
                        q.is_empty()
                            || crate::names::contains_lower(run_key.4, q)
                            || self.book.matches_query(p, q, self.cleared)
                            || self.names.matches(p, q)
                    }
                }
            {
                continue;
            }
            let i = *index.entry(run_key).or_insert_with(|| {
                let i = groups.len();
                let owned_run = run_key.to_owned();
                let open = !q.is_empty()
                    || self
                        .expanded
                        .get(&owned_run)
                        .copied()
                        .unwrap_or(i == 0 || selected_run == Some(run_key));
                groups.push(Group {
                    run: owned_run,
                    points: vec![],
                    indices: vec![],
                    open,
                    oldest: "",
                });
                i
            });
            groups[i].points.push(p);
            groups[i].indices.push(point_idx);
            count += 1;
        }
        for group in &mut groups {
            let key = RunKey(
                group.run.0.as_str(),
                group.run.1,
                group.run.2,
                group.run.3,
                group.run.4.as_str(),
            );
            group.oldest = oldest[&key];
        }
        let visible: Vec<_> = groups
            .iter()
            .filter(|g| g.open)
            .flat_map(|g| g.points.iter().copied())
            .collect();
        let selected = if self.active_id().is_empty() {
            visible.first().copied()
        } else {
            visible
                .iter()
                .copied()
                .find(|p| p.id == self.active_id())
                .or_else(|| visible.first().copied())
        };
        History {
            groups,
            visible,
            selected,
            count,
        }
    }
    pub fn previous(&self, id: &str) -> Option<&Point> {
        if self.index_enabled {
            let cache = self.history_index.borrow();
            if let Some(idx) = cache.as_ref()
                && idx.entries.len() == self.book.points.len()
            {
                let i = *idx.id_to_idx.get(id)?;
                return idx.entries[i]
                    .prior_idx
                    .map(|pi| &self.book.points[pi as usize]);
            }
        }
        let mut points = self.book.points.iter();
        let run = RunKey::of(&self.book, points.find(|p| p.id == id)?);
        points.find(|p| RunKey::of(&self.book, p) == run)
    }
}

impl Style {
    pub(crate) fn run_header_for(
        &self,
        s: &State,
        p: &Point,
        run: Run,
        open: bool,
        count: usize,
    ) -> El {
        let title = if run.4.is_empty() {
            format!("{}  ·  {}  ·  A{}", hero(p), p.seed(), run.2)
        } else {
            format!("{}  ·  {}  ·  {}", run.4, hero(p), p.seed())
        };
        let mut header = row()
            .key(format!("run-{}", p.id))
            .w_full()
            .center_y()
            .gap(6.)
            .px(8.)
            .h(32.)
            .child(line(
                if open { "▾" } else { "▸" },
                12.,
                600.,
                self.secondary,
            ))
            .child(
                line(&title, 11.5, 600., self.ink)
                    .grow(1.)
                    .w(0.)
                    .truncate_fade(),
            )
            .child(self.sub(count.to_string()));
        if s.query.text.trim().is_empty() {
            header = header
                .role("button")
                .label(format!(
                    "{} {title}",
                    if open { "Collapse" } else { "Expand" }
                ))
                .focusable(true)
                .radius(5.)
                .hover(self.control)
                .on_press(move |s: &mut State| {
                    s.expanded.insert(run.clone(), !open);
                    if open
                        && s.book
                            .points
                            .iter()
                            .any(|p| p.id == s.selected && Run::of(s, p) == run)
                    {
                        s.select("");
                    }
                    s.pending = None;
                    s.clear_preview();
                });
        }
        header
    }
}

pub fn key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.about {
        if e.key == Key::Escape {
            s.set_about(false);
            return true;
        }
        return false;
    }
    if s.note.is_some() {
        return false;
    }
    let extra_mod = e.mods.alt
        || if cfg!(target_os = "macos") {
            e.mods.ctrl
        } else {
            e.mods.logo
        };
    match e.key {
        Key::Escape if s.plan.is_some() => {
            s.plan = None;
            s.clear_preview();
        }
        _ if s.plan.is_some() => return false,
        Key::Escape if s.health.is_some() => {
            s.health = None;
            s.clear_preview();
        }
        _ if s.health.is_some() => return false,
        Key::Escape if s.pending.is_some() => {
            s.pending = None;
            s.clear_preview();
        }
        _ if s.pending.is_some() => return false,
        Key::Command('o') if !e.mods.shift && !extra_mod => {
            crate::journey::open_run_history(s, tx);
        }
        Key::Command('e') if e.mods.shift && !extra_mod => {
            crate::journey::open_export(s, tx);
        }
        Key::Escape if s.journey.is_some() => {
            if let Some(page) = &mut s.journey
                && page.close_subpanel()
            {
                tx.blur();
            } else {
                s.journey = None;
                s.clear_preview();
            }
        }
        _ if s.journey.is_some() => return false,
        Key::Command('f') => tx.focus("search", true),
        Key::Command('n') => {
            let Some(id) = s.history().selected.map(|p| p.id.clone()) else {
                return false;
            };
            notes::begin(s, &id, tx);
        }
        Key::Escape if tx.text_focused() => {
            s.query.clear();
            s.select("");
            tx.blur();
        }
        Key::Escape => {
            s.filters = Default::default();
            s.end_comparison();
            s.clear_preview();
            tx.blur();
        }
        Key::Up | Key::Down => {
            let history = s.history();
            let Some(current) = history.selected else {
                return false;
            };
            let i = history
                .visible
                .iter()
                .position(|p| p.id == current.id)
                .unwrap();
            let i = if e.key == Key::Up {
                i.saturating_sub(1)
            } else {
                (i + 1).min(history.visible.len() - 1)
            };
            let id = history.visible[i].id.clone();
            s.choose_endpoint(&id);
            tx.focus(id.clone(), true);
            tx.scroll_into_view(id);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, AppSpec, Job, toast, view};
    use rune::{Env, Runtime};
    use serde_json::json;
    fn fixture() -> Runtime<State> {
        sized_fixture((970., 760.), true)
    }
    fn sized_fixture(size: (f32, f32), dark: bool) -> Runtime<State> {
        let mut rt = App::new(AppSpec {
            on_key: Some(key),
            poll: Some(toast::poll),
            ..AppSpec::new("Campfire", size, State::default, view)
        })
        .headless_runtime(size, Env::new(dark, 1.));
        for (id, seed, floor) in [("new", 1, 10), ("other", 2, 41), ("prior", 1, 9)] {
            rt.state.book.points.push(Point{id:id.into(),name:"IRONCLAD.autosave".into(),date:3.-rt.state.book.points.len() as f64,digest:String::new(),
            state:json!({"seed":seed,"floor_num":floor,"current_health":60,"max_health":80,"gold":110,
                "cards":[{"id":"Strike_R"},{"id":"Strike_R","upgrades":1},{"id":"Bludgeon"},{"id":"Inflame"}],
                "relics":["Anchor","Ginger"]})});
        }
        rt
    }
    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent::from(key));
        rt.frame(0.4);
    }
    fn click(rt: &mut Runtime<State>, key: &str) {
        rt.try_click(key).unwrap();
        rt.frame(0.4);
    }
    #[test]
    fn indexed_history_matches_live_history_across_all_queries() {
        let root =
            std::env::temp_dir().join(format!("campfire-index-parity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();

        let heroes = [
            "IRONCLAD.autosave",
            "1_THE_SILENT.autosave",
            "2_DEFECT.autosave",
            "WATCHER.autosave",
        ];
        for idx in 0..120usize {
            let run = idx / 15;
            let step = idx % 15;
            let name = heroes[run % heroes.len()];
            let id = format!("{name}-{idx:064x}");
            let mut cards = vec![
                json!({"id": "Strike_R", "upgrades": usize::from(step >= 5)}),
                json!({"id": "Bash", "upgrades": usize::from(step >= 3)}),
                json!({"id": "Genetic Algorithm", "misc": 1 + step * 2}),
            ];
            if run % 2 == 0 {
                cards.push(json!({"id": "Adaptation", "upgrades": usize::from(step >= 7)}));
            }
            if step % 3 == 0 {
                cards.push(json!({"id": "Searing Blow", "upgrades": 2}));
            }
            let mut relics = vec![json!("PureWater"), json!("Anchor")];
            if step >= 4 {
                relics.push(json!("Lantern"));
            }
            store.book.points.push(Point {
                id,
                name: name.into(),
                date: 1000. + idx as f64 * 10.,
                digest: format!("{idx:064x}"),
                state: json!({
                    "seed": 500 + run as i64,
                    "ascension_level": (run % 5) as i64,
                    "daily_date": if run == 7 { 20261224 } else { 0 },
                    "floor_num": (step + 1) as i64,
                    "current_room": if step % 2 == 0 {
                        "com.megacrit.cardcrawl.rooms.MonsterRoomElite"
                    } else {
                        "com.megacrit.cardcrawl.rooms.RestRoom"
                    },
                    "post_combat": step % 4 == 0,
                    "current_health": 70 - (step as i64) * 3,
                    "max_health": 72,
                    "gold": 100 + (step as i64) * 20,
                    "cards": cards,
                    "relics": relics,
                }),
            });
        }
        store.book.points.sort_by(|a, b| b.date.total_cmp(&a.date));
        let ids: Vec<String> = store.book.points.iter().map(|p| p.id.clone()).collect();
        store
            .edit(&ids[0..1], Some("Boss thử special"), None, false)
            .unwrap();
        store.edit(&ids[15..30], None, Some(true), false).unwrap();
        store
            .organize(&ids[0..5], Some("Split Branch"), Some(true))
            .unwrap();
        store.practice(&ids[2], true).unwrap();

        let make_names = || {
            crate::names::Names::with_text(
                json!({
                    "Strike_R": {"NAME": "Strike"},
                    "Adaptation": {"NAME": "Rushdown"},
                    "Bash": {"NAME": "Bash"},
                    "Searing Blow": {"NAME": "Searing Blow"}
                }),
                json!({
                    "PureWater": {"NAME": "Pure Water"},
                    "Lantern": {"NAME": "Lantern"},
                    "Anchor": {"NAME": "Anchor"}
                }),
            )
        };

        let mut indexed = State::default();
        indexed.set_book(store.book.clone());
        indexed.set_names(make_names());

        let mut live = State {
            book: store.book.clone(),
            names: make_names(),
            ..State::default()
        };

        let snapshot = |h: History<'_>| {
            (
                h.count,
                h.selected.map(|p| p.id.clone()),
                h.visible.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
                h.groups
                    .iter()
                    .map(|g| {
                        (
                            g.open,
                            g.oldest.to_owned(),
                            g.points.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };

        let queries = [
            "",
            "strike",
            "strike+",
            "rushdown",
            "rushdown+",
            "pure water",
            "lantern",
            "floor 10",
            "elite · after",
            "boss thử",
            "split branch",
            "+2",
            "[\"purewater\"",
            "zzzznomatch",
            "is:bookmark",
            "hp:-3",
            "gold:+20",
            "gained:lantern",
            "lost:searing",
            "upgraded:bash",
            "upgraded:rushdown",
            "value:genetic",
        ];

        for cleared in [false, true] {
            for filter in [None, Some(Hero::Watcher), Some(Hero::Ironclad)] {
                for selected in ["", ids[40].as_str()] {
                    for q in queries {
                        indexed.cleared = cleared;
                        indexed.filter = filter;
                        indexed.selected = selected.into();
                        indexed.query = rune::TextEdit::new(q);

                        live.cleared = cleared;
                        live.filter = filter;
                        live.selected = selected.into();
                        live.query = rune::TextEdit::new(q);

                        assert_eq!(
                            snapshot(indexed.history()),
                            snapshot(live.history()),
                            "parity mismatch cleared={cleared} filter={filter:?} sel={selected:?} q={q:?}"
                        );
                    }
                }
            }
        }

        // Verify previous() parity across every checkpoint.
        for id in &ids {
            assert_eq!(
                indexed.previous(id).map(|p| p.id.as_str()),
                live.previous(id).map(|p| p.id.as_str())
            );
        }

        // Verify set_book and set_names invalidate the index cleanly.
        store
            .edit(&ids[3..4], Some("Brand new note"), None, false)
            .unwrap();
        indexed.set_book(store.book.clone());
        indexed.cleared = false;
        indexed.filter = None;
        indexed.query = rune::TextEdit::new("brand new note");
        assert_eq!(indexed.history().count, 1);

        indexed.set_names(crate::names::Names::offline());
        indexed.query = rune::TextEdit::new("rushdown");
        assert_eq!(indexed.history().count, 0);

        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn virtualized_sidebar_preserves_navigation_search_expand_and_bulk_actions() {
        let size = (970., 760.);
        let mut rt = App::new(AppSpec {
            on_key: Some(key),
            poll: Some(toast::poll),
            ..AppSpec::new("Campfire", size, State::default, view)
        })
        .headless_runtime(size, Env::new(true, 1.));

        let root =
            std::env::temp_dir().join(format!("campfire-virtual-sidebar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();

        // 4 runs x 50 checkpoints = 200 checkpoints (> 64 virtual_keep_mounted_up_to threshold).
        for run in 0..4usize {
            for step in 0..50usize {
                let idx = run * 50 + step;
                let id = format!("IRONCLAD.autosave-{idx:064x}");
                store.book.points.push(Point {
                    id,
                    name: "IRONCLAD.autosave".into(),
                    date: 1000. + idx as f64,
                    digest: format!("{idx:064x}"),
                    state: json!({
                        "seed": 10 + run as i64,
                        "floor_num": (step + 1) as i64,
                        "current_health": 65,
                        "max_health": 80,
                        "gold": 120,
                        "cards": [{"id": "Strike_R"}, {"id": "Bash"}],
                        "relics": ["Burning Blood"]
                    }),
                });
            }
        }
        store.book.points.sort_by(|a, b| b.date.total_cmp(&a.date));
        let newest_id = store.book.points[0].id.clone();
        let second_id = store.book.points[1].id.clone();
        let protected_id = store.book.points[2].id.clone();
        store.practice(&protected_id, true).unwrap();

        rt.state.set_book(store.book.clone());
        rt.state.set_names(crate::names::Names::offline());
        let (tx, _rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);

        // 1. Default view: newest run open, older runs collapsed.
        rt.frame(0.);
        assert_eq!(rt.state.history().groups.len(), 4);
        assert_eq!(rt.state.history().visible.len(), 50);
        assert!(rt.find(&newest_id).is_some());
        assert!(rt.overflow_warnings().is_empty());

        // 2. Keyboard Up/Down navigation preserves order on virtualized list.
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, second_id);
        press(&mut rt, Key::Up);
        assert_eq!(rt.state.selected, newest_id);

        // 3. Broad query expands all 200 checkpoints (virtualized > 64) cleanly.
        rt.update(|s, _| s.query = rune::TextEdit::new("strike"));
        rt.frame(0.1);
        assert_eq!(rt.state.history().visible.len(), 200);
        assert!(rt.find(&newest_id).is_some());
        assert!(rt.overflow_warnings().is_empty());

        // 4. Bulk archive button computes exact eligible IDs on press (skipping practice).
        click(&mut rt, "clear-visible");
        let pending = rt.state.pending.as_ref().unwrap();
        assert!(!pending.delete);
        assert_eq!(pending.ids.len(), 199);
        assert!(!pending.ids.contains(&protected_id));
        click(&mut rt, "cancel");

        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn comparison_never_crosses_profiles_or_ascensions() {
        let mut rt = fixture();
        rt.state.book.points[2].name = "1_IRONCLAD.autosave".into();
        assert!(rt.state.previous("new").is_none());
        assert_eq!(rt.state.history().groups.len(), 3);
        rt.state.book.points[2].name = "IRONCLAD.autosave".into();
        rt.state.book.points[2].state["ascension_level"] = json!(12);
        assert!(rt.state.previous("new").is_none());
        rt.state.book.points[2].state["ascension_level"] = json!(0);
        rt.state.book.points[2].state["daily_date"] = json!(20261223);
        assert!(rt.state.previous("new").is_none());
    }
    #[test]
    fn delete_requires_confirmation_and_targets_expanded_archived_matches() {
        let mut rt = fixture();
        let root = std::env::temp_dir().join(format!("campfire-ui-delete-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), root.clone()).unwrap();
        store.book = rt.state.book.clone();
        store
            .edit(
                &["new".into(), "prior".into(), "other".into()],
                Some("boss"),
                Some(true),
                false,
            )
            .unwrap();
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        assert!(rt.find("delete-visible").is_none());
        click(&mut rt, "bin");
        click(&mut rt, "delete-visible");
        let pending = rt.state.pending.as_ref().unwrap();
        assert!(pending.delete && pending.question.contains("2 notes"));
        assert_eq!(pending.ids, ["new", "prior"]);
        click(&mut rt, "cancel");
        assert!(rx.try_recv().is_err());
        press(&mut rt, Key::Command('f'));
        press(&mut rt, Key::Text("41".into()));
        click(&mut rt, "delete-visible");
        assert_eq!(rt.state.pending.as_ref().unwrap().ids, ["other"]);
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "confirm");
        assert!(matches!(rx.try_recv(),Ok(Job::Delete(ids)) if ids==["other"]));
    }
    #[test]
    fn missing_game_picker_cancel_and_select() {
        if campfire_core::installation::override_path().is_some() {
            return;
        }
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.state.missing_game = true;
        rt.frame(0.);
        assert!(rt.find("restore").is_none());
        click(&mut rt, "choose-game");
        assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        click(&mut rt, "choose-game");
        let choice = std::env::temp_dir();
        rt.resolve_file_dialog(Some(choice.clone())).unwrap();
        rt.frame(0.1);
        assert!(matches!(rx.try_recv(),Ok(Job::Locate(path)) if path==choice));
        if let Some(w) = rt.overflow_warnings().into_iter().next() {
            panic!("{}", w.message)
        }
    }

    #[test]
    fn missing_game_keeps_archive_browsable() {
        let mut rt = sized_fixture((840., 560.), true);
        rt.state.names = crate::names::Names::load(std::path::Path::new("Cargo.toml"));
        rt.frame(0.);
        assert!(rt.find("card-Strike_R-0").is_some());
        assert!(rt.find("deck-basic").is_some());
        click(&mut rt, "deck-grid");
        assert!(rt.find("grid-Strike_R-0").is_some());
        click(&mut rt, "deck-list");
        assert!(rt.find("card-Strike_R-0").is_some());
        if let Some(warning) = rt.overflow_warnings().into_iter().next() {
            panic!("{}", warning.message)
        }
    }

    #[test]
    fn replacing_endpoints_follows_time_even_on_revisits_and_ties() {
        let mut rt = fixture();
        let s = &mut rt.state;
        s.start_comparison("other");
        s.choose_endpoint("prior");
        assert_eq!(s.active_id(), "prior");
        s.choose_endpoint("new");
        assert_eq!(s.baseline.as_deref(), Some("other"));
        assert_eq!(s.active_id(), "new");
        s.book.points[2].date = 2.;
        s.choose_endpoint("prior");
        assert_eq!(s.baseline.as_deref(), Some("other"));
        assert_eq!(s.selected, "prior");
        s.compare_from = true;
        s.choose_endpoint("new");
        assert_eq!(s.baseline.as_deref(), Some("prior"));
        assert_eq!(s.selected, "new");
    }
    #[test]
    fn archived_lower_floor_still_follows_capture_time() {
        let root = std::env::temp_dir().join(format!("campfire-lower-{}", std::process::id()));
        let mut store = campfire_core::Store::open(root.clone(), None).unwrap();
        let mut rt = sized_fixture((840., 560.), false);
        store.book.points = rt.state.book.points.clone();
        store.book.points[0].state["floor_num"] = json!(2);
        store.book.points[0].state["gold"] = json!(80);
        store
            .edit(&["new".into()], None, Some(true), false)
            .unwrap();
        rt.state.set_book(store.book.clone());
        rt.state.tab(true);
        rt.frame(0.);
        assert!(rt.find("open-run").is_some() && rt.find("recover").is_some());
        assert!(rt.find("clear").is_none() && rt.find("restore").is_none());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "start-compare");
        rt.update(|s, _| {
            s.tab(false);
            s.choose_endpoint("prior");
        });
        rt.frame(0.4);
        assert_eq!(rt.state.active_id(), "prior");
        assert_eq!(rt.state.selected, "new");
        let tree = format!("{:?}", rt.accessibility_tree());
        assert!(tree.contains("-30") && tree.contains("Floor 9 → Floor 2"));
        click(&mut rt, "end-compare");
        assert_eq!(rt.state.selected, "prior");
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn adaptive_plot() {
        for n in [2, 3, 40] {
            let mut rt = sized_fixture((840., 560.), true);
            rt.state.book.points[1].name = "THE_SILENT.autosave".into();
            for i in 2..n {
                let mut point = rt.state.book.points[0].clone();
                point.id = format!("middle-{i}");
                point.date = 1. + i as f64 / n as f64;
                point.state["floor_num"] = json!(i);
                rt.state.book.points.insert(1, point);
            }
            rt.state.book.points.last_mut().unwrap().state["gold"] = json!(200);
            rt.state.start_comparison("new");
            rt.state.choose_endpoint("prior");
            rt.frame(0.4);
            let end = format!("plot-point-{}", n - 1);
            let (x, y) = rt.find("plot-point-0").unwrap();
            let (x2, y2) = rt.find(&end).unwrap();
            assert!(x2 - x > 430. && (y - y2).abs() < 1.);
            assert!(rt.find("metric-relics").is_some());
            click(&mut rt, "plot-gold");
            assert!(rt.find(&end).unwrap().1 > rt.find("plot-point-0").unwrap().1);
            if n > 2 {
                click(&mut rt, "timeline");
                assert!(rt.find("floor-list").is_some());
                assert!(rt.find("metric-gold").is_some());
            }
            if let Some(w) = rt.overflow_warnings().into_iter().next() {
                panic!("{}", w.message)
            }
            assert!(rt.find("swap-compare").is_none());
            click(&mut rt, "pick-from");
            click(&mut rt, "filter-Silent");
            click(&mut rt, "other");
            assert_eq!(rt.state.baseline.as_deref(), Some("other"));
            rt.frame(0.);
            rt.frame(0.4);
            assert!(rt.find("different-runs").is_some());
            assert!(rt.find("range-plot").is_none());
        }
    }
    #[test]
    fn choose_any_checkpoint_in_time_order() {
        for (size, dark) in [
            ((840., 560.), true),
            ((970., 690.), false),
            ((1280., 840.), true),
        ] {
            let mut rt = sized_fixture(size, dark);
            let other = &mut rt.state.book.points[1];
            other.name = "1_THE_SILENT.autosave".into();
            other.state["current_room"] = json!("TreasureRoomBoss");
            other.state["floor_num"] = json!(10);
            other.state["current_health"] = json!(41);
            other.state["gold"] = json!(298);
            other.state["cards"] = json!([{"id":"A Thousand Cuts","upgrades":1}]);
            other.state["relics"] = json!(["Ring of the Snake"]);
            rt.frame(0.);
            click(&mut rt, "start-compare");
            assert_eq!(rt.state.baseline.as_deref(), Some("new"));
            assert!(rt.find("restore").is_none() && rt.find("swap-compare").is_none());
            click(&mut rt, "filter-Silent");
            click(&mut rt, "other");
            assert_eq!(rt.state.active_id(), "other");
            assert!(rt.find("metric-gold").is_some());
            assert!(rt.find("diff-Deck-0").is_some());
            assert!(rt.find("diff-Relics-0").is_some());
            if let Some(w) = rt.overflow_warnings().into_iter().next() {
                panic!("{}", w.message)
            }
            assert!(rt.find("swap-compare").is_none());
            assert_eq!(rt.state.baseline.as_deref(), Some("other"));
            assert_eq!(rt.state.selected, "new");
            assert!(rt.find("restore").is_none());
            press(&mut rt, Key::Escape);
            assert!(rt.state.baseline.is_none());
            assert!(rt.find("restore").is_some());
        }
    }
    #[test]
    #[ignore = "requires installed game"]
    fn comparison_previews() {
        let mut rt = sized_fixture((970., 850.), true);
        let game = crate::paths().unwrap().1;
        rt.state.names = crate::names::Names::load(&game);
        rt.state.art.frames = crate::card_frame::Frames::load(&game.join("desktop-1.0.jar"));
        rt.state.book.points[2].state["cards"] =
            json!([{"id":"Strike_R"},{"id":"Strike_R"},{"id":"Bludgeon"}]);
        rt.state.book.points[2].state["relics"] = json!(["Ginger"]);
        rt.frame(0.);
        click(&mut rt, "start-compare");
        click(&mut rt, "prior");
        // Comparisons follow capture order. The upgraded Strike and Anchor
        // are both on the newer checkpoint, even when it was selected first.
        for (key, part) in [
            ("diff-Deck-0-to", "card-type"),
            ("diff-Relics-0-to", "relic-tier"),
        ] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_move(x, y);
            rt.frame(0.3);
            assert!(rt.find(part).is_some(), "{key}");
            rt.pointer_move(5., 10.);
            rt.frame(0.2);
        }
    }

    #[test]
    fn search_uses_previous_in_same_group() {
        let mut rt = fixture();
        rt.state.book.points[0].state["relics"] = json!(["Anchor", "Lantern"]);
        rt.state.book.points[0].state["current_health"] = json!(36);
        for q in ["gained:Lantern", "lost:ginger", "hp:-24"] {
            rt.state.query = rune::TextEdit::new(q);
            let history = rt.state.history();
            assert_eq!(history.count, 1);
            assert_eq!(history.selected.unwrap().id, "new");
        }
        rt.state.query = rune::TextEdit::new("gained:Anchor");
        assert_eq!(rt.state.history().count, 0);
    }
    #[test]
    fn legacy_marks_are_bookmarks() {
        let mut rt = fixture();
        let root = std::env::temp_dir().join(format!("campfire-old-marks-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("labels.json"), r#"{"new":{"practice":true}}"#).unwrap();
        let mut store = campfire_core::Store::open(root.clone(), None).unwrap();
        store.book.points = rt.state.book.points.clone();
        rt.state.set_book(store.book.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        assert!(rt.find("practice").is_none() && rt.find("replays").is_none());
        assert!(format!("{:?}", rt.accessibility_tree()).contains("Remove bookmark"));
        click(&mut rt, "bookmark");
        assert!(matches!(rx.try_recv(),Ok(Job::Bookmark(id,false)) if id=="new"));
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn health_browser_is_read_only_until_review() {
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        assert!(rt.find("health").is_none());
        let menu = crate::file_menu_items();
        let item = menu
            .iter()
            .find(|item| item.item_id() == "capture-recovery")
            .expect("Capture & Recovery menu item");
        assert_eq!(item.title(), "Capture & Recovery");
        assert_eq!(item.location(), &rune::MenuLocation::Named("File".into()));
        assert!(item.is_enabled());
        assert!(item.key_equivalent_shortcut().is_none());
        rt.update(|s, tx| assert!(item.invoke(s, tx)));
        rt.frame(0.1);
        let health = rx.try_recv().unwrap();
        assert!(matches!(health, Job::Health));
        let root =
            std::env::temp_dir().join(format!("campfire-ui-recovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let folder = root.join("Before restore/attempt");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("WATCHER.autosave");
        std::fs::write(&file, b"fixture").unwrap();
        let mut store = crate::Store::open(root.clone(), root.clone()).unwrap();
        let mut reply = crate::Reply::default();
        health.apply(&mut store, &mut reply).unwrap();
        drop(store);
        assert_eq!(std::fs::read(file).unwrap(), b"fixture");
        std::fs::remove_dir_all(root).unwrap();
        rt.update(move |s, _| {
            s.busy = false;
            s.health = reply.health;
        });
        rt.frame(0.);
        rt.frame(0.4);
        assert!(rt.state.health.is_some());
        assert!(rt.find("health").is_none());
        assert!(rt.find("refresh-health").is_some());
        assert!(rt.find("restore").is_none());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "review-copy-0");
        assert!(matches!(
            rx.try_recv(),
            Ok(Job::Preview(campfire_core::recovery::Source::Copy(_)))
        ));
        rt.state.busy = false;
        press(&mut rt, Key::Escape);
        assert!(rt.state.health.is_none());
        assert!(rt.find("restore").is_some());
        assert!(rx.try_recv().is_err());
    }
    fn invoke_file_menu(rt: &mut Runtime<State>, id: &str) {
        let menu = crate::file_menu_items();
        let item = menu
            .iter()
            .find(|item| !item.is_separator() && item.item_id() == id)
            .unwrap_or_else(|| panic!("File menu item {id}"));
        rt.update(|s, tx| assert!(item.invoke(s, tx)));
        rt.frame(0.1);
    }
    fn open_context_menu(rt: &mut Runtime<State>, row_key: &str) {
        let (x, y) = rt.find(row_key).unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.1);
    }
    #[test]
    fn capture_recovery_file_menu_preserves_guards_warnings_and_layout() {
        let menu = crate::file_menu_items();
        let summary: Vec<_> = menu
            .iter()
            .map(|item| {
                (
                    item.is_separator(),
                    item.item_id(),
                    item.title(),
                    item.location().clone(),
                    item.is_enabled(),
                    item.access_key_char(),
                    item.menu_access_key_char(),
                    item.key_equivalent_shortcut().is_some(),
                    item.is_keys_first(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    false,
                    "open-run-history",
                    "Open Run History…",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    Some('o'),
                    Some('f'),
                    true,
                    true,
                ),
                (
                    false,
                    "export-run",
                    "Export…",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    Some('e'),
                    None,
                    true,
                    true,
                ),
                (
                    true,
                    "",
                    "",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    None,
                    None,
                    false,
                    false,
                ),
                (
                    false,
                    "locate-game",
                    "Locate Game…",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    Some('l'),
                    None,
                    false,
                    false,
                ),
                (
                    false,
                    "capture-recovery",
                    "Capture & Recovery",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    Some('c'),
                    None,
                    false,
                    false,
                ),
            ]
        );
        let mac_open = rune::Shortcut::parse_on("mod+o", rune::KeyPlatform::Mac).unwrap();
        let win_open = rune::Shortcut::parse_on("mod+o", rune::KeyPlatform::Windows).unwrap();
        let mac_export = rune::Shortcut::parse_on("mod+shift+e", rune::KeyPlatform::Mac).unwrap();
        let win_export =
            rune::Shortcut::parse_on("mod+shift+e", rune::KeyPlatform::Windows).unwrap();
        assert_eq!(mac_open.to_string(), "super+o");
        assert_eq!(win_open.to_string(), "ctrl+o");
        assert_eq!(mac_export.to_string(), "shift+super+e");
        assert_eq!(win_export.to_string(), "ctrl+shift+e");
        let capture = menu
            .iter()
            .find(|item| !item.is_separator() && item.item_id() == "capture-recovery")
            .expect("Capture & Recovery menu item");

        let about = crate::about_menu_item();
        assert_eq!(about.item_id(), "about-campfire");
        assert_eq!(about.title(), "About Campfire");
        assert!(about.is_enabled());

        let size = (840., 560.);
        let app = crate::file_menu_items().into_iter().fold(
            App::new(AppSpec {
                on_key: Some(key),
                poll: Some(toast::poll),
                ..AppSpec::new("Campfire", size, State::default, view)
            })
            .menu_item(crate::about_menu_item()),
            App::menu_item,
        );
        let handle = app.handle();
        let mut rt = app.headless_runtime(size, Env::new(true, 1.));
        assert!(handle.take_menu_errors().is_empty());

        // Without an active store channel, Capture & Recovery is a no-op and header warnings render cleanly.
        rt.state.monitor = Some("Could not open archive. Fixture error".into());
        rt.frame(0.);
        assert!(rt.find("health").is_none());
        assert!(rt.overflow_warnings().is_empty());
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(!rt.state.busy);

        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.state.archive_warning = true;
        rt.state.busy = true;
        rt.frame(0.);
        assert!(rt.find("health").is_none());
        assert!(rt.overflow_warnings().is_empty());
        // Busy state blocks duplicate jobs.
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(rx.try_recv().is_err());

        // Modal note editor, pending confirmation, existing health panel, and restore preview guard the action.
        rt.state.busy = false;
        rt.state.note = Some(rune::TextEdit::new("draft"));
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(rx.try_recv().is_err());
        rt.state.note = None;

        rt.state.pending = Some(crate::Confirmation {
            question: "Move?".into(),
            ids: vec!["new".into()],
            delete: false,
        });
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(rx.try_recv().is_err());
        rt.state.pending = None;

        rt.state.health = Some(crate::restore::Health {
            last_scan: None,
            last_success: None,
            game: None,
            warnings: vec![],
            copies: vec![],
        });
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(rx.try_recv().is_err());
        rt.state.health = None;

        // About dialog modal guards Capture & Recovery until dismissed.
        rt.update(|s, tx| assert!(about.invoke(s, tx)));
        rt.frame(0.1);
        assert!(rt.state.about);
        assert!(rt.find("about-dialog").is_some());
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(rx.try_recv().is_err());
        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(0.1);
        assert!(!rt.state.about);

        // Ready state dispatches Job::Health through the File menu route.
        rt.update(|s, tx| assert!(capture.invoke(s, tx)));
        assert!(matches!(rx.try_recv(), Ok(Job::Health)));
        assert!(rt.state.busy);
        assert!(rt.find("health").is_none());
        assert!(rt.overflow_warnings().is_empty());
    }
    #[test]
    fn footer_archive_button_matches_secondary_style_order_and_behavior() {
        for dark in [true, false] {
            let mut rt = sized_fixture((840., 560.), dark);
            let (tx, rx) = std::sync::mpsc::channel();
            rt.state.tx = Some(tx);
            rt.frame(0.);

            let (folder_rect, _) = rt.presented("open-folder").unwrap();
            let (compare_rect, _) = rt.presented("start-compare").unwrap();
            let (archive_rect, _) = rt.presented("clear").unwrap();
            let (restore_rect, _) = rt.presented("restore").unwrap();
            let (timeline, _) = rt.presented("open-run").unwrap();
            assert!(folder_rect[0] < timeline[0] && timeline[0] < compare_rect[0]);
            assert!(compare_rect[0] < archive_rect[0]);
            assert!(archive_rect[0] < restore_rect[0]);
            assert_eq!(folder_rect[1], compare_rect[1]);
            assert_eq!(compare_rect[1], archive_rect[1]);
            assert_eq!(archive_rect[1], restore_rect[1]);
            assert!(rt.overflow_warnings().is_empty());

            let button_fill = |rect: [f32; 4]| {
                rt.instances()
                    .iter()
                    .find(|inst| {
                        inst.radii == [6.; 4]
                            && (0..4).all(|i| (inst.rect[i] - rect[i]).abs() <= 1.)
                    })
                    .map(|inst| inst.fill)
            };
            let compare_fill = button_fill(compare_rect).expect("Compare button fill");
            let archive_fill = button_fill(archive_rect).expect("Archive button fill");
            assert_eq!(archive_fill, compare_fill);
            assert!(archive_fill[3] > 0.99);
            assert!(button_fill(folder_rect).is_none_or(|fill| fill[3] == 0.));

            let tree = format!("{:?}", rt.accessibility_tree());
            assert!(tree.contains("Archive") && !tree.contains("Archive checkpoint"));
            assert!(tree.contains("Compare"));
            assert!(tree.contains("Load checkpoint"));

            click(&mut rt, "clear");
            assert!(matches!(rx.try_recv(), Ok(Job::Archive(ids, false)) if ids == ["new"]));
            assert!(rx.try_recv().is_err());
        }
    }
    #[test]
    fn summary_exports_exact_group_and_cancel_is_inert() {
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        // File -> Export… transitions from selected checkpoint to Timeline with Export open.
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "new"));
        assert!(rt.find("close-export").is_some());
        assert!(rt.find("open-record").is_none());
        assert!(rt.find("organize").is_none());
        assert!(rt.find("share-run").is_none());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "share-summary");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        click(&mut rt, "share-summary");
        rt.resolve_file_dialog(Some(std::env::temp_dir())).unwrap();
        rt.frame(0.1);
        assert!(
            matches!(rx.try_recv(),Ok(Job::Export(_,ids,campfire_core::share::Format::Summary)) if ids==["prior","new"])
        );
        rt.state.busy = false;
        rt.update(|_, tx| tx.scroll_into_view("private-archive"));
        rt.frame(0.1);
        click(&mut rt, "private-archive");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        click(&mut rt, "private-archive");
        rt.resolve_file_dialog(Some(std::env::temp_dir())).unwrap();
        rt.frame(0.1);
        assert!(
            matches!(rx.try_recv(),Ok(Job::Export(_,ids,campfire_core::share::Format::Archive)) if ids==["prior","new"])
        );
        rt.state.busy = false;
        rt.update(|_, tx| tx.scroll_into_view("close-export"));
        rt.frame(0.1);
        click(&mut rt, "close-export");
        assert!(rt.state.journey.is_some());
        assert!(rt.find("share-summary").is_none());
        assert!(rt.find("visit-prior").is_some());
    }
    #[test]
    fn record_picker_targets_selected_checkpoint_and_open_timeline() {
        let mut rt = fixture();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        // Invoking from selected checkpoint transitions to Timeline for context.
        invoke_file_menu(&mut rt, "open-run-history");
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "new"));
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rx.try_recv().is_err());
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "new"));

        // Invoking from open Timeline targets the current Timeline even under active sidebar filters.
        rt.state.query = rune::TextEdit::new("no-such-match");
        rt.frame(0.1);
        assert!(rt.state.history().selected.is_none());
        invoke_file_menu(&mut rt, "open-run-history");
        let path = std::path::PathBuf::from("example.run");
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        rt.frame(0.1);
        assert!(matches!(rx.try_recv(), Ok(Job::Record(id,p)) if id=="new" && p==path));
    }
    #[test]
    fn recorded_choices_are_available_without_a_picker_or_game() {
        let mut rt = sized_fixture((840., 560.), true);
        rt.state.book.points[0].state["metric_card_choices"] =
            json!([{"floor":2,"picked":"SKIP","not_picked":["Inflame"]}]);
        rt.frame(0.);
        click(&mut rt, "open-run");
        // Recorded outcomes and alternatives show immediately.
        assert!(rt.find("metrics").is_none());
        let before = format!("{:?}", rt.accessibility_tree());
        assert!(before.contains("Card reward"));
        assert!(!before.contains("Skipped"));
        assert!(before.contains("Inflame"));
        assert!(!before.contains("(picked)"));
        assert!(rt.overflow_warnings().is_empty());
    }
    #[test]
    fn native_file_dialog_feature_is_compiled_and_picker_options_are_configured() {
        // Fails to compile if Rune's `native-file-dialog` feature is omitted from Cargo.toml.
        let _ = rune::FileDialogs::native();

        let root =
            std::env::temp_dir().join(format!("campfire-picker-opts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let profile_runs = root.join("runs/IRONCLAD");
        std::fs::create_dir_all(&profile_runs).unwrap();

        for (size, dark) in [((840., 560.), true), ((970., 690.), false)] {
            let mut rt = sized_fixture(size, dark);
            let (tx, _rx) = std::sync::mpsc::channel();
            rt.state.tx = Some(tx);
            rt.state.game_dir = Some(root.clone());
            rt.frame(0.);

            invoke_file_menu(&mut rt, "open-run-history");
            assert!(rt.state.journey.is_some());
            let (kind, opts) = rt
                .file_dialog()
                .expect("File -> Open Run History… should open file dialog");
            assert_eq!(kind, rune::FileDialogKind::Open);
            assert_eq!(opts.directory.as_ref(), Some(&profile_runs));
            assert_eq!(
                opts.filters,
                vec![("Run history".into(), vec!["run".into()])]
            );
            assert!(!opts.add_to_recent);
            assert!(!opts.title.is_empty());
            assert!(opts.message.as_deref().is_some_and(|m| !m.is_empty()));
            rt.resolve_file_dialog(None).unwrap();
            rt.frame(0.1);

            invoke_file_menu(&mut rt, "export-run");
            assert!(rt.overflow_warnings().is_empty());
            click(&mut rt, "share-summary");
            let (kind, opts) = rt
                .file_dialog()
                .expect("Save summary & CSV… should open folder dialog");
            assert_eq!(kind, rune::FileDialogKind::Folder);
            assert!(!opts.add_to_recent);
            assert!(!opts.title.is_empty());
            assert_eq!(opts.message.as_deref(), Some(opts.title.as_str()));
            rt.resolve_file_dialog(None).unwrap();
            rt.frame(0.1);

            rt.update(|_, tx| tx.scroll_into_view("private-archive"));
            rt.frame(0.1);
            click(&mut rt, "private-archive");
            let (kind, opts) = rt
                .file_dialog()
                .expect("Export private archive… should open folder dialog");
            assert_eq!(kind, rune::FileDialogKind::Folder);
            assert!(!opts.add_to_recent);
            assert!(!opts.title.is_empty());
            assert_eq!(opts.message.as_deref(), Some(opts.title.as_str()));
            rt.resolve_file_dialog(None).unwrap();
            rt.frame(0.1);
            assert!(rt.overflow_warnings().is_empty());
        }

        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn timeline_controls_report_errors_and_preserve_modal_state() {
        for dark in [true, false] {
            let mut rt = sized_fixture((840., 560.), dark);
            rt.frame(0.);
            click(&mut rt, "open-run");
            // Removed toolbar buttons stay absent; empty metrics + no matched .run hides Show recorded decisions.
            assert!(rt.find("open-record").is_none());
            assert!(rt.find("organize").is_none());
            assert!(rt.find("share-run").is_none());
            assert!(rt.find("metrics").is_none());

            // Unavailable archive reports an error toast instead of silently dropping actions.
            invoke_file_menu(&mut rt, "open-run-history");
            assert!(rt.file_dialog().is_none());
            assert!(rt.find("toast").is_some());
            click(&mut rt, "dismiss-error");
            assert!(rt.find("toast").is_none());

            open_context_menu(&mut rt, "new");
            rt.resolve_popup(Some("collection")).unwrap();
            rt.frame(0.1);
            assert!(rt.overflow_warnings().is_empty());
            press(&mut rt, Key::Text("Attempt 2".into()));
            assert!(rt.overflow_warnings().is_empty());
            click(&mut rt, "assign-one");
            assert!(rt.find("toast").is_some());
            click(&mut rt, "dismiss-error");
            assert!(rt.find("toast").is_none());

            invoke_file_menu(&mut rt, "export-run");
            assert!(rt.overflow_warnings().is_empty());
            click(&mut rt, "share-summary");
            assert!(rt.file_dialog().is_none());
            assert!(rt.find("toast").is_some());
            click(&mut rt, "dismiss-error");
            assert!(rt.find("toast").is_none());
            click(&mut rt, "close-run");
        }

        // Gson-roundtripped float floors and skipped boss relics show immediately without a metrics toggle,
        // and sub-panels (Edit Collection, Export, manual .run) cleanly toggle and return to Timeline.
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, _rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.state.book.points[0].state["metric_card_choices"] =
            json!([{"floor": 2.0, "picked": "SKIP", "not_picked": ["Inflame"]}]);
        rt.state.book.points[0].state["metric_boss_relics"] =
            json!([{"not_picked": ["Black Star", "Snecko Eye"]}]);
        rt.frame(0.);
        click(&mut rt, "open-run");
        assert!(rt.find("metrics").is_none());
        assert!(rt.find("timeline-origin").is_none());
        assert!(rt.find("timeline-sections").is_some());
        let tree = format!("{:?}", rt.accessibility_tree());
        assert!(!tree.contains("Recorded decisions"));
        assert!(!tree.contains("distinct floors"));
        assert!(tree.contains("Card reward"));
        assert!(tree.contains("Boss relic"));
        assert!(tree.contains("Black Star, Snecko Eye"));
        assert!(!tree.contains("(picked)"));
        assert!(!tree.contains("Skipped"));

        open_context_menu(&mut rt, "new");
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        assert!(rt.find("timeline-origin").is_none());
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.find("timeline-origin").is_none());

        // Cancelling Open Run History while Export is open preserves the Export sub-panel.
        invoke_file_menu(&mut rt, "open-run-history");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        assert!(rt.find("share-summary").is_some());

        // Loading a manual .run record clears editing/sharing and renders a distinct manual panel.
        let record = crate::record::Record::active(&rt.state.book.points[0]).unwrap();
        rt.update(|s, _| s.journey.as_mut().unwrap().open_record(record));
        rt.frame(0.1);
        assert!(rt.find("close-record").is_some());
        assert!(rt.find("timeline-manual").is_some());
        assert!(rt.find("visit-new").is_none());
        assert!(rt.find("open-record").is_none());
        assert!(rt.find("organize").is_none());
        assert!(rt.find("share-run").is_none());
        assert!(rt.find("metrics").is_none());
        click(&mut rt, "close-record");
        assert!(rt.find("close-record").is_none());
        assert!(rt.find("timeline-manual").is_none());
        assert!(rt.find("share-summary").is_none());
        assert!(rt.find("collection-name").is_none());
        assert!(rt.find("timeline-origin").is_none());
        assert!(rt.find("timeline-sections").is_some());
        assert!(rt.find("visit-new").is_some());

        // If the worker becomes busy before a file picker closes, callback shows an error toast,
        // and the error toast does not block context-menu actions behind it.
        invoke_file_menu(&mut rt, "open-run-history");
        rt.state.busy = true;
        rt.resolve_file_dialog(Some(std::path::PathBuf::from("late.run")))
            .unwrap();
        rt.frame(0.1);
        assert!(rt.find("toast").is_some());
        rt.state.busy = false;
        open_context_menu(&mut rt, "new");
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        assert!(rt.find("collection-name").is_some());
        click(&mut rt, "dismiss-error");
        assert!(rt.find("toast").is_none());
    }
    #[test]
    fn relocated_menu_commands_handle_no_selection_busy_modal_filtered_and_keyboard_cases() {
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);

        // Filtered empty state: no selection reports a visible toast and opens neither picker nor Timeline.
        rt.state.query = rune::TextEdit::new("no-matching-card");
        rt.frame(0.1);
        assert!(rt.state.history().selected.is_none());
        invoke_file_menu(&mut rt, "open-run-history");
        assert!(rt.file_dialog().is_none());
        assert!(rt.state.journey.is_none());
        assert!(rt.find("toast").is_some());
        click(&mut rt, "dismiss-error");

        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.state.journey.is_none());
        assert!(rt.find("toast").is_some());
        click(&mut rt, "dismiss-error");

        // Collapsed runs also mean no selected checkpoint.
        rt.state.query.clear();
        rt.frame(0.1);
        click(&mut rt, "run-new");
        assert!(rt.state.history().selected.is_none());
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.state.journey.is_none());
        assert!(rt.find("toast").is_some());
        click(&mut rt, "dismiss-error");
        click(&mut rt, "run-new");

        // Busy blocks File menu commands and disables Edit Collection… in the contextual menu.
        rt.state.busy = true;
        invoke_file_menu(&mut rt, "open-run-history");
        assert!(rt.file_dialog().is_none());
        assert!(rt.state.journey.is_none());
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.state.journey.is_none());
        open_context_menu(&mut rt, "prior");
        assert!(matches!(
            rt.resolve_popup(Some("collection")),
            Err(rune::PopupMenuError::Disabled(_))
        ));
        rt.resolve_popup(None).unwrap();
        rt.frame(0.1);
        rt.state.busy = false;

        // Modal states (note editor, pending confirmation, health panel, About dialog) block menu commands.
        rt.state.note = Some(rune::TextEdit::new("draft"));
        invoke_file_menu(&mut rt, "open-run-history");
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.file_dialog().is_none() && rt.state.journey.is_none());
        rt.state.note = None;

        rt.state.pending = Some(crate::Confirmation {
            question: "Move?".into(),
            ids: vec!["new".into()],
            delete: false,
        });
        invoke_file_menu(&mut rt, "open-run-history");
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.file_dialog().is_none() && rt.state.journey.is_none());
        open_context_menu(&mut rt, "prior");
        assert!(matches!(
            rt.resolve_popup(Some("collection")),
            Err(rune::PopupMenuError::Disabled(_))
        ));
        rt.resolve_popup(None).unwrap();
        rt.state.pending = None;

        rt.state.health = Some(crate::restore::Health {
            last_scan: None,
            last_success: None,
            game: None,
            warnings: vec![],
            copies: vec![],
        });
        invoke_file_menu(&mut rt, "open-run-history");
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.file_dialog().is_none() && rt.state.journey.is_none());
        rt.state.health = None;

        rt.state.set_about(true);
        invoke_file_menu(&mut rt, "open-run-history");
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.file_dialog().is_none() && rt.state.journey.is_none());
        rt.state.set_about(false);

        // Active filter with a matching checkpoint transitions to Timeline while preserving the filter.
        rt.state.query = rune::TextEdit::new("41");
        rt.frame(0.1);
        assert_eq!(rt.state.history().selected.unwrap().id, "other");
        rt.key(KeyEvent {
            key: Key::Command('e'),
            mods: rune::Mods::CMD | rune::Mods::SHIFT,
        });
        rt.frame(0.2);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "other"));
        assert!(rt.find("share-summary").is_some());
        assert_eq!(rt.state.query.text, "41");

        // Escape steps back from Export to Timeline, then back to the checkpoint.
        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "other"));
        assert!(rt.find("share-summary").is_none());
        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.is_none());
        assert_eq!(rt.state.query.text, "41");

        // Keyboard Cmd/Ctrl+O opens the .run picker from selected checkpoint and transitions to Timeline.
        rt.key(KeyEvent {
            key: Key::Command('o'),
            mods: rune::Mods::CMD,
        });
        rt.frame(0.2);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "other"));
        assert!(rt.file_dialog().is_some());
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.1);
        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.is_none());
        rt.state.query.clear();
        rt.frame(0.1);

        // Comparison mode transitions cleanly to Timeline on the active endpoint.
        click(&mut rt, "start-compare");
        click(&mut rt, "prior");
        assert_eq!(rt.state.active_id(), "prior");
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.state.baseline.is_none());
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "prior"));
        assert!(rt.find("share-summary").is_some());
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);

        // Contextual menu Edit Collection… targets the right-clicked checkpoint even when unselected,
        // focuses the collection input, and Escape cancels cleanly back to Timeline.
        click(&mut rt, "new");
        assert_eq!(rt.state.history().selected.unwrap().id, "new");
        open_context_menu(&mut rt, "prior");
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "prior"));
        assert!(rt.find("collection-name").is_some());
        assert!(format!("{:?}", rt.accessibility_tree()).contains("Organize from Floor 9"));
        assert!(rt.overflow_warnings().is_empty());
        press(&mut rt, Key::Text("Split branch".into()));
        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "prior"));
        assert!(rt.find("collection-name").is_none());
        assert!(rx.try_recv().is_err());

        // Cancel button in the inline collection editor also returns to Timeline without saving.
        open_context_menu(&mut rt, "prior");
        let popup = rt.popup_menu().expect("checkpoint context menu");
        let edit_collection = popup
            .find("collection")
            .expect("Edit Collection… menu item");
        assert_eq!(edit_collection.title(), "Edit Collection…");
        assert_eq!(edit_collection.access_key_char(), Some('c'));
        assert!(edit_collection.is_enabled());
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        click(&mut rt, "close-organizer");
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "prior"));
        assert!(rt.find("collection-name").is_none());
        assert!(rx.try_recv().is_err());
        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.is_none());

        // Keyboard context-menu access (Shift+F10 on a focused checkpoint row) opens Edit Collection….
        click(&mut rt, "new");
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, "prior");
        rt.key(KeyEvent {
            key: Key::Function(10),
            mods: rune::Mods::SHIFT,
        });
        rt.frame(0.1);
        assert!(
            rt.popup_menu()
                .and_then(|menu| menu.find("collection"))
                .is_some()
        );
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "prior"));
        assert!(rt.find("collection-name").is_some());
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.is_none());

        // Archived checkpoints also work for File -> Export…, File -> Open Run History…, and Edit Collection….
        let root = std::env::temp_dir().join(format!(
            "campfire-relocated-archived-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book = rt.state.book.clone();
        store
            .edit(&["other".into()], None, Some(true), false)
            .unwrap();
        rt.state.set_book(store.book.clone());
        click(&mut rt, "bin");
        assert!(rt.state.cleared);
        assert_eq!(rt.state.history().selected.unwrap().id, "other");
        invoke_file_menu(&mut rt, "export-run");
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "other"));
        assert!(rt.find("share-summary").is_some());
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);
        open_context_menu(&mut rt, "other");
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        assert!(rt.state.journey.as_ref().is_some_and(|p| p.id == "other"));
        assert!(rt.find("collection-name").is_some());
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);

        // Empty Archive tab (no checkpoints) shows a visible toast on menu invocation.
        store
            .edit(&["other".into()], None, Some(false), false)
            .unwrap();
        rt.state.set_book(store.book.clone());
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        rt.frame(0.1);
        assert!(rt.state.history().selected.is_none());
        invoke_file_menu(&mut rt, "open-run-history");
        assert!(rt.file_dialog().is_none());
        assert!(rt.find("toast").is_some());
        click(&mut rt, "dismiss-error");
    }
    #[test]
    fn ribbon_hover_and_keyboard_toggle() {
        let mut rt = sized_fixture((840., 560.), true);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        let (x, y) = rt.find("bookmark").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.1);
        assert!(rt.find("bookmark-tip").is_some());
        rt.pointer_move(1., 1.);
        rt.frame(0.2);
        assert!(rt.find("bookmark-tip").is_none());
        rt.update(|_, tx| tx.focus("bookmark", true));
        rt.frame(0.3);
        assert!(rt.state.mark_focus && rt.find("bookmark-tip").is_some());
        press(&mut rt, Key::Text(" ".into()));
        assert!(matches!(rx.try_recv(),Ok(Job::Bookmark(id,true)) if id=="new"));
    }
    #[test]
    fn split_and_rejoin_preserves_archive_boundaries() {
        let mut rt = fixture();
        let root =
            std::env::temp_dir().join(format!("campfire-ui-collections-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book = rt.state.book.clone();
        store
            .organize(&["new".into()], Some("Replay"), Some(true))
            .unwrap();
        rt.state.book = store.book.clone();
        assert_eq!(rt.state.history().groups.len(), 3);
        assert!(rt.state.previous("new").is_none());
        rt.state.query = rune::TextEdit::new("is:bookmark");
        assert_eq!(rt.state.history().count, 1);
        store
            .organize(&["prior".into()], Some("Replay"), None)
            .unwrap();
        store
            .edit(&["prior".into()], None, Some(true), false)
            .unwrap();
        rt.state.book = store.book.clone();
        assert_eq!(rt.state.previous("new").unwrap().id, "prior");
        crate::journey::jump(&mut rt.state, "prior");
        assert!(rt.state.cleared);
        assert_eq!(rt.state.history().selected.unwrap().id, "prior");
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn curate_and_visit_run() {
        let mut rt = sized_fixture((840., 560.), false);
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "open-run");
        assert!(rt.find("visit-prior").is_some());
        assert!(rt.find("visit-other").is_none());
        assert!(rt.overflow_warnings().is_empty());
        open_context_menu(&mut rt, "new");
        rt.resolve_popup(Some("collection")).unwrap();
        rt.frame(0.1);
        press(&mut rt, Key::Text("Second try".into()));
        click(&mut rt, "assign-newer");
        assert!(matches!(rx.try_recv(),Ok(Job::Collect(ids,n)) if ids==["new"] && n=="Second try"));
        rt.state.busy = false;
        click(&mut rt, "close-organizer");
        assert!(rt.find("visit-prior").is_some());
        rt.update(|_, tx| tx.scroll_into_view("visit-prior"));
        rt.frame(0.1);
        click(&mut rt, "visit-prior");
        assert_eq!(rt.state.selected, "prior");
        click(&mut rt, "bookmark");
        assert!(matches!(rx.try_recv(),Ok(Job::Bookmark(id,true)) if id=="prior"));
    }
    #[test]
    fn stacked_timeline_renders_grouped_outcomes_checkpoint_navigation_and_themes() {
        for (size, dark) in [
            ((840., 560.), true),
            ((840., 560.), false),
            ((970., 690.), true),
            ((970., 690.), false),
        ] {
            let mut rt = App::new(AppSpec {
                on_key: Some(key),
                poll: Some(toast::poll),
                ..AppSpec::new("Campfire", size, State::default, view)
            })
            .headless_runtime(size, Env::new(dark, 1.));
            rt.state.set_names(crate::names::Names::with_text(
                json!({
                    "Strike_R": {"NAME": "Strike"},
                    "Pommel Strike": {"NAME": "Pommel Strike"},
                    "Cleave": {"NAME": "Cleave"},
                    "Shrug It Off": {"NAME": "Shrug It Off"},
                    "Anger": {"NAME": "Anger"},
                    "Flex": {"NAME": "Flex"},
                    "Skim": {"NAME": "Skim"}
                }),
                json!({
                    "Anchor": {"NAME": "Anchor"},
                    "Astrolabe": {"NAME": "Astrolabe"},
                    "Tiny House": {"NAME": "Tiny House"},
                    "Black Star": {"NAME": "Black Star"}
                }),
            ));

            let root = std::env::temp_dir().join(format!(
                "campfire-stacked-{}-{}-{}",
                std::process::id(),
                size.0 as u32,
                dark
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let mut store = crate::Store::open(root.clone(), None).unwrap();

            let f1 = Point {
                id: "f1".into(),
                name: "IRONCLAD.autosave".into(),
                date: 10.,
                digest: String::new(),
                state: json!({
                    "seed": 55,
                    "ascension_level": 10,
                    "floor_num": 1,
                    "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                    "post_combat": false,
                    "current_health": 80,
                    "max_health": 80,
                    "gold": 99,
                    "cards": [{"id": "Strike_R"}],
                    "relics": ["Burning Blood"],
                    "metric_playtime": 10
                }),
            };
            let f19_before = Point {
                id: "f19-before".into(),
                name: "IRONCLAD.autosave".into(),
                date: 100.,
                digest: String::new(),
                state: json!({
                    "seed": 55,
                    "ascension_level": 10,
                    "floor_num": 19,
                    "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                    "post_combat": false,
                    "current_health": 60,
                    "max_health": 80,
                    "gold": 120,
                    "cards": [{"id": "Strike_R"}],
                    "relics": ["Burning Blood"],
                    "metric_playtime": 100,
                    "metric_path_per_floor": ["M", "?", "$", "R", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "B", null, "M"],
                    "metric_path_taken": ["M", "?", "$", "R", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "BOSS", "M", "M"]
                }),
            };
            let f19_after = Point {
                id: "f19-after".into(),
                name: "IRONCLAD.autosave".into(),
                date: 120.,
                digest: String::new(),
                state: json!({
                    "seed": 55,
                    "ascension_level": 10,
                    "floor_num": 19,
                    "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                    "post_combat": true,
                    "current_health": 54,
                    "max_health": 80,
                    "gold": 138,
                    "cards": [{"id": "Strike_R"}, {"id": "Pommel Strike"}],
                    "relics": ["Burning Blood", "Anchor"],
                    "metric_playtime": 120,
                    "metric_path_per_floor": ["M", "?", "$", "R", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "B", null, "M", "M"],
                    "metric_path_taken": ["M", "?", "$", "R", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "M", "BOSS", "M", "M"],
                    "metric_current_hp_per_floor": [74, 79, 79, 79, 79, 79, 79, 79, 79, 79, 79, 79, 79, 79, 79, 70, 70, 60, 54],
                    "metric_gold_per_floor": [115, 115, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 120, 120, 120, 138],
                    "metric_damage_taken": [{"floor": 19, "enemies": "Chosen"}],
                    "metric_card_choices": [
                        {"floor": 19, "picked": "Pommel Strike", "not_picked": ["Cleave", "Shrug It Off"]},
                        {"floor": 19, "picked": "SKIP", "not_picked": ["Anger", "Flex"]}
                    ],
                    "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Donut"}],
                    "metric_items_purchased": ["Skim"],
                    "metric_item_purchase_floors": [3],
                    "metric_items_purged": ["Strike_R"],
                    "metric_items_purged_floors": [3],
                    "metric_relics_obtained": [{"floor": 3, "key": "Anchor"}],
                    "metric_campfire_choices": [{"floor": 4, "key": "SMITH", "data": "Strike_R"}],
                    "metric_potions_obtained": [{"floor": 19, "key": "Fire Potion"}],
                    "metric_boss_relics": [
                        {"picked": "Astrolabe", "not_picked": ["Tiny House", "Black Star"]},
                        {"not_picked": ["Tiny House"]}
                    ]
                }),
            };
            store.book.points = vec![f19_after.clone(), f19_before.clone(), f1.clone()];
            store
                .edit(
                    &["f19-before".into()],
                    Some("Before Chosen"),
                    Some(true),
                    false,
                )
                .unwrap();
            store
                .organize(&["f19-after".into()], None, Some(true))
                .unwrap();
            rt.state.set_book(store.book.clone());
            drop(store);
            std::fs::remove_dir_all(&root).unwrap();

            // Select the EARLY Floor 1 anchor and open Timeline.
            rt.frame(0.);
            click(&mut rt, "f1");
            click(&mut rt, "open-run");
            assert!(rt.find("metrics").is_none());
            assert!(rt.overflow_warnings().is_empty());

            let tree = format!("{:?}", rt.accessibility_tree());
            // Spaced metadata and structured floor outcomes appear immediately without long route strings.
            assert!(!tree.contains("1 Combat · 2"));
            assert!(tree.contains("Floor 19"));
            assert!(tree.contains("Mystery → Event"));
            assert!(tree.contains("Encounter"));
            assert!(tree.contains("Chosen"));
            assert!(tree.contains("Card reward"));
            assert!(tree.contains("Cleave, Pommel Strike (picked), Shrug It Off"));
            assert!(!tree.contains("Skipped"));
            assert!(tree.contains("Event"));
            assert!(tree.contains("Big Fish"));
            assert!(tree.contains("Choice"));
            assert!(tree.contains("Donut"));
            assert!(tree.contains("Purchased"));
            assert!(tree.contains("Skim"));
            assert!(tree.contains("Removed"));
            assert!(tree.contains("Strike"));
            assert!(tree.contains("Relic"));
            assert!(tree.contains("Anchor"));
            assert!(tree.contains("Campfire"));
            assert!(tree.contains("Smith: Strike"));
            assert!(tree.contains("Potion"));
            assert!(tree.contains("Fire Potion"));
            assert!(tree.contains("Boss relic"));
            assert!(tree.contains("Astrolabe (picked), Black Star, Tiny House"));
            assert!(tree.contains("-6 HP"));
            assert!(tree.contains("+18 gold"));
            assert!(rt.find("visit-f1").is_some());
            assert!(rt.find("visit-f19-before").is_some());
            assert!(rt.find("visit-f19-after").is_some());
            assert!(tree.contains("Before Chosen"));
            assert!(tree.contains("Floor 19, Before combat, Archived"));
            assert!(tree.contains("Floor 19, After combat, Bookmarked"));
            // Card alternatives are always visible inline.
            assert!(!tree.contains("Not picked:"));
            assert!(tree.contains("Anger, Flex"));

            // Floor 19 is section index 17 (Floor 1..16 + Floor 18 + Floor 19; Floor 17 null skipped).
            rt.update(move |_, tx| tx.scroll_into_view("timeline-section-17"));
            rt.frame(0.1);
            let [fx, fy, _, fh] = rt.presented("timeline-floor-17").unwrap().0;
            let [tx, ty, _, _] = rt.presented("timeline-title-17").unwrap().0;
            let [dx, _, dw, _] = rt.presented("timeline-deltas-17").unwrap().0;
            assert!(
                fy + fh <= ty + 1.,
                "Floor 19 eyebrow should sit above room title"
            );
            assert!(
                (fx - tx).abs() <= 1. && dx > tx && dx + dw <= size.0,
                "HP and gold deltas should align to the right of the floor header"
            );
            rt.update(|_, tx| tx.scroll_into_view("visit-f19-before"));
            rt.frame(0.1);
            click(&mut rt, "visit-f19-before");
            assert!(rt.state.journey.is_none());
            assert!(rt.state.cleared);
            assert_eq!(rt.state.selected, "f19-before");
            assert!(rt.overflow_warnings().is_empty());
        }
    }
    #[test]
    fn timeline_hover_and_focus_preview_cards_relics_and_potions() {
        let mut rt = sized_fixture((840., 560.), true);
        rt.state.set_names(crate::names::Names::with_potions(
            json!({
                "Cleave": {"NAME": "Cleave", "DESCRIPTION": "Deal !D! damage to ALL enemies."},
                "Pommel Strike": {"NAME": "Pommel Strike", "DESCRIPTION": "Deal !D! damage. NL Draw !M! cards."},
                "Shrug It Off": {"NAME": "Shrug It Off", "DESCRIPTION": "Gain !B! Block. NL Draw !M! card."}
            }),
            json!({
                "Anchor": {
                    "NAME": "Anchor",
                    "DESCRIPTIONS": ["Start each combat with #b", " #yBlock."],
                    "FLAVOR": "Heavy."
                }
            }),
            json!({
                "Fire Potion": {
                    "NAME": "Fire Potion",
                    "DESCRIPTIONS": ["Deal #b", " damage."]
                }
            }),
        ));
        let point = Point {
            id: "hover".into(),
            name: "IRONCLAD.autosave".into(),
            date: 1.,
            digest: String::new(),
            state: json!({
                "seed": 9,
                "ascension_level": 0,
                "floor_num": 1,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 70,
                "max_health": 80,
                "gold": 99,
                "cards": [],
                "relics": ["Anchor"],
                "metric_path_per_floor": ["M"],
                "metric_path_taken": ["M"],
                "metric_card_choices": [{
                    "floor": 1,
                    "picked": "Pommel Strike",
                    "not_picked": ["Cleave", "Shrug It Off"]
                }],
                "metric_relics_obtained": [{"floor": 1, "key": "Anchor"}],
                "metric_potions_obtained": [{"floor": 1, "key": "Fire Potion"}]
            }),
        };
        rt.state.book.points = vec![point];
        rt.frame(0.);
        click(&mut rt, "hover");
        click(&mut rt, "open-run");
        assert!(rt.find("timeline-outcome-0-0-offer").is_some());
        for (key, name, body) in [
            ("timeline-outcome-0-0-choice-0", "Cleave", "Deal 8 damage"),
            (
                "timeline-outcome-0-0-choice-1",
                "Pommel Strike",
                "Draw 1 cards.",
            ),
            ("timeline-outcome-0-1-relic", "Anchor", "10 Block."),
            ("timeline-outcome-0-2-potion", "Fire Potion", "20 damage."),
        ] {
            rt.update(|_, tx| tx.scroll_into_view(key));
            rt.frame(0.1);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_move(x, y);
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_some(), "{key}");
            let (hover_key, item) = rt.state.hover.as_ref().unwrap();
            assert_eq!(hover_key, key);
            assert_eq!(item.name, name);
            assert!(item.body.contains(body), "{key}: {}", item.body);
            assert!(rt.overflow_warnings().is_empty(), "{key}");
            rt.pointer_move(5., 5.);
            rt.frame(0.1);
            assert!(rt.state.hover.is_none(), "{key}");
            assert!(rt.find("item-preview").is_none(), "{key}");
            rt.update(|_, tx| tx.focus(key, true));
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_some(), "{key}");
            let (focus_key, item) = rt.state.focus_preview.as_ref().unwrap();
            assert_eq!(focus_key, key);
            assert_eq!(item.name, name);
            rt.update(|_, tx| tx.blur());
            rt.frame(0.1);
            assert!(rt.find("item-preview").is_none(), "{key}");
        }
    }

    #[test]
    fn stacked_timeline_handles_matched_run_revisits_sparse_and_manual_fallback() {
        // 1. Automatically matched .run from an early anchor includes recorded-only floors after last capture.
        let mut rt = sized_fixture((840., 560.), true);
        let f1 = Point {
            id: "early".into(),
            name: "1_THE_SILENT.autosave".into(),
            date: 90.,
            digest: String::new(),
            state: json!({
                "seed": 77,
                "ascension_level": 4,
                "floor_num": 1,
                "is_daily": false,
                "save_date": 978307290000i64,
                "metric_playtime": 90,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                "current_health": 70,
                "max_health": 70,
                "gold": 99,
                "cards": [],
                "relics": []
            }),
        };
        let f3 = Point {
            id: "mid".into(),
            name: "1_THE_SILENT.autosave".into(),
            date: 100.,
            digest: String::new(),
            state: json!({
                "seed": 77,
                "ascension_level": 4,
                "floor_num": 3,
                "is_daily": false,
                "save_date": 978307300000i64,
                "metric_playtime": 100,
                "current_room": "com.megacrit.cardcrawl.rooms.RestRoom",
                "current_health": 67,
                "max_health": 70,
                "gold": 124,
                "cards": [],
                "relics": [],
                "metric_path_per_floor": ["M", "M"],
                "metric_current_hp_per_floor": [70, 67],
                "metric_gold_per_floor": [110, 124],
                "metric_card_choices": [{"floor": 1, "picked": "SKIP", "not_picked": ["Slice"]}]
            }),
        };
        let run_json = json!({
            "seed_played": "77",
            "character_chosen": "THE_SILENT",
            "ascension_level": 4,
            "timestamp": 978307400,
            "playtime": 200,
            "floor_reached": 5,
            "is_daily": false,
            "victory": true,
            "path_per_floor": ["M", "M", "R", "$", "B"],
            "path_taken": ["M", "M", "R", "$", "BOSS"],
            "current_hp_per_floor": [70, 67, 70, 70, 58],
            "gold_per_floor": [110, 124, 124, 60, 160],
            "card_choices": [{"floor": 1, "picked": "SKIP", "not_picked": ["Slice"]}],
            "damage_taken": [{"floor": 5, "enemies": "Slime Boss"}],
            "items_purchased": ["Backflip"],
            "item_purchase_floors": [4],
            "boss_relics": [{"picked": "Runic Pyramid", "not_picked": ["Sozu"]}]
        });
        rt.state.book.points = vec![f3.clone(), f1.clone()];
        rt.state.records.insert(
            ("1_THE_SILENT.autosave".into(), 77),
            Some(std::sync::Arc::new(run_json)),
        );
        rt.frame(0.);
        click(&mut rt, "early");
        click(&mut rt, "open-run");
        let matched_tree = format!("{:?}", rt.accessibility_tree());
        assert!(matched_tree.contains("Matched local .run"));
        assert!(matched_tree.contains("Victory"));
        assert!(matched_tree.contains("Slime Boss"));
        assert!(matched_tree.contains("Backflip"));
        assert!(matched_tree.contains("Runic Pyramid"));
        assert!(matched_tree.contains("Recorded only"));
        assert!(!matched_tree.contains("checkpoint for Floor 5"));
        assert!(rt.find("visit-early").is_some());
        assert!(rt.find("visit-mid").is_some());
        assert!(rt.overflow_warnings().is_empty());

        // 2. Manual fallback inspection (.run) stays distinct from captured checkpoints and supports Escape return.
        let manual_empty = crate::record::Record::completed(
            &json!({
                "seed_played": "77",
                "character_chosen": "THE_SILENT",
                "ascension_level": 4,
                "floor_reached": 1,
                "victory": false
            }),
            &f1,
            "empty.run".into(),
        )
        .unwrap();
        rt.update(|s, _| s.journey.as_mut().unwrap().open_record(manual_empty));
        rt.frame(0.1);
        assert!(rt.find("manual-empty").is_some());
        assert!(rt.find("visit-early").is_none());
        assert!(rt.overflow_warnings().is_empty());

        let manual_rich = crate::record::Record::completed(
            &json!({
                "seed_played": "77",
                "character_chosen": "THE_SILENT",
                "ascension_level": 4,
                "floor_reached": 2,
                "victory": false,
                "path_per_floor": ["M", "?"],
                "path_taken": ["M", "?"],
                "current_hp_per_floor": [65, 55],
                "gold_per_floor": [112, 112],
                "card_choices": [{"floor": 1, "picked": "Neutralize", "not_picked": ["Dagger Spray"]}],
                "event_choices": [{"floor": 2, "event_name": "Scrap Ooze", "player_choice": "Reach Inside"}]
            }),
            &f1,
            "manual.run".into(),
        )
        .unwrap();
        rt.update(|s, _| s.journey.as_mut().unwrap().open_record(manual_rich));
        rt.frame(0.1);
        assert!(rt.find("visit-early").is_none());
        let manual_tree = format!("{:?}", rt.accessibility_tree());
        assert!(manual_tree.contains("Manual run history"));
        assert!(manual_tree.contains("manual.run"));
        assert!(manual_tree.contains("Not matched to captured checkpoints"));
        assert!(manual_tree.contains("Neutralize"));
        assert!(manual_tree.contains("Scrap Ooze"));
        assert!(manual_tree.contains("Dagger Spray"));
        assert!(rt.overflow_warnings().is_empty());

        press(&mut rt, Key::Escape);
        assert!(rt.state.journey.is_some());
        assert!(rt.find("timeline-manual").is_none());
        assert!(rt.find("visit-early").is_some());

        // 3. Sparse run shows meaningful empty state + File -> Open Run History… hint without inventing data.
        let mut sparse = sized_fixture((840., 560.), false);
        sparse.frame(0.);
        click(&mut sparse, "open-run");
        assert!(sparse.find("timeline-empty-metrics").is_some());
        let sparse_tree = format!("{:?}", sparse.accessibility_tree());
        assert!(sparse_tree.contains("No recorded decisions in these checkpoints"));
        assert!(sparse_tree.contains("File → Open Run History…"));
        assert!(sparse.find("visit-prior").is_some());
        assert!(sparse.overflow_warnings().is_empty());

        // 4. Revisit timeline renders distinct Revisit + Restored sections with checkpoints listed separately.
        for dark in [true, false] {
            let mut rev = sized_fixture((840., 560.), dark);
            let root = std::env::temp_dir()
                .join(format!("campfire-revisit-ui-{}-{dark}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(
                root.join("labels.json"),
                r#"{"f2-a":{"attempts":[{"started":"2001-01-01 00:02:30 UTC","visits":[]}]}}"#,
            )
            .unwrap();
            let mut store = crate::Store::open(root.clone(), None).unwrap();
            let f2_a = Point {
                id: "f2-a".into(),
                name: "IRONCLAD.autosave".into(),
                date: 20.,
                digest: String::new(),
                state: json!({
                    "seed": 88,
                    "floor_num": 2,
                    "current_room": "com.megacrit.cardcrawl.rooms.EventRoom",
                    "current_health": 75,
                    "gold": 110,
                    "metric_playtime": 20,
                    "metric_path_per_floor": ["M", "?"],
                    "metric_path_taken": ["M", "?"],
                    "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Banana"}]
                }),
            };
            let f4_a = Point {
                id: "f4-a".into(),
                name: "IRONCLAD.autosave".into(),
                date: 40.,
                digest: String::new(),
                state: json!({
                    "seed": 88,
                    "floor_num": 4,
                    "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                    "current_health": 60,
                    "gold": 130,
                    "metric_playtime": 40
                }),
            };
            let f2_b = Point {
                id: "f2-b".into(),
                name: "IRONCLAD.autosave".into(),
                date: 60.,
                digest: String::new(),
                state: json!({
                    "seed": 88,
                    "floor_num": 2,
                    "current_room": "com.megacrit.cardcrawl.rooms.EventRoom",
                    "current_health": 75,
                    "gold": 110,
                    "metric_playtime": 25,
                    "metric_path_per_floor": ["M", "?"],
                    "metric_path_taken": ["M", "?"],
                    "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Donut"}]
                }),
            };
            store.book.points = vec![f2_b.clone(), f4_a.clone(), f2_a.clone()];
            rev.state.set_book(store.book.clone());
            drop(store);
            std::fs::remove_dir_all(&root).unwrap();

            rev.frame(0.);
            click(&mut rev, "open-run");
            let rev_tree = format!("{:?}", rev.accessibility_tree());
            assert!(rev_tree.contains("Revisit"));
            assert!(rev_tree.contains("Returned from floor 4"));
            assert!(rev_tree.contains("Banana"));
            assert!(rev_tree.contains("Donut"));
            assert!(rev_tree.contains("Scoped per attempt segment"));
            assert!(rev_tree.contains("Restored"));
            assert!(rev.find("visit-f2-a").is_some());
            assert!(rev.find("visit-f2-b").is_some());
            assert!(rev.overflow_warnings().is_empty());

            // Refresh adds another checkpoint to the revisit.
            let f2_b_after = Point {
                id: "f2-b-after".into(),
                name: "IRONCLAD.autosave".into(),
                date: 65.,
                digest: String::new(),
                state: json!({
                    "seed": 88,
                    "floor_num": 2,
                    "current_room": "com.megacrit.cardcrawl.rooms.EventRoom",
                    "post_combat": true,
                    "current_health": 80,
                    "gold": 110,
                    "metric_playtime": 28,
                    "metric_path_per_floor": ["M", "?"],
                    "metric_path_taken": ["M", "?"],
                    "metric_event_choices": [{"floor": 2, "event_name": "Big Fish", "player_choice": "Donut"}]
                }),
            };
            let mut refreshed_book = rev.state.book.clone();
            refreshed_book.points = vec![f2_b_after, f2_b, f4_a, f2_a];
            rev.update(|s, _| s.set_book(refreshed_book));
            rev.frame(0.1);
            assert!(rev.find("visit-f2-a").is_some());
            assert!(rev.find("visit-f2-b").is_some());
            assert!(rev.find("visit-f2-b-after").is_some());

            rev.update(|_, tx| tx.scroll_into_view("visit-f2-b"));
            rev.frame(0.1);
            click(&mut rev, "visit-f2-b");
            assert!(rev.state.journey.is_none());
            assert_eq!(rev.state.selected, "f2-b");
            assert!(rev.overflow_warnings().is_empty());
        }
    }
    #[test]
    fn groups_shortcuts_and_comparison() {
        let mut rt = fixture();
        rt.frame(0.);
        assert_eq!(rt.state.history().groups.len(), 2);
        assert!(rt.find("other").is_none());
        assert_eq!(rt.state.previous("new").unwrap().id, "prior");
        assert!(rt.state.previous("other").is_none());
        click(&mut rt, "clear-visible");
        assert_eq!(rt.state.pending.as_ref().unwrap().ids, ["new", "prior"]);
        click(&mut rt, "cancel");
        click(&mut rt, "run-other");
        assert!(rt.find("other").is_some());
        click(&mut rt, "run-other");
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, "prior");
        press(&mut rt, Key::Up);
        assert_eq!(rt.state.selected, "new");
        press(&mut rt, Key::Command('n'));
        assert!(rt.find("note-editor").is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.state.note.is_none());
        press(&mut rt, Key::Command('f'));
        press(&mut rt, Key::Text("41".into()));
        assert_eq!(rt.state.query.text, "41");
        assert!(rt.find("other").is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.state.query.text.is_empty());
        rt.frame(0.5);
        let (x, y) = rt.find("new").unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.1);
        rt.resolve_popup(Some("compare")).unwrap();
        rt.frame(0.4);
        assert!(rt.find("comparison").is_some());
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "end-compare");
        assert!(rt.state.baseline.is_none());
    }
    #[test]
    fn undo_recovers_every_archived_id() {
        let mut rt = fixture();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        rt.update(|s, tx| {
            toast::show(
                s,
                tx,
                Ok("2 checkpoints archived".into()),
                vec!["new".into(), "prior".into()],
            )
        });
        for _ in 0..30 {
            rt.frame(0.1);
        }
        click(&mut rt, "undo-archive");
        assert!(matches!(rx.try_recv(),Ok(Job::Recover(ids)) if ids==["new","prior"]));
    }
    #[test]
    #[ignore = "requires installed game"]
    fn filtered_last_row_matches_full_rows() {
        let game = crate::paths().unwrap().1;
        for (size, above) in [
            ((840., 560.), "card-EmptyMind+-0"),
            ((970., 760.), "card-EmptyMind+-0"),
            ((1100., 760.), "card-EmptyMind+-0"),
            ((1280., 760.), "card-EmptyMind+-0"),
            ((1360., 760.), "card-ForeignInfluence+-0"),
        ] {
            let mut rt = App::new(AppSpec::new("Campfire", size, State::default, view))
                .headless_runtime(size, Env::new(true, 1.));
            rt.state.names = crate::names::Names::load(&game);
            let cards: Vec<_> = [
                ("EmptyMind", 1),
                ("ForeignInfluence", 0),
                ("ForeignInfluence", 1),
                ("MentalFortress", 1),
                ("MentalFortress", 1),
                ("Adaptation", 1),
                ("Adaptation", 1),
                ("TalkToTheHand", 1),
                ("Tantrum", 1),
                ("Strike_P", 0),
            ]
            .into_iter()
            .map(|(id, upgrades)| json!({"id":id,"upgrades":upgrades}))
            .collect();
            rt.state.book.points.push(Point {
                id:"watcher".into(),name:"WATCHER.autosave".into(),date:0.,digest:String::new(),
                state:json!({"floor_num":34,"seed":1,"current_health":53,"max_health":72,"gold":371,"cards":cards,"relics":[]}),
            });
            rt.frame(0.);
            click(&mut rt, "deck-uncommon");
            rt.frame(0.5);
            let [x, _, width, _] = rt.presented(above).unwrap().0;
            let [last_x, _, last_width, _] = rt.presented("card-Tantrum+-0").unwrap().0;
            assert_eq!(last_width, width, "{size:?}");
            assert_eq!(last_x, x, "{size:?}");
            let jar = game.join("desktop-1.0.jar");
            rt.state.art.frames = crate::card_frame::Frames::load(&jar);
            for id in ["MentalFortress", "EmptyMind", "Tantrum"] {
                let path = rt.state.names.preview(id, 0).unwrap().path;
                rt.state
                    .art
                    .insert(path.clone(), crate::preview::load(&jar, &path).unwrap());
            }
            click(&mut rt, "deck-grid");
            assert!(rt.find("grid-Strike_P-0").is_none());
            assert!(rt.find("stack-MentalFortress+-0").is_some());
            assert!(rt.find("stack-EmptyMind+-0").is_none());
            let [first, _, w, h] = rt.presented("grid-EmptyMind+-0").unwrap().0;
            let [end, _, ew, eh] = rt.presented("grid-Tantrum+-0").unwrap().0;
            assert_eq!((w, h), (ew, eh));
            assert!(((end - first) / (w + 10.) - ((end - first) / (w + 10.)).round()).abs() < 0.01);
            if let Some(warning) = rt.overflow_warnings().into_iter().next() {
                panic!("{size:?} {}", warning.message)
            }
            click(&mut rt, "deck-list");
            assert!(rt.find(above).is_some());
            assert!(rt.find("card-Strike_P-0").is_none());
        }
    }
    #[test]
    #[ignore = "requires installed game"]
    fn filter_interactions() {
        let mut rt = fixture();
        let game = crate::paths().unwrap().1;
        rt.state.names = crate::names::Names::load(&game);
        for id in ["Anchor", "Ginger"] {
            let path = rt.state.names.relic_info[id].path.clone();
            rt.state.art.insert(
                path.clone(),
                crate::preview::load(&game.join("desktop-1.0.jar"), &path).unwrap(),
            );
        }
        rt.frame(0.);
        let basic = "card-Strike_R-0";
        let rare = "card-Bludgeon-0";
        let before = rt.presented(basic).unwrap().0;
        let (x, y) = rt.find("deck-rare").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.4);
        assert_eq!(rt.presented(basic).unwrap().0, before);
        assert!(rt.presented(basic).unwrap().1 < 0.7);
        assert_eq!(rt.presented(rare).unwrap().1, 1.);
        click(&mut rt, "deck-rare");
        assert!(rt.find(basic).is_none() && rt.find(rare).is_some());
        click(&mut rt, "deck-rare");
        assert!(rt.find(basic).is_some());
        click(&mut rt, "deck-upgraded");
        assert!(rt.find("card-Strike_R+-0").is_some() && rt.find(rare).is_none());
        click(&mut rt, "relics-rare");
        assert!(rt.find("relic-0-Anchor").is_none() && rt.find("relic-1-Ginger").is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.find("relic-0-Anchor").is_some() && rt.find(basic).is_some());
        click(&mut rt, "deck-rare");
        click(&mut rt, "prior");
        assert!(rt.find(basic).is_some());
        assert!(rt.overflow_warnings().is_empty());
    }
}
