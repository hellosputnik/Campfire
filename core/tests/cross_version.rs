use anyhow::Result;
use campfire_core::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const BOSS_ID: &str =
    "1_WATCHER.autosave-3c9bc9d6cf4de345c9ebda08a3817eb939360374f18d1feca64a497e604e9fcf";
const ARCHIVED_ID: &str =
    "1_WATCHER.autosave-a15ca96ceaac4b230cdb2c3082a83465ecb9b77be2bc7f7544d38d4884fe991e";
const PLAIN_ID: &str =
    "1_WATCHER.autosave-1d9d3374b6a7afac5f411dfe251beeee92d95bc24daa6441f5422ff5ba2b1e67";
const OTHER_ID: &str =
    "DEFECT.autosave-efac9a03428d5e177dda7b389592b9530564bc5a56574a748c327d3fbe99b8b2";
const DELETED_ID: &str =
    "1_WATCHER.autosave-79600fa7f68fd741e964b640a6ae0ea1771bbd3a118b77119e8ea6882611910f";

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(label: &str) -> Result<TempDir> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let path = env::temp_dir().join(format!(
        "campfire-xver-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&path)?;
    Ok(TempDir(path))
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn copy_v020_fixture(label: &str) -> Result<TempDir> {
    let temp = temp_dir(label)?;
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v0.2.0");
    copy_dir(&fixture, &temp.0)?;
    Ok(temp)
}

/// Compatible reader/writer matching the upcoming 0.3.x labels.json schema.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
struct UpcomingAttempt {
    started: String,
    visits: Vec<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Default, Clone, Serialize, Deserialize, Debug, PartialEq)]
struct UpcomingTag {
    #[serde(default)]
    label: String,
    #[serde(default)]
    cleared: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    collection: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    bookmarked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    practice: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attempts: Vec<UpcomingAttempt>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

fn read_upcoming(path: &Path) -> Result<BTreeMap<String, UpcomingTag>> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn write_upcoming(path: &Path, tags: &BTreeMap<String, UpcomingTag>) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(tags)?)?;
    Ok(())
}

