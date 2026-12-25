use anyhow::Result;
use campfire_core::{Store, share::Format};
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

/// Compatible reader/writer matching the Campfire 0.2.1 labels.json schema.
#[derive(Default, Clone, Serialize, Deserialize)]
struct Patch021Tag {
    #[serde(default)]
    label: String,
    #[serde(default)]
    cleared: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    collection: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    bookmarked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Patch021Tag {
    fn is_default(&self) -> bool {
        self.label.is_empty()
            && !self.cleared
            && self.collection.is_empty()
            && !self.bookmarked
            && !self.deleted
            && self.extra.is_empty()
    }
}

fn read_021(path: &Path) -> Result<BTreeMap<String, Patch021Tag>> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn write_021(path: &Path, tags: &BTreeMap<String, Patch021Tag>) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(tags)?)?;
    Ok(())
}

#[test]
fn upgrade_v020_to_021_to_upcoming_and_rollback_to_021_to_upcoming() -> Result<()> {
    let dir = copy_v020_fixture("upgrade-rollback")?;
    let labels_path = dir.0.join("labels.json");
    let stray = dir.0.join("Checkpoints").join(format!("{DELETED_ID}.save"));
    assert!(stray.is_file());

    // 1. Upgrade synthetic v0.2.0 archive through compatible 0.2.1 reader/writer.
    let mut tags_021 = read_021(&labels_path)?;
    assert_eq!(tags_021[BOSS_ID].label, "Boss prep");
    assert!(tags_021[BOSS_ID].bookmarked);
    assert_eq!(tags_021[BOSS_ID].collection, "Act 1");
    assert!(tags_021[ARCHIVED_ID].cleared);
    assert!(tags_021[DELETED_ID].deleted);
    tags_021.entry(BOSS_ID.to_owned()).or_default().label = "Boss prep 0.2.1".into();
    tags_021.entry(PLAIN_ID.to_owned()).or_default().collection = "Act 1".into();
    write_021(&labels_path, &tags_021)?;

    // 2. Upgrade 0.2.1 archive into actual upcoming Store.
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
    let plain = store
        .book
        .points
        .iter()
        .find(|p| p.id == PLAIN_ID)
        .unwrap()
        .clone();
    let other = store
        .book
        .points
        .iter()
        .find(|p| p.id == OTHER_ID)
        .unwrap()
        .clone();
    assert_eq!(store.book.tag(&boss).label, "Boss prep 0.2.1");
    assert_eq!(store.book.collection(&plain), "Act 1");
    store.practice(BOSS_ID, true)?;
    store.practice(PLAIN_ID, true)?;
    store.practice(OTHER_ID, true)?;
    drop(store);

    // Add replay history and nested future metadata, then exercise Store::link_visit & private export.
    let nested = json!({
        "version": 4,
        "flags": {"beta": true, "archived_meta": false},
        "scores": [1, 2.5, null, {"deep": ["a", "b"]}],
        "empty": {}
    });
    let attempt_meta = json!({"floors_gained": 3, "won": true});
    let mut raw: Value = serde_json::from_slice(&fs::read(&labels_path)?)?;
    raw[BOSS_ID]["attempts"] = json!([{
        "started": "2026-12-24 18:00:00 UTC",
        "visits": [PLAIN_ID],
        "outcome": attempt_meta
    }]);
    raw[BOSS_ID]["future_nested"] = nested.clone();
    raw[PLAIN_ID]["future_nested"] = json!({"solo": [true, null]});
    raw[OTHER_ID]["future_nested"] = json!({"untouched": 42});
    fs::write(&labels_path, serde_json::to_vec_pretty(&raw)?)?;

    let mut store = Store::open(dir.0.clone(), None)?;
    assert!(store.warnings.is_empty());
    store.link_visit(BOSS_ID, 0, ARCHIVED_ID, true)?;
    let export_parent = temp_dir("export-parent")?;
    let exported = store.export(
        &export_parent.0,
        &[
            ARCHIVED_ID.to_owned(),
            BOSS_ID.to_owned(),
            PLAIN_ID.to_owned(),
        ],
        Format::Archive,
    )?;
    let exported_json: Value = serde_json::from_slice(&fs::read(exported.join("labels.json"))?)?;
    assert_eq!(exported_json[BOSS_ID]["future_nested"], nested);
    assert_eq!(
        exported_json[BOSS_ID]["attempts"][0]["outcome"],
        attempt_meta
    );
    drop(store);

    // 3. Roll back to compatible 0.2.1 reader/writer: edit unrelated entry and remove the last
    // known 0.2.1 fields from entries carrying practice, attempts and nested future metadata.
    let mut rollback_tags = read_021(&labels_path)?;
    rollback_tags.entry(OTHER_ID.to_owned()).or_default().label = "Orb line edited in 0.2.1".into();

    let boss_021 = rollback_tags.entry(BOSS_ID.to_owned()).or_default();
    boss_021.label.clear();
    boss_021.cleared = false;
    boss_021.collection.clear();
    boss_021.bookmarked = false;
    assert!(!boss_021.is_default());

    let plain_021 = rollback_tags.entry(PLAIN_ID.to_owned()).or_default();
    plain_021.collection.clear();
    plain_021.bookmarked = false;
    assert!(!plain_021.is_default());

    write_021(&labels_path, &rollback_tags)?;

    // 4. Return to actual upcoming Store and verify all upcoming & future metadata survived.
    let mut returned = Store::open(dir.0.clone(), None)?;
    assert!(returned.warnings.is_empty());
    assert_eq!(returned.book.points.len(), 4);
    let boss_tag = returned.book.tag(&boss);
    assert!(boss_tag.label.is_empty() && !boss_tag.cleared && !boss_tag.bookmarked);
    assert!(boss_tag.collection.is_empty() && boss_tag.practice);
    assert_eq!(returned.book.attempts(&boss).len(), 1);
    assert_eq!(
        returned.book.attempts(&boss)[0].visits,
        [PLAIN_ID.to_owned(), ARCHIVED_ID.to_owned()]
    );
    assert!(returned.book.tag(&plain).practice);
    assert_eq!(returned.book.tag(&other).label, "Orb line edited in 0.2.1");
    assert!(returned.book.tag(&other).bookmarked && returned.book.tag(&other).practice);

    // Removing the last known upcoming field on plain must still keep its nested future metadata.
    assert!(returned.book.is_bookmarked(&plain));
    returned.organize(&[PLAIN_ID.into()], None, Some(false))?;
    assert!(!returned.book.is_bookmarked(&plain));
    returned.link_visit(BOSS_ID, 0, ARCHIVED_ID, false)?;
    drop(returned);

    let final_json: Value = serde_json::from_slice(&fs::read(&labels_path)?)?;
    assert_eq!(final_json[BOSS_ID]["practice"], true);
    assert_eq!(
        final_json[BOSS_ID]["attempts"][0]["visits"],
        json!([PLAIN_ID])
    );
    assert_eq!(final_json[BOSS_ID]["attempts"][0]["outcome"], attempt_meta);
    assert_eq!(final_json[BOSS_ID]["future_nested"], nested);
    assert!(final_json[PLAIN_ID].get("practice").is_none());
    assert_eq!(
        final_json[PLAIN_ID]["future_nested"],
        json!({"solo": [true, null]})
    );
    assert_eq!(
        final_json[OTHER_ID]["future_nested"],
        json!({"untouched": 42})
    );
    assert_eq!(final_json[DELETED_ID]["deleted"], true);

    // Ensure no extra persistent metadata backup files were created.
    let mut top_level: Vec<_> = fs::read_dir(&dir.0)?
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    top_level.sort();
    assert_eq!(top_level, ["Checkpoints", "labels.json", "session.lock"]);
    Ok(())
}

#[test]
fn malformed_known_metadata_stays_read_only_across_schemas() -> Result<()> {
    let dir = copy_v020_fixture("malformed")?;
    let labels_path = dir.0.join("labels.json");
    for bad in [
        serde_json::to_vec_pretty(&json!({
            BOSS_ID: {
                "label": "Boss prep",
                "cleared": "not-a-bool",
                "practice": true
            }
        }))?,
        serde_json::to_vec_pretty(&json!({
            BOSS_ID: {
                "label": "Boss prep",
                "cleared": false,
                "practice": "not-a-bool"
            }
        }))?,
        serde_json::to_vec_pretty(&json!({
            BOSS_ID: {
                "label": "Boss prep",
                "cleared": false,
                "attempts": [{"started": 123, "visits": []}]
            }
        }))?,
    ] {
        fs::write(&labels_path, &bad)?;
        let mut store = Store::open(dir.0.clone(), None)?;
        assert_eq!(store.warnings.len(), 1);
        assert!(
            store
                .edit(&[BOSS_ID.to_owned()], Some("Retry"), None, false)
                .is_err()
        );
        assert!(store.practice(BOSS_ID, true).is_err());
        assert_eq!(fs::read(&labels_path)?, bad);
    }
    Ok(())
}
