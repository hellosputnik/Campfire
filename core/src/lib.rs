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
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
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
    pub fn same_settings(&self, other: &Self) -> bool {
        self.name == other.name
            && ["seed", "ascension_level", "daily_date"].iter().all(|key| {
                self.state[*key].as_i64().unwrap_or_default()
                    == other.state[*key].as_i64().unwrap_or_default()
            })
    }
    pub fn verify(&self, b: &[u8]) -> Result<()> {
        ensure!(
            valid(&self.name)
                && self.digest == hash(b)
                && self.id == format!("{}-{}", self.name, self.digest),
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
    pub fn seed(&self) -> String {
        let mut n = self.state["seed"].as_i64().unwrap_or(0) as u64;
        let mut out = String::new();
        loop {
            out.insert(
                0,
                b"0123456789ABCDEFGHIJKLMNPQRSTUVWXYZ"[(n % 35) as usize] as char,
            );
            n /= 35;
            if n == 0 {
                return out;
            }
        }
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
    pub fn room(&self) -> String {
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
        format!(
            "{}{}",
            kind,
            if self.state["post_combat"] == true {
                " · After combat"
            } else if r.starts_with("MonsterRoom") {
                " · Before combat"
            } else {
                ""
            }
        )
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
    pub fn tag(&self, p: &Point) -> Tag {
        self.tags.get(&p.id).cloned().unwrap_or_default()
    }
    pub fn matches(&self, p: &Point, q: &str, cleared: bool) -> bool {
        let t = self.tag(p);
        t.cleared == cleared
            && (q.trim().is_empty()
                || format!(
                    "{} {} {} {} {} {}",
                    p.title(),
                    p.seed(),
                    p.room(),
                    t.label,
                    p.cards().join(" "),
                    p.state["relics"]
                )
                .to_lowercase()
                .contains(&q.trim().to_lowercase()))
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
        let entries = fs::read_dir(dir)?;
        for f in entries {
            let result = match f {
                Ok(entry) => {
                    let path = entry.path();
                    self.import_entry(&path, local, &mut known)
                        .with_context(|| format!("Skipped {}", path.display()))
                }
                Err(e) => Err(e.into()),
            };
            if let Err(e) = result {
                if !local {
                    self.sort();
                    return Err(e);
                }
                self.warnings.push(format!("{e:#}"));
            }
        }
        self.sort();
        Ok(self.book.points.len() - before)
    }
    fn import_entry(
        &mut self,
        path: &Path,
        local: bool,
        known: &mut HashSet<String>,
    ) -> Result<()> {
        // Finish interrupted deletes only in our own checkpoint directory.
        if local
            && matches!(
                path.extension().and_then(|v| v.to_str()),
                Some("json" | "save")
            )
            && let Some(id) = path.file_stem().and_then(|v| v.to_str())
            && self.deleted(id)
            && valid_id(id)
        {
            ensure!(
                fs::symlink_metadata(path.parent().context("Missing archive directory")?)?.is_dir(),
                "Invalid checkpoint directory"
            );
            fs::remove_file(path)?;
            return Ok(());
        }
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
        if !local {
            self.persist(&p, &data)?;
            // An explicit import can bring back a previously deleted checkpoint.
            if self.deleted(&p.id) {
                let mut tags = self.book.tags.clone();
                tags.remove(&p.id);
                self.save_tags(tags)?;
            }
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
        self.book.points.sort_by(|a, b| b.date.total_cmp(&a.date))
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
        let mut tags = self.book.tags.clone();
        let mut n = 0;
        for id in ids {
            ensure!(
                self.book.points.iter().any(|p| p.id == *id),
                "Unknown checkpoint"
            );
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
        let mut tags = self.book.tags.clone();
        let mut files = Vec::new();
        for id in &targets {
            ensure!(
                valid_id(id) && tags.get(*id).is_some_and(|t| t.cleared && !t.deleted),
                "Only archived checkpoints can be deleted"
            );
            let p = self
                .book
                .points
                .iter()
                .find(|p| p.id == *id)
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
        for i in 0..2 {
            assert!(!file(i, "json").exists() && !file(i, "save").exists());
            assert!(store.book.tags[&ids[i]].label.is_empty());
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
        assert_eq!(json[&edited.id]["practice"], true);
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
        assert!(read_labels()?.as_object().unwrap().get(&plain.id).is_some());
        store.practice(&plain.id, false)?;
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
