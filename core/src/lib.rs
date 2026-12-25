use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn hash(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = ring::digest::digest(&ring::digest::SHA256, data);
    let mut out = String::with_capacity(64);
    for &byte in digest.as_ref() {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
fn matches_digest(hex: &str, data: &[u8]) -> bool {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    if hex.len() != 64 {
        return false;
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, data);
    let bytes = hex.as_bytes();
    for (i, &byte) in digest.as_ref().iter().enumerate() {
        if bytes[i * 2] != HEX[(byte >> 4) as usize]
            || bytes[i * 2 + 1] != HEX[(byte & 0x0f) as usize]
        {
            return false;
        }
    }
    true
}
struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}
impl<const N: usize> StackBuf<N> {
    fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}
impl<const N: usize> std::fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let bytes = s.as_bytes();
        if self.len + bytes.len() > N {
            return Err(std::fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}
fn contains_lower(haystack: &str, needle_lower: &str) -> bool {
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
fn valid(n: &str) -> bool {
    let Some(s) = n.strip_suffix(".autosave") else {
        return false;
    };
    let hero = match s.split_once('_') {
        Some((a, b)) if !a.is_empty() && a.bytes().all(|v| v.is_ascii_digit()) => b,
        _ => s,
    };
    matches!(hero, "IRONCLAD" | "THE_SILENT" | "DEFECT" | "WATCHER")
}
fn valid_id(id: &str) -> bool {
    id.rsplit_once('-').is_some_and(|(name, digest)| {
        valid(name) && digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
    })
}
fn nonce() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
fn write(p: &Path, b: &[u8]) -> Result<()> {
    let tmp = p.with_extension(format!("tmp-{}", nonce()));
    let mut f = fs::File::create_new(&tmp)?;
    let res = (|| -> Result<()> {
        f.write_all(b)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, p)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(tmp);
    }
    res
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Point {
    pub id: String,
    pub name: String,
    pub date: f64,
    pub digest: String,
    pub state: Value,
}
impl Point {
    pub fn capture_order(&self, other: &Self) -> std::cmp::Ordering {
        self.date
            .total_cmp(&other.date)
            .then_with(|| self.id.cmp(&other.id))
    }
    pub fn same_settings(&self, other: &Self) -> bool {
        self.name == other.name
            && ["seed", "ascension_level", "daily_date"].iter().all(|key| {
                self.state[*key].as_i64().unwrap_or_default()
                    == other.state[*key].as_i64().unwrap_or_default()
            })
    }
    pub fn verify(&self, b: &[u8]) -> Result<()> {
        let id_matches = self
            .id
            .strip_prefix(&self.name)
            .and_then(|rest| rest.strip_prefix('-'))
            == Some(self.digest.as_str());
        ensure!(
            valid(&self.name) && id_matches && matches_digest(&self.digest, b),
            "Invalid checkpoint identity or digest"
        );
        ensure!(
            self.state["seed"].is_i64()
                && self.state["floor_num"].is_number()
                && self.state["cards"].is_array(),
            "Incomplete state"
        );
        Ok(())
    }
    pub fn title(&self) -> String {
        format!(
            "{}   /   Floor {}",
            self.name
                .trim_end_matches(".autosave")
                .replace("THE_SILENT", "Silent"),
            self.state["floor_num"]
        )
    }
    fn seed_str<'a>(&self, buf: &'a mut [u8; 16]) -> &'a str {
        let mut n = self.state["seed"].as_i64().unwrap_or(0) as u64;
        let mut pos = buf.len();
        loop {
            pos -= 1;
            buf[pos] = b"0123456789ABCDEFGHIJKLMNPQRSTUVWXYZ"[(n % 35) as usize];
            n /= 35;
            if n == 0 {
                return std::str::from_utf8(&buf[pos..]).unwrap();
            }
        }
    }
    pub fn seed(&self) -> String {
        let mut buf = [0u8; 16];
        self.seed_str(&mut buf).to_owned()
    }
    pub fn when(&self) -> String {
        time::OffsetDateTime::from_unix_timestamp(self.date as i64 + 978307200)
            .ok()
            .and_then(|d| {
                d.format(time::macros::format_description!(
                    "[year]-[month]-[day]  [hour]:[minute]:[second] UTC"
                ))
                .ok()
            })
            .unwrap_or_default()
    }
    fn room_parts(&self) -> (&str, &'static str) {
        let r = self.state["current_room"]
            .as_str()
            .unwrap_or("Room")
            .rsplit('.')
            .next()
            .unwrap();
        let kind = match r {
            "MonsterRoom" => "Combat",
            "MonsterRoomElite" => "Elite",
            "MonsterRoomBoss" => "Boss",
            "RestRoom" => "Campfire",
            "ShopRoom" => "Shop",
            "EventRoom" => "Event",
            "TreasureRoom" => "Treasure",
            _ => r,
        };
        let suffix = if self.state["post_combat"] == true {
            " · After combat"
        } else if r.starts_with("MonsterRoom") {
            " · Before combat"
        } else {
            ""
        };
        (kind, suffix)
    }
    pub fn room(&self) -> String {
        let (kind, suffix) = self.room_parts();
        format!("{kind}{suffix}")
    }
    pub fn cards(&self) -> Vec<String> {
        self.state["cards"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| {
                let id = v["title"]
                    .as_str()
                    .or_else(|| v["id"].as_str())
                    .unwrap_or("?");
                match v["upgrades"].as_i64().unwrap_or(0) {
                    0 => id.into(),
                    1 => format!("{id}+"),
                    n => format!("{id}+{n}"),
                }
            })
            .collect()
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub started: String,
    pub visits: Vec<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Tag {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub cleared: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub collection: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bookmarked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub practice: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attempts: Vec<Attempt>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}
impl Tag {
    fn is_default(&self) -> bool {
        self.label.is_empty()
            && !self.cleared
            && self.collection.is_empty()
            && !self.bookmarked
            && !self.practice
            && self.attempts.is_empty()
            && !self.deleted
            && self.extra.is_empty()
    }
}
#[derive(Clone, Default)]
pub struct Book {
    pub points: Vec<Point>,
    tags: BTreeMap<String, Tag>,
}
impl Book {
    pub fn attempts(&self, point: &Point) -> &[Attempt] {
        self.tags.get(&point.id).map_or(&[], |tag| &tag.attempts)
    }
    pub fn collection(&self, p: &Point) -> &str {
        self.tags.get(&p.id).map_or("", |t| &t.collection)
    }
    pub fn label(&self, p: &Point) -> &str {
        self.tags.get(&p.id).map_or("", |t| &t.label)
    }
    pub fn is_cleared(&self, p: &Point) -> bool {
        self.tags.get(&p.id).is_some_and(|t| t.cleared)
    }
    pub fn is_bookmarked(&self, p: &Point) -> bool {
        self.tags
            .get(&p.id)
            .is_some_and(|t| t.bookmarked || t.practice)
    }
    pub fn is_practice(&self, p: &Point) -> bool {
        self.tags.get(&p.id).is_some_and(|t| t.practice)
    }
    pub fn tag_ref(&self, p: &Point) -> Option<&Tag> {
        self.tags.get(&p.id)
    }
    pub fn tag(&self, p: &Point) -> Tag {
        self.tags.get(&p.id).cloned().unwrap_or_default()
    }
    pub fn matches(&self, p: &Point, q: &str, cleared: bool) -> bool {
        let tag = self.tags.get(&p.id);
        if tag.is_some_and(|t| t.cleared) != cleared {
            return false;
        }
        let trimmed = q.trim();
        if trimmed.is_empty() {
            return true;
        }
        let needle = trimmed.to_lowercase();
        let label = tag.map_or("", |t| t.label.as_str());
        Self::matches_text_lower_with_label(p, label, &needle)
    }
    pub fn matches_query(&self, p: &Point, query_lower: &str, cleared: bool) -> bool {
        let tag = self.tags.get(&p.id);
        if tag.is_some_and(|t| t.cleared) != cleared {
            return false;
        }
        if query_lower.is_empty() {
            return true;
        }
        let label = tag.map_or("", |t| t.label.as_str());
        Self::matches_text_lower_with_label(p, label, query_lower)
    }
    fn field_matches(p: &Point, label: &str, needle: &str) -> bool {
        use std::fmt::Write as _;

        if !label.is_empty() && contains_lower(label, needle) {
            return true;
        }

        // Title: "{name}   /   Floor {floor_num}"
        let stem = p.name.trim_end_matches(".autosave");
        let mut title_buf = StackBuf::<96>::new();
        let floor_val = &p.state["floor_num"];
        let title_ok = match (stem.split_once("THE_SILENT"), floor_val.as_i64()) {
            (Some((prefix, rest)), Some(floor)) => {
                write!(title_buf, "{prefix}Silent{rest}   /   Floor {floor}").is_ok()
            }
            (None, Some(floor)) => write!(title_buf, "{stem}   /   Floor {floor}").is_ok(),
            (Some((prefix, rest)), None) => {
                write!(title_buf, "{prefix}Silent{rest}   /   Floor {floor_val}").is_ok()
            }
            (None, None) => write!(title_buf, "{stem}   /   Floor {floor_val}").is_ok(),
        };
        if title_ok {
            if contains_lower(title_buf.as_str(), needle) {
                return true;
            }
        } else if contains_lower(&p.title(), needle) {
            return true;
        }

        // Room: "{kind}{suffix}" where suffix is "", " · After combat", or " · Before combat"
        let (kind, suffix) = p.room_parts();
        if suffix.is_empty() {
            if contains_lower(kind, needle) {
                return true;
            }
        } else if !needle.contains('·') {
            let ascii_suffix = suffix.strip_prefix(" · ").unwrap_or(suffix);
            if contains_lower(kind, needle) || contains_lower(ascii_suffix, needle) {
                return true;
            }
            if needle.contains(' ') {
                let mut room_buf = StackBuf::<96>::new();
                if write!(room_buf, "{kind}{suffix}").is_ok() {
                    if contains_lower(room_buf.as_str(), needle) {
                        return true;
                    }
                } else if contains_lower(&p.room(), needle) {
                    return true;
                }
            }
        } else {
            let mut room_buf = StackBuf::<96>::new();
            if write!(room_buf, "{kind}{suffix}").is_ok() {
                if contains_lower(room_buf.as_str(), needle) {
                    return true;
                }
            } else if contains_lower(&p.room(), needle) {
                return true;
            }
        }

        // Seed (base-35 ASCII)
        let mut seed_buf = [0u8; 16];
        if contains_lower(p.seed_str(&mut seed_buf), needle) {
            return true;
        }

        // Cards: only inspect upgrades if needle contains '+', '-', or a digit.
        let need_upgrades = needle
            .bytes()
            .any(|b| b == b'+' || b == b'-' || b.is_ascii_digit());
        let check_plus = needle.contains('+');
        if let Some(cards) = p.state["cards"].as_array() {
            for v in cards {
                let (id, upgrades) = if let Some(obj) = v.as_object() {
                    let mut title = None;
                    let mut card_id = None;
                    let mut up = 0i64;
                    for (k, val) in obj {
                        match k.as_str() {
                            "title" => title = val.as_str(),
                            "id" => card_id = val.as_str(),
                            "upgrades" if need_upgrades => up = val.as_i64().unwrap_or(0),
                            _ => {}
                        }
                    }
                    (title.or(card_id).unwrap_or("?"), up)
                } else {
                    ("?", 0)
                };
                if !need_upgrades || upgrades == 0 || (upgrades == 1 && !check_plus) {
                    if contains_lower(id, needle) {
                        return true;
                    }
                } else {
                    let mut card_buf = StackBuf::<128>::new();
                    let ok = if upgrades == 1 {
                        write!(card_buf, "{id}+").is_ok()
                    } else {
                        write!(card_buf, "{id}+{upgrades}").is_ok()
                    };
                    if ok {
                        if contains_lower(card_buf.as_str(), needle) {
                            return true;
                        }
                    } else {
                        let formatted = if upgrades == 1 {
                            format!("{id}+")
                        } else {
                            format!("{id}+{upgrades}")
                        };
                        if contains_lower(&formatted, needle) {
                            return true;
                        }
                    }
                }
            }
        }

        // Relics (formatted as JSON in original search)
        let has_json_punct = needle
            .bytes()
            .any(|b| matches!(b, b'[' | b']' | b',' | b'"' | b'\\'));
        if !has_json_punct
            && let Some(relics) = p.state["relics"].as_array()
            && relics.iter().all(Value::is_string)
        {
            for v in relics {
                if let Some(s) = v.as_str()
                    && contains_lower(s, needle)
                {
                    return true;
                }
            }
        } else if contains_lower(&p.state["relics"].to_string(), needle) {
            return true;
        }

        false
    }
    fn matches_text_lower_with_label(p: &Point, label: &str, needle: &str) -> bool {
        if Self::field_matches(p, label, needle) {
            return true;
        }
        // Only a query containing an ASCII space can span across space-joined fields.
        if !needle.contains(' ') {
            return false;
        }
        // Check words from last to first so common prefixes like "floor" don't force extra scans.
        for word in needle.split(' ').rev().filter(|w| !w.is_empty()) {
            if !Self::field_matches(p, label, word) {
                return false;
            }
        }
        let full = format!(
            "{} {} {} {} {} {}",
            p.title(),
            p.seed(),
            p.room(),
            label,
            p.cards().join(" "),
            p.state["relics"]
        );
        contains_lower(&full, needle)
    }
}
pub struct Store {
    pub root: PathBuf,
    pub game: Option<PathBuf>,
    pub book: Book,
    _lock: fs::File,
    last_search: std::time::Instant,
    pub warnings: Vec<String>,
    labels_unavailable: bool,
    retries: HashMap<PathBuf, Retry>,
}
struct Retry {
    digest: String,
    after: Instant,
    message: String,
}
pub mod installation;
pub mod recovery;
pub mod share;
pub fn archive_root() -> Result<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA").context("LOCALAPPDATA missing")?)
    } else {
        PathBuf::from(env::var_os("HOME").context("HOME missing")?)
            .join("Library/Application Support")
    };
    let root = env::var_os("CAMPFIRE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| base.join("Campfire"));
    Ok(root)
}

pub fn paths() -> Result<(PathBuf, PathBuf)> {
    let root = archive_root()?;
    let game = installation::discover(&root).context("Could not find Slay the Spire")?;
    Ok((root, game))
}
impl Store {
    pub fn open_default() -> Result<Self> {
        let root = archive_root()?;
        let game = installation::discover(&root);
        Self::open(root, game)
    }
    /// Called by both watchers. Refresh the desktop artwork only on a transition.
    pub fn refresh_installation(&mut self) -> bool {
        match self.game.as_deref() {
            Some(dir) if installation::valid(dir) => return false,
            None if self.last_search.elapsed() < std::time::Duration::from_secs(10) => {
                return false;
            }
            _ => (),
        }
        self.last_search = std::time::Instant::now();
        let previous = self.game.take();
        self.game = installation::discover(&self.root);
        previous != self.game
    }
    fn game_dir(&self) -> Result<&Path> {
        self.game
            .as_deref()
            .context("Could not find Slay the Spire. Choose File → Locate Game… in Campfire.")
    }
    pub fn open(root: PathBuf, game: impl Into<Option<PathBuf>>) -> Result<Self> {
        fs::create_dir_all(root.join("Checkpoints"))?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("session.lock"))?;
        lock.try_lock().context("Campfire is already open")?;
        let mut s = Self {
            root,
            game: game.into(),
            book: Book::default(),
            _lock: lock,
            last_search: std::time::Instant::now(),
            warnings: vec![],
            labels_unavailable: false,
            retries: HashMap::new(),
        };
        let path = s.root.join("labels.json");
        let labels = (|| -> Result<_> {
            if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(BTreeMap::new());
            }
            Ok(serde_json::from_slice(&fs::read(path)?)?)
        })();
        match labels {
            Ok(tags) => s.book.tags = tags,
            Err(e) => {
                s.labels_unavailable = true;
                s.warnings.push(format!(
                    "Read-only archive. Repair labels.json and restart: {e:#}"
                ));
            }
        }
        if let Err(e) = check_recovery(&s.root) {
            s.warnings.push(format!("{e:#}"));
        }
        s.import(&s.root.join("Checkpoints"))?;
        Ok(s)
    }
    pub fn import(&mut self, dir: &Path) -> Result<usize> {
        let local = dir == self.root.join("Checkpoints");
        if !local {
            self.writable()?;
        }
        let before = self.book.points.len();
        let mut known: HashSet<_> = self.book.points.iter().map(|p| p.id.clone()).collect();
        if local {
            self.import_local(dir, &mut known)?;
            self.sort();
            return Ok(self.book.points.len() - before);
        }
        let entries = fs::read_dir(dir)?;
        for f in entries {
            let result = match f {
                Ok(entry) => {
                    let path = entry.path();
                    self.import_entry(&path, &mut known)
                        .with_context(|| format!("Skipped {}", path.display()))
                }
                Err(e) => Err(e.into()),
            };
            if let Err(e) = result {
                self.sort();
                return Err(e);
            }
        }
        self.sort();
        Ok(self.book.points.len() - before)
    }
    fn import_local(&mut self, dir: &Path, known: &mut HashSet<String>) -> Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir_is_dir = fs::symlink_metadata(dir)
            .map(|m| m.is_dir())
            .unwrap_or(false);
        let mut json_paths = Vec::new();
        for f in fs::read_dir(dir)? {
            let entry = match f {
                Ok(entry) => entry,
                Err(e) => {
                    self.warnings.push(format!("{e:#}"));
                    continue;
                }
            };
            let path = entry.path();
            // Finish interrupted deletes only in our own checkpoint directory.
            if matches!(
                path.extension().and_then(|v| v.to_str()),
                Some("json" | "save")
            ) && let Some(id) = path.file_stem().and_then(|v| v.to_str())
                && self.deleted(id)
                && valid_id(id)
            {
                let res = (|| -> Result<()> {
                    ensure!(dir_is_dir, "Invalid checkpoint directory");
                    fs::remove_file(&path)?;
                    Ok(())
                })()
                .with_context(|| format!("Skipped {}", path.display()));
                if let Err(e) = res {
                    self.warnings.push(format!("{e:#}"));
                }
                continue;
            }
            if path.extension().is_some_and(|x| x == "json") {
                json_paths.push(path);
            }
        }

        let load_one = |path: &Path| -> Result<Point> {
            let p: Point = serde_json::from_slice(&fs::read(path)?).context("Invalid index")?;
            ensure!(
                path.file_stem() == Some(p.id.as_ref()),
                "Index filename mismatch"
            );
            let data = fs::read(path.with_extension("save"))?;
            p.verify(&data)?;
            Ok(p)
        };

        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(json_paths.len().max(1));

        if json_paths.len() < 32 || threads <= 1 {
            for path in &json_paths {
                match load_one(path).with_context(|| format!("Skipped {}", path.display())) {
                    Ok(p) => {
                        if known.insert(p.id.clone()) {
                            self.book.points.push(p);
                        }
                    }
                    Err(e) => self.warnings.push(format!("{e:#}")),
                }
            }
            return Ok(());
        }

        let next = AtomicUsize::new(0);
        let paths_ref = &json_paths;
        let next_ref = &next;
        let mut batches: Vec<Vec<(usize, Result<Point>)>> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                handles.push(scope.spawn(move || {
                    let mut out = Vec::new();
                    loop {
                        let start = next_ref.fetch_add(16, Ordering::Relaxed);
                        if start >= paths_ref.len() {
                            break;
                        }
                        let end = (start + 16).min(paths_ref.len());
                        for (offset, path) in paths_ref[start..end].iter().enumerate() {
                            let res = load_one(path)
                                .with_context(|| format!("Skipped {}", path.display()));
                            out.push((start + offset, res));
                        }
                    }
                    out
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("checkpoint loader worker panicked"))
                .collect()
        });

        let mut ordered: Vec<(usize, Result<Point>)> = Vec::with_capacity(json_paths.len());
        for batch in &mut batches {
            ordered.append(batch);
        }
        ordered.sort_unstable_by_key(|(idx, _)| *idx);
        self.book.points.reserve(ordered.len());
        for (_, result) in ordered {
            match result {
                Ok(p) => {
                    if known.insert(p.id.clone()) {
                        self.book.points.push(p);
                    }
                }
                Err(e) => self.warnings.push(format!("{e:#}")),
            }
        }
        Ok(())
    }
    fn import_entry(&mut self, path: &Path, known: &mut HashSet<String>) -> Result<()> {
        if path.extension().is_none_or(|x| x != "json") {
            return Ok(());
        }
        let p: Point = serde_json::from_slice(&fs::read(path)?).context("Invalid index")?;
        ensure!(
            path.file_stem() == Some(p.id.as_ref()),
            "Index filename mismatch"
        );
        if known.contains(&p.id) {
            return Ok(());
        }
        let data = fs::read(path.with_extension("save"))?;
        p.verify(&data)?;
        self.persist(&p, &data)?;
        // An explicit import can bring back a previously deleted checkpoint.
        if self.deleted(&p.id) {
            let mut tags = self.book.tags.clone();
            tags.remove(&p.id);
            self.save_tags(tags)?;
        }
        known.insert(p.id.clone());
        self.book.points.push(p);
        Ok(())
    }
    fn writable(&self) -> Result<()> {
        ensure!(
            !self.labels_unavailable,
            "Read-only archive. Repair labels.json and restart."
        );
        Ok(())
    }
    fn sort(&mut self) {
        self.book.points.sort_by(|a, b| b.capture_order(a))
    }
    fn persist(&self, p: &Point, b: &[u8]) -> Result<()> {
        let a = self.root.join("Checkpoints");
        write(&a.join(format!("{}.save", p.id)), b)?;
        write(&a.join(format!("{}.json", p.id)), &serde_json::to_vec(p)?)
    }
    pub fn edit(
        &mut self,
        ids: &[String],
        label: Option<&str>,
        clear: Option<bool>,
        protect: bool,
    ) -> Result<usize> {
        let known: Option<HashSet<&str>> =
            (ids.len() > 1).then(|| self.book.points.iter().map(|p| p.id.as_str()).collect());
        let mut tags = self.book.tags.clone();
        let mut n = 0;
        for id in ids {
            let exists = match &known {
                Some(set) => set.contains(id.as_str()),
                None => self.book.points.iter().any(|p| p.id == *id),
            };
            ensure!(exists, "Unknown checkpoint");
            let t = tags.entry(id.clone()).or_default();
            if protect && (!t.label.is_empty() || t.bookmarked || t.practice) {
                continue;
            }
            if let Some(l) = label {
                ensure!(
                    l.chars().count() <= 100 && !l.chars().any(char::is_control),
                    "Use up to 100 characters on one line"
                );
                t.label = l.trim().into()
            }
            if let Some(c) = clear {
                t.cleared = c
            }
            if t.is_default() {
                tags.remove(id);
            }
            n += 1;
        }
        self.save_tags(tags)?;
        Ok(n)
    }
    pub fn link_visit(&mut self, root: &str, index: usize, visit: &str, link: bool) -> Result<()> {
        let find = |id: &str| {
            self.book
                .points
                .iter()
                .find(|p| p.id == id)
                .context("Unknown checkpoint")
        };
        let (start, end) = (find(root)?, find(visit)?);
        ensure!(
            root != visit && start.same_settings(end),
            "Choose another capture with matching run settings"
        );
        let mut tags = self.book.tags.clone();
        let attempt = tags
            .get_mut(root)
            .and_then(|t| t.attempts.get_mut(index))
            .context("Unknown replay")?;
        if link {
            ensure!(!attempt.visits.iter().any(|v| v == visit), "Already linked");
            attempt.visits.push(visit.into());
        } else {
            attempt.visits.retain(|v| v != visit);
        }
        self.save_tags(tags)
    }
    pub fn practice(&mut self, id: &str, enabled: bool) -> Result<()> {
        ensure!(
            self.book.points.iter().any(|p| p.id == id),
            "Unknown checkpoint"
        );
        let mut tags = self.book.tags.clone();
        let tag = tags.entry(id.to_owned()).or_default();
        tag.practice = enabled;
        if tag.is_default() {
            tags.remove(id);
        }
        self.save_tags(tags)
    }
    pub fn organize(
        &mut self,
        ids: &[String],
        collection: Option<&str>,
        bookmark: Option<bool>,
    ) -> Result<()> {
        let known: HashSet<_> = self.book.points.iter().map(|p| &p.id).collect();
        let mut tags = self.book.tags.clone();
        for id in ids {
            ensure!(known.contains(id), "Unknown checkpoint");
            let tag = tags.entry(id.clone()).or_default();
            if let Some(name) = collection {
                ensure!(
                    name.chars().count() <= 40 && !name.chars().any(char::is_control),
                    "Use up to 40 characters on one line"
                );
                tag.collection = name.trim().into();
            }
            if let Some(value) = bookmark {
                tag.bookmarked = value;
                // Legacy marks remain intact until an explicit removal.
                if !value {
                    tag.practice = false;
                }
            }
            if tag.is_default() {
                tags.remove(id);
            }
        }
        self.save_tags(tags)
    }
    fn save_tags(&mut self, tags: BTreeMap<String, Tag>) -> Result<()> {
        self.writable()?;
        write(
            &self.root.join("labels.json"),
            &serde_json::to_vec_pretty(&tags)?,
        )?;
        self.book.tags = tags;
        Ok(())
    }
    fn deleted(&self, id: &str) -> bool {
        self.book.tags.get(id).is_some_and(|t| t.deleted)
    }
    pub fn delete_archived(&mut self, ids: &[String]) -> Result<usize> {
        let targets: std::collections::BTreeSet<_> = ids.iter().map(String::as_str).collect();
        ensure!(
            !targets.is_empty() && targets.len() == ids.len(),
            "Invalid checkpoint selection"
        );
        let dir = self.root.join("Checkpoints");
        ensure!(
            fs::symlink_metadata(&dir)?.is_dir(),
            "Invalid checkpoint directory"
        );
        let by_id: Option<HashMap<&str, &Point>> = (targets.len() > 1).then(|| {
            self.book
                .points
                .iter()
                .map(|p| (p.id.as_str(), p))
                .collect()
        });
        let mut tags = self.book.tags.clone();
        let mut files = Vec::new();
        for id in &targets {
            ensure!(
                valid_id(id) && tags.get(*id).is_some_and(|t| t.cleared && !t.deleted),
                "Only archived checkpoints can be deleted"
            );
            let p = match &by_id {
                Some(map) => map.get(id).copied(),
                None => self.book.points.iter().find(|p| p.id == *id),
            }
            .context("Unknown checkpoint")?;
            let index = dir.join(format!("{id}.json"));
            let data = dir.join(format!("{id}.save"));
            ensure!(
                fs::symlink_metadata(&index)?.is_file() && fs::symlink_metadata(&data)?.is_file(),
                "Invalid checkpoint files"
            );
            p.verify(&fs::read(&data)?)?;
            files.extend([index, data]);
            tags.insert(
                p.id.clone(),
                Tag {
                    deleted: true,
                    ..Tag::default()
                },
            );
        }
        for tag in tags.values_mut() {
            for attempt in &mut tag.attempts {
                attempt.visits.retain(|id| !targets.contains(id.as_str()));
            }
        }
        // Commit the whole selection before removing either half of a file pair.
        self.save_tags(tags)?;
        self.book
            .points
            .retain(|p| !targets.contains(p.id.as_str()));
        let mut failed = None;
        for file in files {
            if let Err(e) = fs::remove_file(file) {
                failed = Some(e);
            }
        }
        if let Some(e) = failed {
            return Err(e).context("Checkpoints removed. Restart Campfire to retry file cleanup");
        }
        Ok(targets.len())
    }
    fn decode(&self, data: &[u8]) -> Result<Value> {
        let scratch = self.root.join(nonce());
        fs::create_dir(&scratch)?;
        let res = (|| -> Result<Value> {
            fs::write(scratch.join("run"), data)?;
            fs::write(scratch.join("read.js"), include_str!("read.js"))?;
            let game = self.game_dir()?;
            let jjs = game.join(if cfg!(windows) {
                "jre/bin/jjs.exe"
            } else {
                "jre/bin/jjs"
            });
            let jar = game.join("desktop-1.0.jar");
            ensure!(
                jar.is_file(),
                "Game files are missing. Choose File → Locate Game… in Campfire."
            );
            let mut cmd = Command::new(jjs);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            cmd.current_dir(&scratch)
                .arg("-J-Dfile.encoding=UTF-8")
                .arg("-cp")
                .arg(jar)
                .arg("read.js");
            run_decoder(&mut cmd, &scratch, Duration::from_secs(10))
        })();
        let _ = fs::remove_dir_all(scratch);
        res
    }
    pub fn scan(&mut self) -> Result<usize> {
        self.scan_with(Store::decode)
    }
    fn scan_with(
        &mut self,
        mut decode: impl FnMut(&Self, &[u8]) -> Result<Value>,
    ) -> Result<usize> {
        self.writable()?;
        let mut n = 0;
        let mut errors = vec![];
        self.retries.retain(|_, retry| retry.after > Instant::now());
        let saves = self.game_dir()?.join("saves");
        // A fresh Steam install can have no saves until the first run.
        if !saves.try_exists()? && self.game_dir()?.join("desktop-1.0.jar").is_file() {
            return Ok(0);
        }
        for f in fs::read_dir(saves).context("Cannot open saves folder")? {
            let f = match f {
                Ok(f) => f,
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            };
            let file = f.file_name().to_string_lossy().into_owned();
            let result = (|| -> Result<()> {
                let name = file.strip_suffix(".backUp").unwrap_or(&file);
                if !valid(name) || !f.file_type()?.is_file() {
                    return Ok(());
                }
                let m = f.metadata()?.modified()?;
                if m.elapsed().unwrap_or_default().as_millis() < 200 {
                    return Ok(());
                }
                let b = fs::read(f.path())?;
                let digest = hash(&b);
                let id = format!("{name}-{digest}");
                if self.deleted(&id) || self.book.points.iter().any(|p| p.id == id) || b.is_empty()
                {
                    return Ok(());
                }
                if let Some(retry) = self.retries.get(&f.path())
                    && retry.digest == digest
                {
                    bail!("{}", retry.message);
                }
                let decoded = decode(self, &b).and_then(|state| {
                    let p = Point {
                        id,
                        name: name.into(),
                        date: m.duration_since(UNIX_EPOCH)?.as_secs_f64() - 978307200.,
                        digest: digest.clone(),
                        state,
                    };
                    p.verify(&b)?;
                    Ok(p)
                });
                let p = match decoded {
                    Ok(p) => p,
                    Err(e) => {
                        let message = format!("{e:#} (retrying in up to 30s)");
                        self.retries.insert(
                            f.path(),
                            Retry {
                                digest,
                                after: Instant::now() + Duration::from_secs(30),
                                message: message.clone(),
                            },
                        );
                        bail!("{message}");
                    }
                };
                self.persist(&p, &b)?;
                self.book.points.push(p);
                n += 1;
                Ok(())
            })();
            if let Err(e) = result {
                errors.push(format!("{file}: {e:#}"));
            }
        }
        if n > 0 {
            self.sort()
        }
        if !errors.is_empty() {
            bail!("{}", errors.join("; "));
        }
        Ok(n)
    }
    pub fn restore(&mut self, id: &str) -> Result<()> {
        let plan = self.preview(recovery::Source::Checkpoint(id.into()))?;
        self.confirm(&plan)
    }
}
// Use files instead of pipes so a full output buffer cannot block the child.
fn run_decoder(cmd: &mut Command, scratch: &Path, timeout: Duration) -> Result<Value> {
    let stdout = scratch.join("decoded");
    let stderr = scratch.join("errors");
    let mut child = cmd.stdout(fs::File::create(&stdout)?)
        .stderr(fs::File::create(&stderr)?)
        .stdin(std::process::Stdio::null())
        .spawn()
        .context("Could not start the game’s bundled Java runtime. Verify Slay the Spire’s files in Steam.")?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                ensure!(
                    status.success(),
                    "Game could not read save: {}",
                    String::from_utf8_lossy(&fs::read(stderr)?)
                        .chars()
                        .take(200)
                        .collect::<String>()
                );
                return Ok(serde_json::from_slice(&fs::read(stdout)?)?);
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            result => {
                let _ = child.kill();
                child.wait()?;
                result?;
                bail!("Save decoder timed out after {timeout:?}");
            }
        }
    }
}
fn closed() -> Result<()> {
    #[cfg(windows)]
    let out = Command::new("tasklist.exe")
        .args(["/fo", "csv", "/nh"])
        .output()?;
    #[cfg(not(windows))]
    let out = Command::new("/bin/ps")
        .args(["-axo", "command="])
        .output()?;
    ensure!(
        out.status.success() && !out.stdout.is_empty(),
        "Could not check running games"
    );
    let data = String::from_utf8_lossy(&out.stdout)
        .to_lowercase()
        .replace(' ', "");
    ensure!(
        ![
            "slaythespire",
            "desktoplauncher",
            "desktop-1.0.jar",
            "javaw.exe",
            "java.exe"
        ]
        .iter()
        .any(|s| data.contains(s)),
        "Quit Slay the Spire and Java processes before restoring"
    );
    Ok(())
}
fn prior(p: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(p) {
        Ok(m) => {
            ensure!(m.is_file(), "Refusing non-file target");
            Ok(Some(fs::read(p)?))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
const PENDING: &str = "restore-pending.json";

fn check_recovery(root: &Path) -> Result<()> {
    let backups = root.join("Before restore");
    if backups.try_exists()? {
        for entry in fs::read_dir(backups)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                let marker = entry.path().join(PENDING);
                ensure!(
                    !marker.try_exists()?,
                    "Restore unfinished. Check recovery copies and rename {} after resolving both saves.",
                    marker.display()
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
fn replace(
    dir: &Path,
    undo: &Path,
    name: &str,
    b: &[u8],
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    replace_checked(dir, undo, name, b, None, check)
}
fn replace_checked(
    dir: &Path,
    undo: &Path,
    name: &str,
    b: &[u8],
    expected: Option<&[Option<String>; 2]>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    ensure!(valid(name) && !b.is_empty(), "Invalid target");
    check()?;
    let paths = [dir.join(format!("{name}.backUp")), dir.join(name)];
    let old = [prior(&paths[0])?, prior(&paths[1])?];
    if let Some(expected) = expected {
        ensure!(
            &old.each_ref().map(|bytes| bytes.as_deref().map(hash)) == expected,
            "Saves changed since preview. Review the current files again."
        );
    }
    fs::create_dir_all(undo)?;
    for (i, p) in paths.iter().enumerate() {
        if let Some(v) = &old[i] {
            write(&undo.join(p.file_name().unwrap()), v)?
        }
    }
    // Leave a durable record before either target changes. Never replay it
    // automatically: Steam may have synced another run since interruption.
    let marker = undo.join(PENDING);
    write(
        &marker,
        &serde_json::to_vec_pretty(&serde_json::json!({
            "directory": dir.to_string_lossy(),
            "name": name,
            "target_sha256": hash(b),
            "prior_backup_sha256": old[0].as_deref().map(hash),
            "prior_primary_sha256": old[1].as_deref().map(hash),
        }))?,
    )?;
    let mut written = 0;
    let result = (|| -> Result<()> {
        for (i, p) in paths.iter().enumerate() {
            check()?;
            ensure!(prior(p)? == old[i], "Save changed during restore");
            write(p, b)?;
            written += 1;
            ensure!(fs::read(p)? == b, "Write verification failed");
        }
        for path in &paths {
            ensure!(
                prior(path)?.as_deref() == Some(b),
                "Save changed during final verification"
            );
        }
        Ok(())
    })();
    if let Err(e) = result {
        let rollback = (|| -> Result<()> {
            let mut changed = false;
            for i in (0..written).rev() {
                if prior(&paths[i])?.as_deref() != Some(b) {
                    changed = true;
                    continue;
                }
                if let Some(v) = &old[i] {
                    write(&paths[i], v)?
                } else {
                    fs::remove_file(&paths[i])?
                }
                ensure!(prior(&paths[i])? == old[i], "Rollback verification failed");
            }
            ensure!(!changed, "Concurrent change");
            fs::remove_file(&marker)?;
            Ok(())
        })();
        rollback.with_context(|| format!("{e:#}. Review recovery copies in {undo:?}"))?;
        return Err(e);
    }
    fs::rename(marker, undo.join("restore-completed.json"))
        .with_context(|| format!("Restored; could not clear marker in {undo:?}"))?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    pub(super) struct Temp(pub(super) PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    pub(super) fn temp() -> Temp {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("campfire-test-{}-{id}", nonce()));
        fs::create_dir(&path).unwrap();
        Temp(path)
    }
    fn fixture(b: &[u8]) -> Point {
        let name = "1_THE_SILENT.autosave".to_owned();
        let digest = hash(b);
        Point {
            id: format!("{name}-{digest}"),
            name,
            digest,
            date: 123.,
            state: serde_json::json!({"floor_num":42,"seed":-56,"cards":[{"id":"Footwork","upgrades":1}]}),
        }
    }
    #[test]
    fn legacy_tags_and_collections_survive_restart() -> Result<()> {
        let t = temp();
        let p = fixture(b"saved");
        let store = Store::open(t.0.clone(), None)?;
        store.persist(&p, b"saved")?;
        drop(store);
        fs::write(
            t.0.join("labels.json"),
            serde_json::to_vec(&serde_json::json!({
                (p.id.clone()): {"label":"","cleared":false}
            }))?,
        )?;
        let mut store = Store::open(t.0.clone(), None)?;
        let ids = std::slice::from_ref(&p.id);
        store.organize(ids, Some(" Attempt 2 "), Some(true))?;
        assert_eq!(store.edit(ids, None, Some(true), true)?, 0);
        drop(store);
        let mut store = Store::open(t.0.clone(), None)?;
        assert!(store.book.tag(&p).bookmarked);
        assert_eq!(store.book.collection(&p), "Attempt 2");
        store.organize(ids, Some(""), None)?;
        assert_eq!(store.book.collection(&p), "");
        assert!(store.book.tag(&p).bookmarked);
        store.organize(ids, None, Some(false))?;
        store.practice(&p.id, true)?;
        assert_eq!(store.edit(ids, None, Some(true), true)?, 0);
        drop(store);
        let store = Store::open(t.0.clone(), None)?;
        assert!(store.book.tag(&p).practice);
        assert!(!store.book.tag(&p).bookmarked);
        Ok(())
    }
    #[test]
    fn upgrade_v020_fixture_preserves_metadata_and_practice_protection() -> Result<()> {
        let t = temp();
        let dir = t.0.join("Checkpoints");
        fs::create_dir_all(&dir)?;
        let make = |raw: &[u8], date: f64, floor: i64| {
            let name = "1_WATCHER.autosave".to_owned();
            let digest = hash(raw);
            Point {
                id: format!("{name}-{digest}"),
                name,
                digest,
                date,
                state: serde_json::json!({
                    "seed": 424242,
                    "ascension_level": 20,
                    "floor_num": floor,
                    "current_health": 60,
                    "max_health": 72,
                    "gold": 120,
                    "cards": [{"id": "Strike_P"}],
                    "relics": ["PureWater"]
                }),
            }
        };
        let bookmarked = make(b"v020-bookmarked", 10., 5);
        let archived = make(b"v020-archived", 20., 8);
        let plain = make(b"v020-plain", 30., 11);
        let deleted = make(b"v020-deleted", 40., 14);
        for (p, raw) in [
            (&bookmarked, b"v020-bookmarked".as_slice()),
            (&archived, b"v020-archived".as_slice()),
            (&plain, b"v020-plain".as_slice()),
        ] {
            fs::write(dir.join(format!("{}.save", p.id)), raw)?;
            fs::write(dir.join(format!("{}.json", p.id)), serde_json::to_vec(p)?)?;
        }
        // Stray deleted save file from an interrupted v0.2.0 delete should still be cleaned up.
        let stray = dir.join(format!("{}.save", deleted.id));
        fs::write(&stray, b"v020-deleted")?;
        // Exact published v0.2.0 Tag JSON (no practice or attempts fields).
        fs::write(
            t.0.join("labels.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                (bookmarked.id.clone()): {
                    "label": "Boss prep",
                    "cleared": false,
                    "collection": "Act 2",
                    "bookmarked": true
                },
                (archived.id.clone()): {
                    "label": "Old branch",
                    "cleared": true,
                    "collection": "Act 2"
                },
                (deleted.id.clone()): {
                    "label": "",
                    "cleared": false,
                    "deleted": true
                }
            }))?,
        )?;
        let mut store = Store::open(t.0.clone(), None)?;
        assert!(store.warnings.is_empty());
        assert!(!stray.exists());
        assert_eq!(store.book.points.len(), 3);
        let tag = store.book.tag(&bookmarked);
        assert_eq!(tag.label, "Boss prep");
        assert!(!tag.cleared && tag.bookmarked && !tag.practice);
        assert_eq!(tag.collection, "Act 2");
        assert!(store.book.attempts(&bookmarked).is_empty());
        let archived_tag = store.book.tag(&archived);
        assert!(archived_tag.cleared && archived_tag.label == "Old branch");
        assert_eq!(archived_tag.collection, "Act 2");
        // Practice is independent of bookmarks and notes, and protects against bulk archiving.
        store.practice(&bookmarked.id, true)?;
        store.practice(&plain.id, true)?;
        assert_eq!(
            store.edit(
                &[bookmarked.id.clone(), plain.id.clone()],
                None,
                Some(true),
                true
            )?,
            0
        );
        // Single checkpoint archive (protect=false) still works on a practice checkpoint.
        assert_eq!(
            store.edit(std::slice::from_ref(&plain.id), None, Some(true), false)?,
            1
        );
        assert!(store.book.tag(&plain).cleared && store.book.tag(&plain).practice);
        store.practice(&bookmarked.id, false)?;
        let tag = store.book.tag(&bookmarked);
        assert!(
            !tag.practice
                && tag.bookmarked
                && tag.label == "Boss prep"
                && tag.collection == "Act 2"
        );
        drop(store);
        let store = Store::open(t.0.clone(), None)?;
        assert!(store.warnings.is_empty());
        assert!(store.book.tag(&plain).practice && store.book.tag(&plain).cleared);
        assert!(store.book.tag(&bookmarked).bookmarked && !store.book.tag(&bookmarked).practice);
        Ok(())
    }
    #[test]
    fn mixed_archive_and_damaged_labels() -> Result<()> {
        let t = temp();
        let dir = t.0.join("Checkpoints");
        let store = Store::open(t.0.clone(), None)?;
        store.persist(&fixture(b"ok"), b"ok")?;
        store.persist(&fixture(b"bad"), b"corrupt")?;
        store.persist(&fixture(b"missing"), b"missing")?;
        fs::remove_file(dir.join(format!("{}.save", fixture(b"missing").id)))?;
        fs::write(dir.join("broken.json"), b"{")?;
        drop(store);
        let store = Store::open(t.0.clone(), None)?;
        assert_eq!(store.book.points.len(), 1);
        assert_eq!(store.warnings.len(), 3);
        drop(store);
        let labels = t.0.join("labels.json");
        fs::write(&labels, b"{")?;
        let mut store = Store::open(t.0.clone(), None)?;
        assert_eq!(store.warnings.len(), 4);
        assert_eq!(store.book.points.len(), 1);
        assert!(
            store
                .edit(&[fixture(b"ok").id], Some("new"), None, false)
                .is_err()
        );
        assert!(store.scan().is_err());
        assert!(store.import(&t.0).is_err());
        assert_eq!(fs::read(labels)?, b"{");
        Ok(())
    }

    #[test]
    fn scan_retries_by_content_and_keeps_healthy_profiles() -> Result<()> {
        let t = temp();
        let saves = t.0.join("saves");
        fs::create_dir(&saves)?;
        let save = |name: &str, bytes: &[u8], seconds| -> Result<()> {
            let mut file = fs::File::create(saves.join(name))?;
            file.write_all(bytes)?;
            file.set_modified(SystemTime::now() - Duration::from_secs(seconds))?;
            Ok(())
        };
        save("WATCHER.autosave", b"bad", 1)?;
        save("IRONCLAD.autosave", b"old", 5)?;
        save("DEFECT.autosave", b"new", 2)?;
        let mut store = Store::open(t.0.clone(), t.0.clone())?;
        let calls = Cell::new(0);
        let decoder = |_: &Store, bytes: &[u8]| {
            calls.set(calls.get() + 1);
            ensure!(bytes != b"bad", "unreadable");
            Ok(fixture(bytes).state)
        };
        for _ in 0..2 {
            let error = store.scan_with(decoder).unwrap_err();
            assert!(error.to_string().contains("WATCHER.autosave"));
            assert_eq!(store.book.points.len(), 2);
            assert_eq!(store.book.points[0].name, "DEFECT.autosave");
            assert_eq!(calls.get(), 3);
        }
        store.retries.values_mut().next().unwrap().after = Instant::now();
        assert!(store.scan_with(decoder).is_err());
        assert_eq!(calls.get(), 4);
        save("WATCHER.autosave", b"fixed", 1)?;
        assert_eq!(store.scan_with(decoder)?, 1);
        assert_eq!(calls.get(), 5);
        Ok(())
    }

    #[test]
    fn decoder_timeout() -> Result<()> {
        if env::var_os("CAMPFIRE_TEST_SLOW_CHILD").is_some() {
            std::thread::sleep(Duration::from_secs(5));
            return Ok(());
        }
        let t = temp();
        let mut cmd = Command::new(env::current_exe()?);
        cmd.args(["--exact", "tests::decoder_timeout"])
            .env("CAMPFIRE_TEST_SLOW_CHILD", "1");
        let error = run_decoder(&mut cmd, &t.0, Duration::from_millis(100)).unwrap_err();
        assert!(error.to_string().contains("timed out"));
        Ok(())
    }

    #[test]
    fn final_pair_check_preserves_external_changes_and_flags_restart() -> Result<()> {
        let t = temp();
        let undo = t.0.join("Before restore/attempt");
        let name = "DEFECT.autosave";
        let backup = t.0.join(format!("{name}.backUp"));
        fs::write(&backup, b"old backup")?;
        fs::write(t.0.join(name), b"old primary")?;
        let calls = Cell::new(0);
        let result = replace(&t.0, &undo, name, b"new", || {
            calls.set(calls.get() + 1);
            if calls.get() == 3 {
                assert!(undo.join(PENDING).is_file());
                fs::write(&backup, b"external")?;
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&backup)?, b"external");
        assert_eq!(fs::read(t.0.join(name))?, b"old primary");
        assert_eq!(
            fs::read(undo.join(format!("{name}.backUp")))?,
            b"old backup"
        );
        let mut store = Store::open(t.0.clone(), None)?;
        assert!(store.warnings[0].contains(PENDING));
        assert!(
            store
                .restore("anything")
                .unwrap_err()
                .to_string()
                .contains(PENDING)
        );
        fs::rename(undo.join(PENDING), undo.join("resolved.json"))?;
        check_recovery(&t.0)?;
        Ok(())
    }

    #[test]
    fn permanent_delete_is_scoped_and_survives_scanning() -> Result<()> {
        let t = temp();
        let mut store = Store::open(t.0.clone(), t.0.clone())?;
        let mut ids = vec![];
        for data in [b"one", b"two", b"new", b"old"] {
            let p = fixture(data);
            store.persist(&p, data)?;
            ids.push(p.id.clone());
            store.book.points.push(p);
        }
        store.edit(&ids[..3], Some("personal note"), Some(true), false)?;
        let dir = t.0.join("Checkpoints");
        let file = |i: usize, ext: &str| dir.join(format!("{}.{ext}", ids[i]));
        let saves = t.0.join("saves");
        let backups = t.0.join("Before restore");
        fs::create_dir(&saves)?;
        fs::create_dir(&backups)?;
        for folder in [&saves, &backups] {
            fs::write(folder.join("1_THE_SILENT.autosave"), b"one")?;
            fs::write(folder.join("1_THE_SILENT.autosave.backUp"), b"two")?;
        }
        // Reject the entire request if even one ID belongs to History.
        assert!(store.delete_archived(&ids).is_err());
        assert!(store.delete_archived(&["../labels".to_owned()]).is_err());
        assert!(file(0, "save").exists() && file(0, "json").exists());
        assert_eq!(store.delete_archived(&ids[..2])?, 2);
        for (i, id) in ids.iter().take(2).enumerate() {
            assert!(!file(i, "json").exists() && !file(i, "save").exists());
            assert!(store.book.tags[id].label.is_empty());
        }
        drop(store);
        // Simulate interruption between removing an index and its paired data.
        fs::write(file(0, "save"), b"one")?;
        let mut store = Store::open(t.0.clone(), t.0.clone())?;
        assert!(!file(0, "save").exists());
        assert_eq!(store.book.points.len(), 2);
        assert_eq!(store.book.tags[&ids[2]].label, "personal note");
        for folder in [&saves, &backups] {
            assert_eq!(fs::read(folder.join("1_THE_SILENT.autosave"))?, b"one");
            assert_eq!(
                fs::read(folder.join("1_THE_SILENT.autosave.backUp"))?,
                b"two"
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(225));
        assert_eq!(store.scan()?, 0);
        Ok(())
    }
    #[test]
    fn filenames() {
        assert!(valid("2_THE_SILENT.autosave"));
        assert!(valid("DEFECT.autosave"));
        for s in [
            "../WATCHER.autosave",
            "0_../DEFECT.autosave",
            "WATCHER.autosave.backUp",
            "FOO.autosave",
        ] {
            assert!(!valid(s))
        }
    }
    #[test]
    fn integrity() {
        let p = fixture(b"original");
        assert!(p.verify(b"original").is_ok());
        assert!(p.verify(b"corrupt").is_err());
        assert_eq!(p.cards(), ["Footwork+"])
    }
    #[test]
    fn labels_survive_restart_and_bulk_clear() -> Result<()> {
        let t = temp();
        let mut s = Store::open(t.0.clone(), t.0.clone())?;
        let mut ids = vec![];
        for b in [b"one", b"two"] {
            let p = fixture(b);
            s.persist(&p, b)?;
            ids.push(p.id.clone());
            s.book.points.push(p)
        }
        s.edit(&ids[..1], Some("Boss thử"), None, false)?;
        assert_eq!(s.edit(&ids, None, Some(true), true)?, 1);
        drop(s);
        let mut s = Store::open(t.0.clone(), t.0.clone())?;
        assert!(
            s.book
                .points
                .iter()
                .any(|p| s.book.matches(p, "boss thử", false))
        );
        assert_eq!(
            s.book
                .points
                .iter()
                .filter(|p| s.book.matches(p, "footwork", true))
                .count(),
            1
        );
        s.edit(&ids, None, Some(false), false)?;
        assert!(s.book.points.iter().all(|p| !s.book.tag(p).cleared));
        s.edit(&ids[..1], Some(""), None, false)?;
        assert_eq!(s.edit(&ids, None, Some(true), true)?, 2);
        Ok(())
    }
    #[test]
    fn edits_preserve_unknown_metadata_and_prune_only_empty_tags() -> Result<()> {
        let t = temp();
        let edited = fixture(b"edited");
        let visit = fixture(b"visit");
        let plain = fixture(b"plain");
        let archived = fixture(b"archived");
        let other = fixture(b"other");
        let future_only = fixture(b"future-only");
        let orphan_id = format!("WATCHER.autosave-{}", hash(b"orphan"));
        let default_other_id = format!("IRONCLAD.autosave-{}", hash(b"default-other"));

        let store = Store::open(t.0.clone(), None)?;
        for (point, bytes) in [
            (&edited, b"edited".as_slice()),
            (&visit, b"visit".as_slice()),
            (&plain, b"plain".as_slice()),
            (&archived, b"archived".as_slice()),
            (&other, b"other".as_slice()),
            (&future_only, b"future-only".as_slice()),
        ] {
            store.persist(point, bytes)?;
        }
        drop(store);

        let nested = serde_json::json!({
            "flag": false,
            "count": 3,
            "ratio": 1.5,
            "empty_obj": {},
            "empty_arr": [],
            "nullable": null,
            "items": [1, "two", {"deep": [true, false]}]
        });
        let attempt_meta = serde_json::json!({"outcome": "victory", "turns": 9});
        let initial = serde_json::json!({
            (edited.id.clone()): {
                "label": "Initial note",
                "cleared": false,
                "collection": "Act 3",
                "bookmarked": true,
                "practice": true,
                "attempts": [{
                    "started": "2026-12-24 12:00:00 UTC",
                    "visits": [archived.id.clone()],
                    "future_attempt": attempt_meta
                }],
                "nested": nested
            },
            (plain.id.clone()): {
                "label": "Temporary",
                "cleared": false,
                "collection": "Temp",
                "bookmarked": true,
                "practice": true
            },
            (archived.id.clone()): {
                "label": "Old run",
                "cleared": true,
                "custom_archived": {"drop_on_delete": true}
            },
            (other.id.clone()): {
                "label": "",
                "cleared": false,
                "collection": "Untouched run",
                "bookmarked": true,
                "practice": true,
                "future_other": {"keep": [true, 7]}
            },
            (orphan_id.clone()): {
                "label": "Missing checkpoint",
                "cleared": true,
                "custom": {"keep": [1, 2, 3]}
            },
            (default_other_id.clone()): {
                "label": "",
                "cleared": false
            },
            (future_only.id.clone()): {
                "future_flag": true,
                "nested": {"schema": 4}
            }
        });
        let labels_path = t.0.join("labels.json");
        fs::write(&labels_path, serde_json::to_vec_pretty(&initial)?)?;
        let read_labels =
            || -> Result<Value> { Ok(serde_json::from_slice(&fs::read(&labels_path)?)?) };

        let mut store = Store::open(t.0.clone(), None)?;
        assert!(store.warnings.is_empty());

        // Edit notes, archive state, collections, bookmarks, practice and replay links.
        store.edit(
            std::slice::from_ref(&edited.id),
            Some("  Updated note  "),
            Some(true),
            false,
        )?;
        store.organize(
            std::slice::from_ref(&edited.id),
            Some("Heart prep"),
            Some(false),
        )?;
        store.link_visit(&edited.id, 0, &visit.id, true)?;
        store.link_visit(&edited.id, 0, &visit.id, false)?;
        let json = read_labels()?;
        assert_eq!(json[&edited.id]["label"], "Updated note");
        assert_eq!(json[&edited.id]["cleared"], true);
        assert_eq!(json[&edited.id]["collection"], "Heart prep");
        assert!(json[&edited.id].get("bookmarked").is_none());
        assert!(!store.book.is_bookmarked(&edited));
        assert_eq!(
            json[&edited.id]["attempts"][0]["visits"],
            serde_json::json!([archived.id])
        );
        assert_eq!(
            json[&edited.id]["attempts"][0]["future_attempt"],
            attempt_meta
        );
        assert_eq!(json[&edited.id]["nested"], nested);

        // Removing the last known field via practice, edit, and organize must preserve unknown metadata.
        store.practice(&future_only.id, true)?;
        store.practice(&future_only.id, false)?;
        let json = read_labels()?;
        assert!(json[&future_only.id].get("practice").is_none());
        assert_eq!(json[&future_only.id]["future_flag"], true);
        assert_eq!(
            json[&future_only.id]["nested"],
            serde_json::json!({"schema": 4})
        );

        store.edit(
            std::slice::from_ref(&edited.id),
            Some(""),
            Some(false),
            false,
        )?;
        store.organize(std::slice::from_ref(&edited.id), Some(""), Some(false))?;
        store.practice(&edited.id, false)?;
        let json = read_labels()?;
        assert_eq!(json[&edited.id]["nested"], nested);
        assert_eq!(
            json[&edited.id]["attempts"][0]["future_attempt"],
            attempt_meta
        );

        // Removing the last known field on a plain entry without unknown metadata prunes it.
        store.edit(std::slice::from_ref(&plain.id), Some(""), None, false)?;
        store.organize(std::slice::from_ref(&plain.id), Some(""), Some(false))?;
        assert!(!store.book.is_bookmarked(&plain));
        assert!(read_labels()?.as_object().unwrap().get(&plain.id).is_none());

        // Deleting an archived visit removes its link while preserving unknown tag and attempt fields.
        assert_eq!(
            store.delete_archived(std::slice::from_ref(&archived.id))?,
            1
        );
        let json = read_labels()?;
        assert_eq!(json[&archived.id]["deleted"], true);
        assert!(json[&archived.id].get("custom_archived").is_none());
        assert_eq!(
            json[&edited.id]["attempts"][0]["visits"],
            serde_json::json!([])
        );
        assert_eq!(
            json[&edited.id]["attempts"][0]["future_attempt"],
            attempt_meta
        );
        assert_eq!(json[&edited.id]["nested"], nested);
        assert_eq!(json[&other.id], initial[&other.id]);
        assert_eq!(json[&orphan_id], initial[&orphan_id]);
        assert_eq!(json[&default_other_id], initial[&default_other_id]);

        // Malformed known fields put the archive in read-only mode without altering labels.json.
        drop(store);
        for bad in [
            br#"{"bad":{"label":123}}"#.as_slice(),
            br#"{"bad":{"label":null}}"#,
            br#"{"bad":{"cleared":"yes"}}"#,
            br#"{"bad":{"collection":42}}"#,
            br#"{"bad":{"bookmarked":"true"}}"#,
            br#"{"bad":{"practice":"yes"}}"#,
            br#"{"bad":{"deleted":1}}"#,
            br#"{"bad":{"attempts":"not-an-array"}}"#,
            br#"{"bad":{"attempts":[{"started":123,"visits":[]}]}}"#,
            br#"{"bad":{"attempts":[{"started":"2026-12-24","visits":[123]}]}}"#,
            br#"{"bad":["not-an-object"]}"#,
            br#"[]"#,
        ] {
            fs::write(&labels_path, bad)?;
            let mut readonly = Store::open(t.0.clone(), None)?;
            assert_eq!(readonly.warnings.len(), 1);
            assert!(
                readonly
                    .edit(std::slice::from_ref(&edited.id), Some("x"), None, false)
                    .is_err()
            );
            assert!(
                readonly
                    .organize(std::slice::from_ref(&edited.id), Some("c"), Some(true))
                    .is_err()
            );
            assert!(readonly.practice(&edited.id, true).is_err());
            assert_eq!(fs::read(&labels_path)?, bad);
        }
        Ok(())
    }
    #[test]
    fn parallel_open_preserves_order_warnings_and_interrupted_delete_cleanup() -> Result<()> {
        let t = temp();
        let dir = t.0.join("Checkpoints");
        fs::create_dir_all(&dir)?;

        let mut expected_ids = Vec::new();
        let mut labels = BTreeMap::new();
        for idx in 0..64usize {
            let hero = [
                "IRONCLAD.autosave",
                "1_THE_SILENT.autosave",
                "2_DEFECT.autosave",
                "WATCHER.autosave",
            ][idx % 4];
            let raw = format!("parallel-checkpoint-{idx:03}");
            let digest = hash(raw.as_bytes());
            let id = format!("{hero}-{digest}");
            let p = Point {
                id: id.clone(),
                name: hero.into(),
                date: 1000.0 + idx as f64,
                digest,
                state: serde_json::json!({
                    "seed": 100 + idx as i64,
                    "floor_num": (idx % 50) + 1,
                    "cards": [{"id": "Strike_R"}],
                    "relics": ["Anchor"]
                }),
            };
            fs::write(dir.join(format!("{id}.save")), raw.as_bytes())?;
            fs::write(dir.join(format!("{id}.json")), serde_json::to_vec(&p)?)?;
            expected_ids.push(id.clone());
            if idx == 0 {
                labels.insert(
                    id,
                    serde_json::json!({
                        "label": "Keep me",
                        "cleared": false,
                        "future_nested": {"ok": [1, true]}
                    }),
                );
            }
        }
        expected_ids.reverse();

        // Add 4 damaged entries to verify warnings are preserved across parallel workers.
        let tampered = fixture(b"tampered-original");
        fs::write(dir.join(format!("{}.save", tampered.id)), b"tampered-bytes")?;
        fs::write(
            dir.join(format!("{}.json", tampered.id)),
            serde_json::to_vec(&tampered)?,
        )?;
        let missing_save = fixture(b"missing-save");
        fs::write(
            dir.join(format!("{}.json", missing_save.id)),
            serde_json::to_vec(&missing_save)?,
        )?;
        let mismatch = fixture(b"mismatch");
        fs::write(dir.join("wrong-name.json"), serde_json::to_vec(&mismatch)?)?;
        fs::write(dir.join("corrupt.json"), b"{not valid json")?;

        // Add stray files for a deleted tombstone to verify interrupted delete cleanup.
        let deleted = fixture(b"deleted-stray");
        let stray_save = dir.join(format!("{}.save", deleted.id));
        let stray_json = dir.join(format!("{}.json", deleted.id));
        fs::write(&stray_save, b"deleted-stray")?;
        fs::write(&stray_json, serde_json::to_vec(&deleted)?)?;
        labels.insert(
            deleted.id.clone(),
            serde_json::json!({"label": "", "cleared": false, "deleted": true}),
        );

        fs::write(t.0.join("labels.json"), serde_json::to_vec_pretty(&labels)?)?;

        let mut store = Store::open(t.0.clone(), None)?;
        assert_eq!(store.book.points.len(), 64);
        assert_eq!(store.warnings.len(), 4);
        assert!(!stray_save.exists() && !stray_json.exists());
        let actual_ids: Vec<_> = store.book.points.iter().map(|p| p.id.clone()).collect();
        assert_eq!(actual_ids, expected_ids);

        // Bulk edit rejects unknown IDs atomically without mutating tags.
        let bad_bulk = vec![expected_ids[0].clone(), "unknown-id".into()];
        assert!(store.edit(&bad_bulk, None, Some(true), false).is_err());
        assert!(!store.book.is_cleared(&store.book.points[0]));

        // Bulk archive + bulk delete work across >1 IDs and preserve unknown metadata.
        let bulk_ids = expected_ids[1..5].to_vec();
        assert_eq!(store.edit(&bulk_ids, None, Some(true), false)?, 4);
        assert_eq!(store.delete_archived(&bulk_ids)?, 4);
        assert_eq!(store.book.points.len(), 60);

        let raw_labels: Value = serde_json::from_slice(&fs::read(t.0.join("labels.json"))?)?;
        assert_eq!(
            raw_labels[expected_ids.last().unwrap()]["future_nested"],
            serde_json::json!({"ok": [1, true]})
        );
        Ok(())
    }

    #[test]
    fn search_matches_reference_across_fields_unicode_and_boundaries() -> Result<()> {
        let t = temp();
        let mut store = Store::open(t.0.clone(), None)?;
        let points = [
            Point {
                id: format!("1_THE_SILENT.autosave-{}", hash(b"s1")),
                name: "1_THE_SILENT.autosave".into(),
                date: 10.,
                digest: hash(b"s1"),
                state: serde_json::json!({
                    "seed": 424242,
                    "floor_num": 16,
                    "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoomElite",
                    "post_combat": true,
                    "cards": [
                        {"id": "Strike_G", "upgrades": 0},
                        {"id": "Footwork", "upgrades": 1},
                        {"id": "Searing Blow", "upgrades": 4}
                    ],
                    "relics": ["Ring of the Snake", "Bag of Preparation"]
                }),
            },
            Point {
                id: format!("IRONCLAD.autosave-{}", hash(b"s2")),
                name: "IRONCLAD.autosave".into(),
                date: 20.,
                digest: hash(b"s2"),
                state: serde_json::json!({
                    "seed": -56,
                    "floor_num": 3,
                    "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoom",
                    "post_combat": false,
                    "cards": [{"title": "Bash", "upgrades": 1}, {"id": "Defend_R"}],
                    "relics": null
                }),
            },
            Point {
                id: format!("WATCHER.autosave-{}", hash(b"s3")),
                name: "WATCHER.autosave".into(),
                date: 30.,
                digest: hash(b"s3"),
                state: serde_json::json!({
                    "seed": 0,
                    "floor_num": 50,
                    "current_room": "com.megacrit.cardcrawl.rooms.RestRoom",
                    "cards": [{"id": "Eruption", "upgrades": 1}, {"id": "Vigilance"}],
                    "relics": ["PureWater", "Lantern"]
                }),
            },
        ];
        for (p, raw) in points
            .iter()
            .zip([b"s1".as_slice(), b"s2".as_slice(), b"s3".as_slice()])
        {
            store.persist(p, raw)?;
            store.book.points.push(p.clone());
        }
        store.edit(
            std::slice::from_ref(&points[0].id),
            Some("Boss thử prep"),
            Some(false),
            false,
        )?;
        store.edit(
            std::slice::from_ref(&points[2].id),
            Some("Campfire split"),
            Some(true),
            false,
        )?;

        let reference = |book: &Book, p: &Point, q: &str, cleared: bool| -> bool {
            let tag = book.tag(p);
            tag.cleared == cleared
                && (q.trim().is_empty()
                    || format!(
                        "{} {} {} {} {} {}",
                        p.title(),
                        p.seed(),
                        p.room(),
                        tag.label,
                        p.cards().join(" "),
                        p.state["relics"]
                    )
                    .to_lowercase()
                    .contains(&q.trim().to_lowercase()))
        };

        let seed0 = points[0].seed();
        let cross_title_seed = format!("floor 16 {seed0}");
        let queries = [
            "",
            "   ",
            "silent",
            "1_silent",
            "Floor 16",
            "floor 16",
            "1_silent   /   floor 16",
            &cross_title_seed,
            "elite",
            "after combat",
            "before combat",
            "elite · after",
            "boss thử",
            "thử prep",
            "footwork+",
            "footwork",
            "searing blow+4",
            "+4",
            "4",
            "strike_g footwork+",
            "bag of preparation",
            "[\"purewater\"",
            "\",\"lantern",
            "null",
            "campfire",
            "zzzznomatch",
            "boss prep 6 floor",
        ];

        for cleared in [false, true] {
            for q in queries {
                let q_lower = q.trim().to_lowercase();
                for p in &store.book.points {
                    let expected = reference(&store.book, p, q, cleared);
                    assert_eq!(
                        store.book.matches(p, q, cleared),
                        expected,
                        "Book::matches mismatch for q={q:?} cleared={cleared} id={}",
                        p.id
                    );
                    assert_eq!(
                        store.book.matches_query(p, &q_lower, cleared),
                        expected,
                        "Book::matches_query mismatch for q={q:?} cleared={cleared} id={}",
                        p.id
                    );
                }
            }
        }
        Ok(())
    }
    #[test]
    fn rollback() -> Result<()> {
        let t = temp();
        let n = "IRONCLAD.autosave";
        let backup = t.0.join(format!("{n}.backUp"));
        fs::write(&backup, b"first")?;
        let i = Cell::new(0);
        assert!(
            replace(&t.0, &t.0.join("undo"), n, b"new", || {
                i.set(i.get() + 1);
                ensure!(i.get() != 3, "Game reopened");
                Ok(())
            })
            .is_err()
        );
        assert_eq!(fs::read(backup)?, b"first");
        assert!(!t.0.join(n).exists());
        Ok(())
    }
    #[test]
    fn restore_and_backup() -> Result<()> {
        let t = temp();
        let n = "DEFECT.autosave";
        fs::write(t.0.join(n), b"before")?;
        let undo = t.0.join("undo");
        replace(&t.0, &undo, n, b"after", || Ok(()))?;
        assert_eq!(fs::read(undo.join(n))?, b"before");
        for file in [n.to_string(), format!("{n}.backUp")] {
            assert_eq!(fs::read(t.0.join(file))?, b"after")
        }
        Ok(())
    }
}

#[test]
#[ignore = "Requires CAMPFIRE_TEST_SAVE pointing to a WATCHER checkpoint and a local Steam install"]
fn steam_round_trip() -> Result<()> {
    let (_, game) = paths()?;
    let temp = tests::temp();
    let data = fs::read(
        env::var_os("CAMPFIRE_TEST_SAVE")
            .context("Set CAMPFIRE_TEST_SAVE to a copy of a Watcher save")?,
    )?;
    let store = Store::open(temp.0.join("archive"), game)?;
    let state = store.decode(&data)?;
    let name = "WATCHER.autosave";
    let digest = hash(&data);
    let p = Point {
        id: format!("{name}-{digest}"),
        name: name.into(),
        digest,
        date: 1.,
        state,
    };
    p.verify(&data)?;
    store.persist(&p, &data)?;
    let files = temp.0.join("copies");
    fs::create_dir(&files)?;
    fs::write(files.join(name), b"prior")?;
    let backup = temp.0.join("backup");
    replace(&files, &backup, name, &data, || Ok(()))?;
    assert_eq!(fs::read(files.join(name))?, data);
    assert_eq!(fs::read(files.join(format!("{name}.backUp")))?, data);
    assert_eq!(fs::read(backup.join(name))?, b"prior");
    Ok(())
}
