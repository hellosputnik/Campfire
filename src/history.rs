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
    practice: bool,
    has_replay: bool,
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
                bookmarked: tag.is_some_and(|t| t.bookmarked),
                practice: tag.is_some_and(|t| t.practice),
                has_replay: !book.attempts(p).is_empty(),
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
        let need_text = change.is_none()
            && !q.is_empty()
            && !matches!(q, "is:bookmark" | "is:practice" | "is:replay");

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

        let selected_run_id = if self.selected.is_empty() {
            None
        } else {
            idx.id_to_idx
                .get(&self.selected)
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
                None if q == "is:practice" => entry.practice,
                None if q == "is:replay" => entry.has_replay,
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
        let selected = if self.selected.is_empty() {
            visible.first().copied()
        } else {
            visible
                .iter()
                .copied()
                .find(|p| p.id == self.selected)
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
        let selected_run = if self.selected.is_empty() {
            None
        } else {
            self.book
                .points
                .iter()
                .find(|p| p.id == self.selected)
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
                    None if q == "is:practice" => self.book.is_practice(p),
                    None if q == "is:replay" => !self.book.attempts(p).is_empty(),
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
        let selected = if self.selected.is_empty() {
            visible.first().copied()
        } else {
            visible
                .iter()
                .copied()
                .find(|p| p.id == self.selected)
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
        Key::Escape if s.replay.is_some() => {
            s.replay = None;
            s.clear_preview();
        }
        _ if s.replay.is_some() => return false,
        Key::Escape if s.journey.is_some() => {
            s.journey = None;
            s.clear_preview();
        }
        _ if s.journey.is_some() => return false,
        Key::Escape if s.pending.is_some() => {
            s.pending = None;
            s.clear_preview();
        }
        _ if s.pending.is_some() => return false,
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
            rt.state.book.points.push(Point{id:id.into(),name:"IRONCLAD.autosave".into(),date:0.,digest:String::new(),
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
            "is:practice",
            "is:replay",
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
        for w in rt.overflow_warnings() {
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
        for warning in rt.overflow_warnings() {
            panic!("{}", warning.message)
        }
    }

    #[test]
    fn adaptive_plot() {
        for n in [2, 3, 40] {
            let mut rt = sized_fixture((840., 560.), true);
            rt.state.book.points[1].name = "THE_SILENT.autosave".into();
            for i in 2..n {
                let mut point = rt.state.book.points[0].clone();
                point.id = format!("middle-{i}");
                point.state["floor_num"] = json!(i);
                rt.state.book.points.insert(1, point);
            }
            rt.state.book.points.last_mut().unwrap().state["gold"] = json!(200);
            rt.state.start_comparison("new");
            rt.state.select("prior");
            rt.frame(0.4);
            let end = format!("plot-point-{}", n - 1);
            let (x, y) = rt.find("plot-point-0").unwrap();
            let (x2, y2) = rt.find(&end).unwrap();
            assert!(x2 - x > 430. && (y - y2).abs() < 1.);
            assert!(rt.find("metric-relics").is_some());
            click(&mut rt, "plot-gold");
            assert!(rt.find(&end).unwrap().1 < rt.find("plot-point-0").unwrap().1);
            if n > 2 {
                click(&mut rt, "timeline");
                assert!(rt.find("floor-list").is_some());
                assert!(rt.find("metric-gold").is_some());
            }
            for w in rt.overflow_warnings() {
                panic!("{}", w.message)
            }
            click(&mut rt, "swap-compare");
            assert!(rt.find(&end).unwrap().1 > rt.find("plot-point-0").unwrap().1);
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
    fn choose_any_checkpoint_and_swap() {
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
            assert_eq!(rt.state.selected, "other");
            assert!(rt.find("metric-gold").is_some());
            assert!(rt.find("diff-Deck-0").is_some());
            assert!(rt.find("diff-Relics-0").is_some());
            for w in rt.overflow_warnings() {
                panic!("{}", w.message)
            }
            click(&mut rt, "swap-compare");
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
        for (key, part) in [
            ("diff-Deck-0-from", "card-type"),
            ("diff-Relics-0-from", "relic-tier"),
        ] {
            let (x, y) = rt.find(key).unwrap();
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
    fn replay_links_and_comparisons_use_only_selected_endpoints() {
        let mut rt = sized_fixture((840., 560.), true);
        let root = std::env::temp_dir().join(format!("campfire-replays-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let labels = json!({"prior":{"cleared":false,"label":"","practice":true,"attempts":[
            {"started":"2026-01-01 10:00:00 UTC","visits":["first"]},
            {"started":"2026-01-01 11:00:00 UTC","visits":["new"]}
        ]}});
        std::fs::write(
            root.join("labels.json"),
            serde_json::to_vec(&labels).unwrap(),
        )
        .unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book.points = rt.state.book.points.clone();
        let mut first = store.book.points[0].clone();
        first.id = "first".into();
        first.state["floor_num"] = json!(12);
        store.book.points.insert(1, first);
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        for q in ["is:replay", "is:practice"] {
            rt.state.query = rune::TextEdit::new(q);
            assert_eq!(rt.state.history().selected.unwrap().id, "prior");
        }
        rt.state.query.clear();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "replays");
        assert!(rt.overflow_warnings().is_empty());
        click(&mut rt, "link-prior-1");
        assert!(
            matches!(rx.try_recv(),Ok(Job::Link(root,1,id,false)) if root=="prior" && id=="new")
        );
        rt.state.busy = false;
        click(&mut rt, "previous-prior-1");
        assert!(rt.find("compare-replay").is_some());
        assert!(rt.find("range-plot").is_none());
        assert_eq!(rt.state.baseline.as_deref(), Some("first"));
        assert_eq!(rt.state.selected, "new");
        // Swapping sides keeps replay comparison mode without fabricating a route graph.
        click(&mut rt, "swap-compare");
        assert!(rt.find("compare-replay").is_some());
        assert!(rt.find("range-plot").is_none());
        assert_eq!(rt.state.baseline.as_deref(), Some("new"));
        assert_eq!(rt.state.selected, "first");
        click(&mut rt, "end-compare");
        // Compare to start also suppresses the route graph.
        click(&mut rt, "replays");
        click(&mut rt, "start-prior-1");
        assert!(rt.find("compare-replay").is_some());
        assert!(rt.find("range-plot").is_none());
        assert_eq!(rt.state.baseline.as_deref(), Some("prior"));
        assert_eq!(rt.state.selected, "new");
    }
    #[test]
    fn replay_same_endpoint_suppresses_attempt_compare_and_visit_jump_works() {
        let mut rt = sized_fixture((840., 560.), true);
        let root =
            std::env::temp_dir().join(format!("campfire-replays-same-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let labels = json!({
            "prior": {
                "cleared": true,
                "label": "",
                "attempts": [
                    {"started": "2026-01-01 10:00:00 UTC", "visits": ["new"]},
                    {"started": "2026-01-01 11:00:00 UTC", "visits": ["new"]}
                ]
            }
        });
        std::fs::write(
            root.join("labels.json"),
            serde_json::to_vec(&labels).unwrap(),
        )
        .unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book.points = rt.state.book.points.clone();
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        rt.frame(0.);
        click(&mut rt, "replays");
        assert!(rt.find("start-prior-1").is_some());
        assert!(rt.find("previous-prior-1").is_none());
        assert!(rt.overflow_warnings().is_empty());
        // Jumping to the archived starting checkpoint switches tabs and selects it.
        click(&mut rt, "root-prior");
        assert!(rt.state.cleared);
        assert_eq!(rt.state.selected, "prior");
        assert!(rt.state.replay.is_none());
    }
    #[test]
    fn practice_filtering_titles_menu_and_bulk_archive_protection() {
        let mut rt = sized_fixture((840., 560.), true);
        let root =
            std::env::temp_dir().join(format!("campfire-ui-practice-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut store = crate::Store::open(root.clone(), None).unwrap();
        store.book = rt.state.book.clone();
        let mut third = store.book.points[0].clone();
        third.id = "third".into();
        third.state["floor_num"] = json!(8);
        store.book.points.push(third);
        store.practice("new", true).unwrap();
        store.organize(&["new".into()], None, Some(true)).unwrap();
        store.practice("other", true).unwrap();
        store
            .edit(&["other".into()], None, Some(true), false)
            .unwrap();
        rt.state.book = store.book.clone();
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(
            crate::checkpoint_title(
                &rt.state.book.points[0],
                &rt.state.book.tag(&rt.state.book.points[0])
            ),
            "★ Practice · Floor 10 · Room"
        );
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        // Clicking Practice only toggles practice and never triggers Preview or Restore.
        click(&mut rt, "practice");
        assert!(matches!(rx.try_recv(), Ok(Job::Practice(id, false)) if id == "new"));
        assert!(rx.try_recv().is_err());
        rt.state.busy = false;
        // Bulk archive omits practice checkpoint "new" and warns that practice stays in History.
        click(&mut rt, "clear-visible");
        let pending = rt.state.pending.as_ref().unwrap();
        assert!(!pending.delete);
        assert_eq!(pending.ids, ["prior", "third"]);
        assert!(pending.question.contains("Practice checkpoints"));
        click(&mut rt, "cancel");
        // Single archive button still targets the practice checkpoint explicitly.
        click(&mut rt, "clear");
        assert!(matches!(rx.try_recv(), Ok(Job::Archive(ids, false)) if ids == ["new"]));
        rt.state.busy = false;
        // is:practice finds archived practice checkpoints in Archived tab too.
        click(&mut rt, "bin");
        rt.state.query = rune::TextEdit::new("is:practice");
        assert_eq!(rt.state.history().selected.unwrap().id, "other");
        // File -> Show Practice resets tab, filter, comparison, and panels to History is:practice.
        rt.state.filter = Some(Hero::Defect);
        rt.state.start_comparison("other");
        rt.state.show_practice();
        assert!(!rt.state.cleared);
        assert!(rt.state.filter.is_none());
        assert!(rt.state.baseline.is_none());
        assert_eq!(rt.state.query.text, "is:practice");
        assert_eq!(rt.state.history().selected.unwrap().id, "new");
        assert!(rx.try_recv().is_err());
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
    #[test]
    fn capture_recovery_file_menu_preserves_guards_warnings_and_layout() {
        let menu = crate::file_menu_items();
        let summary: Vec<_> = menu
            .iter()
            .map(|item| {
                (
                    item.item_id(),
                    item.title(),
                    item.location().clone(),
                    item.is_enabled(),
                    item.key_equivalent_shortcut().is_some(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "locate-game",
                    "Locate Game…",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    false
                ),
                (
                    "show-practice",
                    "Show Practice",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    false
                ),
                (
                    "capture-recovery",
                    "Capture & Recovery",
                    rune::MenuLocation::Named("File".into()),
                    true,
                    false
                ),
            ]
        );
        let capture = &menu[2];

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
            assert!(folder_rect[0] < compare_rect[0]);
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
            assert!(tree.contains("Archive checkpoint"));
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
        click(&mut rt, "open-run");
        click(&mut rt, "share-run");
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
    }
    #[test]
    fn record_picker_targets_open_timeline() {
        let mut rt = fixture();
        let (tx, rx) = std::sync::mpsc::channel();
        rt.state.tx = Some(tx);
        rt.frame(0.);
        click(&mut rt, "open-run");
        click(&mut rt, "open-record");
        let path = std::path::PathBuf::from("example.run");
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        rt.frame(0.1);
        assert!(matches!(rx.try_recv(), Ok(Job::Record(id,p)) if id=="new" && p==path));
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
        click(&mut rt, "organize");
        click(&mut rt, "collection-name");
        press(&mut rt, Key::Text("Second try".into()));
        click(&mut rt, "assign-newer");
        assert!(matches!(rx.try_recv(),Ok(Job::Collect(ids,n)) if ids==["new"] && n=="Second try"));
        rt.state.busy = false;
        click(&mut rt, "organize");
        click(&mut rt, "visit-prior");
        assert_eq!(rt.state.selected, "prior");
        click(&mut rt, "bookmark");
        assert!(matches!(rx.try_recv(),Ok(Job::Bookmark(id,true)) if id=="prior"));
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
            for warning in rt.overflow_warnings() {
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