#[test]
fn upgrade_v020_to_021_to_upcoming_and_rollback_to_021_round_trip() -> Result<()> {
    let dir = copy_v020_fixture("round-trip")?;
    let labels_path = dir.0.join("labels.json");
    let stray = dir.0.join("Checkpoints").join(format!("{DELETED_ID}.save"));
    assert!(stray.is_file());

    // 1. Upgrade synthetic v0.2.0 archive into actual 0.2.1 Store.
    let mut store = Store::open(dir.0.clone(), None)?;
    assert!(store.warnings.is_empty());
    assert!(!stray.exists());
    assert_eq!(store.book.points.len(), 4);
    let boss = store
        .book
        .points
        .iter()
        .find(|p| p.id == BOSS_ID)
        .unwrap()
        .clone();
    let archived = store
        .book
        .points
        .iter()
        .find(|p| p.id == ARCHIVED_ID)
        .unwrap()
        .clone();
    assert_eq!(store.book.tag(&boss).label, "Boss prep");
    assert!(store.book.tag(&boss).bookmarked);
    assert_eq!(store.book.collection(&boss), "Act 1");
    assert!(store.book.tag(&archived).cleared);
    store.edit(&[BOSS_ID.to_owned()], Some("Boss prep 0.2.1"), None, false)?;
    store.organize(&[PLAIN_ID.to_owned()], Some("Act 1"), None)?;
    drop(store);

    // 2. Upgrade 0.2.1 archive into upcoming 0.3.x schema and write practice, attempts & nested unknown data.
    let nested = json!({
        "version": 4,
        "flags": {"beta": true, "archived_meta": false},
        "scores": [1, 2.5, null, {"deep": ["a", "b"]}],
        "empty": {}
    });
    let mut upcoming = read_upcoming(&labels_path)?;
    assert_eq!(upcoming[BOSS_ID].label, "Boss prep 0.2.1");
    assert_eq!(upcoming[PLAIN_ID].collection, "Act 1");
    assert!(upcoming[DELETED_ID].deleted);

    let mut attempt_extra = BTreeMap::new();
    attempt_extra.insert("outcome".into(), json!({"floors_gained": 3, "won": true}));
    let attempt = UpcomingAttempt {
        started: "2026-12-24 18:00:00 UTC".into(),
        visits: vec![PLAIN_ID.to_owned(), ARCHIVED_ID.to_owned()],
        extra: attempt_extra,
    };
    let boss_tag = upcoming.entry(BOSS_ID.to_owned()).or_default();
    boss_tag.practice = true;
    boss_tag.attempts.push(attempt.clone());
    boss_tag
        .extra
        .insert("future_nested".into(), nested.clone());

    let plain_tag = upcoming.entry(PLAIN_ID.to_owned()).or_default();
    plain_tag.practice = true;
    plain_tag
        .extra
        .insert("future_nested".into(), json!({"solo": [true, null]}));

    let other_tag = upcoming.entry(OTHER_ID.to_owned()).or_default();
    other_tag.practice = true;
    other_tag
        .extra
        .insert("future_nested".into(), json!({"untouched": 42}));
    write_upcoming(&labels_path, &upcoming)?;

    // 3. Roll back to actual 0.2.1 Store and edit both unrelated and same entries,
    // including removing the last known 0.2.1 fields from entries carrying upcoming metadata.
    let mut rolled_back = Store::open(dir.0.clone(), None)?;
    assert!(rolled_back.warnings.is_empty());
    assert_eq!(rolled_back.book.points.len(), 4);
    rolled_back.edit(&[OTHER_ID.to_owned()], Some("Orb line edited"), None, false)?;
    rolled_back.edit(&[BOSS_ID.to_owned()], Some(""), Some(false), false)?;
    rolled_back.organize(&[BOSS_ID.to_owned()], Some(""), Some(false))?;
    rolled_back.organize(&[PLAIN_ID.to_owned()], Some(""), Some(false))?;
    drop(rolled_back);

    // Ensure no extra persistent backup files were created alongside labels.json.
    let mut top_level: Vec<_> = fs::read_dir(&dir.0)?
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    top_level.sort();
    assert_eq!(top_level, ["Checkpoints", "labels.json", "session.lock"]);

    // 4. Return to upcoming schema and confirm all practice, attempts, nested data & tombstones survived.
    let returned = read_upcoming(&labels_path)?;
    assert_eq!(returned[BOSS_ID].label, "");
    assert!(!returned[BOSS_ID].cleared);
    assert_eq!(returned[BOSS_ID].collection, "");
    assert!(!returned[BOSS_ID].bookmarked);
    assert!(returned[BOSS_ID].practice);
    assert_eq!(returned[BOSS_ID].attempts, [attempt]);
    assert_eq!(returned[BOSS_ID].extra["future_nested"], nested);

    assert!(returned[PLAIN_ID].practice);
    assert_eq!(returned[PLAIN_ID].collection, "");
    assert_eq!(
        returned[PLAIN_ID].extra["future_nested"],
        json!({"solo": [true, null]})
    );

    assert_eq!(returned[OTHER_ID].label, "Orb line edited");
    assert!(returned[OTHER_ID].bookmarked);
    assert!(returned[OTHER_ID].practice);
    assert_eq!(
        returned[OTHER_ID].extra["future_nested"],
        json!({"untouched": 42})
    );
    assert!(returned[DELETED_ID].deleted);
    Ok(())
}

#[test]
fn malformed_known_metadata_stays_read_only_on_fixture() -> Result<()> {
    let dir = copy_v020_fixture("malformed")?;
    let labels_path = dir.0.join("labels.json");
    let bad = serde_json::to_vec_pretty(&json!({
        BOSS_ID: {
            "label": "Boss prep",
            "cleared": "not-a-bool",
            "practice": true
        }
    }))?;
    fs::write(&labels_path, &bad)?;

    let mut store = Store::open(dir.0.clone(), None)?;
    assert_eq!(store.warnings.len(), 1);
    assert!(
        store
            .edit(&[BOSS_ID.to_owned()], Some("Retry"), None, false)
            .is_err()
    );
    assert!(
        store
            .organize(&[BOSS_ID.to_owned()], Some("Act 2"), Some(true))
            .is_err()
    );
    assert_eq!(fs::read(&labels_path)?, bad);
    Ok(())
}
