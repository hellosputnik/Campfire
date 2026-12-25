use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub enum Format {
    Summary,
    Archive,
}

// Shared output is an allowlist of game terms and numbers. Never interpolate a
// raw save field: even a room, item name or filename can contain private text.
fn room(point: &Point) -> &'static str {
    match point.state["current_room"]
        .as_str()
        .and_then(|v| v.rsplit('.').next())
    {
        Some("MonsterRoom") => "Combat",
        Some("MonsterRoomElite") => "Elite",
        Some("MonsterRoomBoss") => "Boss",
        Some("RestRoom") => "Campfire",
        Some("ShopRoom") => "Shop",
        Some("EventRoom") => "Event",
        Some("TreasureRoom") => "Treasure",
        Some("TreasureRoomBoss") => "Boss treasure",
        Some("NeowRoom") => "Neow",
        Some("TrueVictoryRoom") => "Victory room",
        _ => "Unknown",
    }
}

fn display(value: Option<i64>) -> String {
    value.map_or_else(|| "—".into(), |n| n.to_string())
}

pub fn summary(points: &[&Point]) -> String {
    let Some(first) = points.first() else {
        return String::new();
    };
    let last = points.last().unwrap();
    let hero = match first
        .name
        .strip_suffix(".autosave")
        .unwrap_or("")
        .rsplit('_')
        .next()
    {
        Some("IRONCLAD") => "Ironclad",
        Some("SILENT") => "Silent",
        Some("DEFECT") => "Defect",
        Some("WATCHER") => "Watcher",
        _ => "Unknown",
    };
    let floors: BTreeSet<_> = points
        .iter()
        .filter_map(|p| p.state["floor_num"].as_i64())
        .collect();
    let range = |key: &str| {
        format!(
            "{} → {}",
            display(first.state[key].as_i64()),
            display(last.state[key].as_i64())
        )
    };
    let counts = |key: &str| {
        let count = |p: &Point| display(p.state[key].as_array().map(|a| a.len() as i64));
        format!("{} → {}", count(first), count(last))
    };
    let mut largest = None;
    for pair in points.windows(2) {
        if let (Some(x), Some(y)) = (
            pair[0].state["current_health"].as_i64(),
            pair[1].state["current_health"].as_i64(),
        ) && x > y
        {
            let loss = i128::from(x) - i128::from(y);
            if largest.is_none_or(|(n, _)| loss > n) {
                largest = Some((loss, pair[1].state["floor_num"].as_i64()));
            }
        }
    }
    let mut text = format!(
        "Campfire · {hero} · Ascension {}\n{} captures across {} observed floors, including archived captures.\n\nFirst → last capture\nFloor {} · HP {} · Gold {}\nCards {} · Relics {}",
        display(first.state["ascension_level"].as_i64()),
        points.len(),
        floors.len(),
        range("floor_num"),
        range("current_health"),
        range("gold"),
        counts("cards"),
        counts("relics")
    );
    if let Some((loss, floor)) = largest {
        text.push_str(&format!(
            "\nLargest HP drop between captures: {loss}, ending on floor {}.",
            display(floor)
        ));
    }
    let route = points
        .iter()
        .map(|p| format!("{} {}", display(p.state["floor_num"].as_i64()), room(p)))
        .collect::<Vec<_>>()
        .join(" → ");
    text.push_str(&format!(
        "\n\nCapture order (may include gaps and replays)\n{route}\n"
    ));
    text
}

fn csv(points: &[&Point]) -> String {
    let mut text = String::from("capture,floor,room,hp,max_hp,gold,cards,relics\n");
    for (i, p) in points.iter().enumerate() {
        let n = |key: &str| {
            p.state[key]
                .as_i64()
                .map(|v| v.to_string())
                .unwrap_or_default()
        };
        let len = |key: &str| {
            p.state[key]
                .as_array()
                .map(|v| v.len().to_string())
                .unwrap_or_default()
        };
        text.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            i + 1,
            n("floor_num"),
            room(p),
            n("current_health"),
            n("max_health"),
            n("gold"),
            len("cards"),
            len("relics")
        ));
    }
    text
}

fn create(path: PathBuf, data: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

impl Store {
    pub fn export(&self, parent: &Path, ids: &[String], format: Format) -> Result<PathBuf> {
        ensure!(
            parent.is_absolute() && fs::symlink_metadata(parent)?.is_dir(),
            "Choose a destination folder"
        );
        let index: HashMap<_, _> = self.book.points.iter().map(|p| (&p.id, p)).collect();
        let points = ids
            .iter()
            .map(|id| index.get(id).copied().context("Checkpoint unavailable"))
            .collect::<Result<Vec<_>>>()?;
        let first = points.first().context("No captures selected")?;
        let selected: HashSet<_> = ids.iter().collect();
        ensure!(
            selected.len() == ids.len()
                && points.iter().all(|p| first.same_settings(p)
                    && self.book.collection(first) == self.book.collection(p)),
            "Collection changed; reopen the timeline"
        );
        let name = match format {
            Format::Summary => "Campfire Summary",
            Format::Archive => {
                self.writable()?;
                "Campfire Private Archive"
            }
        };
        let mut i = 1;
        let dir = loop {
            let path = parent.join(if i == 1 {
                name.into()
            } else {
                format!("{name} {i}")
            });
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => i += 1,
                Err(e) => return Err(e.into()),
            }
        };
        let result = (|| -> Result<()> {
            match format {
                Format::Summary => {
                    create(dir.join("summary.txt"), summary(&points).as_bytes())?;
                    create(dir.join("timeline.csv"), csv(&points).as_bytes())?;
                }
                Format::Archive => {
                    let source = self.root.join("Checkpoints");
                    ensure!(
                        fs::symlink_metadata(&source)?.is_dir(),
                        "Invalid checkpoint directory"
                    );
                    let checkpoints = dir.join("Checkpoints");
                    fs::create_dir(&checkpoints)?;
                    let mut labels = BTreeMap::new();
                    for p in points {
                        ensure!(valid_id(&p.id), "Invalid checkpoint ID");
                        let file = format!("{}.save", p.id);
                        let bytes = prior(&source.join(&file))?.context("Missing save")?;
                        p.verify(&bytes)?;
                        create(checkpoints.join(file), &bytes)?;
                        create(
                            checkpoints.join(format!("{}.json", p.id)),
                            &serde_json::to_vec(p)?,
                        )?;
                        if let Some(tag) = self.book.tags.get(&p.id) {
                            let mut tag = tag.clone();
                            for attempt in &mut tag.attempts {
                                attempt.visits.retain(|id| selected.contains(id));
                            }
                            labels.insert(&p.id, tag);
                        }
                    }
                    create(
                        dir.join("labels.json"),
                        &serde_json::to_vec_pretty(&labels)?,
                    )?;
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&dir);
            return Err(e).context("Export failed");
        }
        Ok(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summaries_exclude_private_fields_and_private_archives_round_trip() -> Result<()> {
        let temp = crate::tests::temp();
        let mut store = Store::open(temp.0.join("archive"), None)?;
        let mut ids = vec![];
        for (i, data) in [b"secret-a", b"secret-b"].into_iter().enumerate() {
            let name = "2_DEFECT.autosave";
            let digest = hash(data);
            let p = Point {
                id: format!("{name}-{digest}"),
                name: name.into(),
                date: 100. + i as f64,
                digest,
                state: serde_json::json!({"seed":123456789,"floor_num":i+1,"current_room":"=secret","current_health":50-10*i,
                    "gold":"secret","cards":[{"id":"secret"}],"relics":["secret"]}),
            };
            store.persist(&p, data)?;
            ids.push(p.id.clone());
            store.book.points.insert(0, p);
        }
        store.organize(&ids, Some("secret"), Some(true))?;
        store.edit(&ids[..1], Some("secret note"), Some(true), false)?;
        let dir = store.export(&temp.0, &ids, Format::Summary)?;
        assert_ne!(dir, store.export(&temp.0, &ids, Format::Summary)?);
        for file in ["summary.txt", "timeline.csv"] {
            let text = fs::read_to_string(dir.join(file))?;
            for private in ["secret", "123456789", "2_DEFECT", &ids[0]] {
                assert!(!text.contains(private));
            }
        }
        assert!(
            fs::read_to_string(dir.join("summary.txt"))?
                .contains("Largest HP drop between captures: 10")
        );
        let archive = store.export(&temp.0, &ids, Format::Archive)?;
        let copy = Store::open(archive, None)?;
        assert_eq!(copy.book.points.len(), 2);
        let tag = copy.book.tag(&copy.book.points[1]);
        assert!(tag.cleared && tag.bookmarked);
        assert_eq!(tag.label, "secret note");
        fs::write(
            store
                .root
                .join("Checkpoints")
                .join(format!("{}.save", ids[0])),
            b"broken",
        )?;
        assert!(store.export(&temp.0, &ids, Format::Archive).is_err());
        assert!(!temp.0.join("Campfire Private Archive 2").exists());
        Ok(())
    }
    #[test]
    fn summary_privacy_csv_correctness_and_portable_archive_integrity() -> Result<()> {
        let temp = crate::tests::temp();
        let archive_dir = temp.0.join("secret-archive-path");
        let export_parent = temp.0.join("secret-export-path");
        fs::create_dir(&export_parent)?;
        let mut store = Store::open(archive_dir.clone(), None)?;
        let seed: i64 = -9876543210123;
        let make = |raw: &[u8], date: f64, state: Value| {
            let name = "2_THE_SILENT.autosave";
            let digest = hash(raw);
            Point {
                id: format!("{name}-{digest}"),
                name: name.into(),
                date,
                digest,
                state,
            }
        };
        let p1 = make(
            b"silent-f0",
            100.,
            serde_json::json!({
                "seed": seed, "ascension_level": 20, "floor_num": 0,
                "current_room": "com.megacrit.cardcrawl.rooms.NeowRoom",
                "current_health": 70, "max_health": 70, "gold": 99,
                "cards": [{"id": "Strike_G"}, {"id": "Neutralize"}],
                "relics": ["Ring of the Snake"]
            }),
        );
        let p2 = make(
            b"silent-f6",
            200.,
            serde_json::json!({
                "seed": seed, "ascension_level": 20, "floor_num": 6,
                "current_room": "com.megacrit.cardcrawl.rooms.MonsterRoomElite",
                "current_health": 42, "max_health": 70, "gold": 185,
                "cards": [{"id": "Strike_G"}, {"id": "Neutralize"}, {"id": "Footwork"}],
                "relics": ["Ring of the Snake", "Anchor"]
            }),
        );
        let p3 = make(
            b"silent-f16",
            300.,
            serde_json::json!({
                "seed": seed, "ascension_level": 20, "floor_num": 16,
                "current_room": "=HYPERLINK(\"http://evil\",\"secret\")",
                "current_health": 55, "max_health": 70, "gold": "not-a-number",
                "cards": [{"id": "SecretCard"}],
                "relics": ["SecretRelic"]
            }),
        );
        let outside = make(
            b"silent-other-col",
            400.,
            serde_json::json!({
                "seed": seed, "ascension_level": 20, "floor_num": 20,
                "current_room": "com.megacrit.cardcrawl.rooms.ShopRoom",
                "current_health": 50, "max_health": 70, "gold": 300,
                "cards": [], "relics": []
            }),
        );
        for (p, raw) in [
            (&p1, b"silent-f0".as_slice()),
            (&p2, b"silent-f6".as_slice()),
            (&p3, b"silent-f16".as_slice()),
            (&outside, b"silent-other-col".as_slice()),
        ] {
            store.persist(p, raw)?;
            store.book.points.push(p.clone());
        }
        store.sort();
        let group = vec![p1.id.clone(), p2.id.clone(), p3.id.clone()];
        store.organize(&group, Some("Secret Collection"), None)?;
        store.organize(std::slice::from_ref(&p1.id), None, Some(true))?;
        store.practice(&p1.id, true)?;
        store.edit(
            std::slice::from_ref(&p2.id),
            Some("Private boss note"),
            Some(true),
            false,
        )?;
        store.organize(
            std::slice::from_ref(&outside.id),
            Some("Other Branch"),
            None,
        )?;
        // Record a replay start on p1 linking both an in-group capture (p2) and an out-of-group capture.
        let mut tags = store.book.tags.clone();
        tags.entry(p1.id.clone())
            .or_default()
            .attempts
            .push(Attempt {
                started: "2026-12-24 12:00:00 UTC".into(),
                visits: vec![p2.id.clone(), outside.id.clone()],
                ..Attempt::default()
            });
        store.save_tags(tags)?;

        // Reject mixed collections, duplicate IDs, and relative paths.
        assert!(
            store
                .export(
                    &export_parent,
                    &[p1.id.clone(), outside.id.clone()],
                    Format::Summary
                )
                .is_err()
        );
        assert!(
            store
                .export(
                    &export_parent,
                    &[p1.id.clone(), p1.id.clone()],
                    Format::Summary
                )
                .is_err()
        );
        assert!(
            store
                .export(Path::new("relative"), &group, Format::Summary)
                .is_err()
        );

        let summary_dir = store.export(&export_parent, &group, Format::Summary)?;
        let summary_text = fs::read_to_string(summary_dir.join("summary.txt"))?;
        let csv_text = fs::read_to_string(summary_dir.join("timeline.csv"))?;
        assert!(summary_text.contains("Campfire · Silent · Ascension 20"));
        assert!(
            summary_text
                .contains("3 captures across 3 observed floors, including archived captures.")
        );
        assert!(summary_text.contains("Largest HP drop between captures: 28, ending on floor 6."));
        assert!(summary_text.contains("0 Neow → 6 Elite → 16 Unknown"));
        let expected_csv = concat!(
            "capture,floor,room,hp,max_hp,gold,cards,relics\n",
            "1,0,Neow,70,70,99,2,1\n",
            "2,6,Elite,42,70,185,3,2\n",
            "3,16,Unknown,55,70,,1,1\n",
        );
        assert_eq!(csv_text, expected_csv);
        let seed_code = p1.seed();
        let when_p1 = p1.when();
        for output in [&summary_text, &csv_text] {
            for private in [
                "Private boss note",
                "Secret Collection",
                "secret-archive-path",
                "secret-export-path",
                "2_THE_SILENT",
                "Profile 2",
                "-9876543210123",
                &seed_code,
                &p1.id,
                &p1.digest,
                &when_p1,
                "Strike_G",
                "SecretCard",
                "SecretRelic",
                "=HYPERLINK",
                "evil",
            ] {
                assert!(!output.contains(private), "leaked {private} in:\n{output}");
            }
        }

        // Portable private archive preserves in-group metadata/links and prunes out-of-group links.
        let portable = store.export(&export_parent, &group, Format::Archive)?;
        let reopened = Store::open(portable.clone(), None)?;
        assert!(reopened.warnings.is_empty());
        assert_eq!(reopened.book.points.len(), 3);
        let tag1 = reopened.book.tag(&p1);
        assert!(tag1.bookmarked && tag1.practice && tag1.collection == "Secret Collection");
        assert_eq!(reopened.book.attempts(&p1).len(), 1);
        assert_eq!(
            reopened.book.attempts(&p1)[0].visits,
            std::slice::from_ref(&p2.id)
        );
        let tag2 = reopened.book.tag(&p2);
        assert!(tag2.cleared && tag2.label == "Private boss note");
        drop(reopened);

        // CLI-style import from exported Checkpoints merges saves without merging labels and skips duplicates.
        let mut merged = Store::open(temp.0.join("merged"), None)?;
        assert_eq!(merged.import(&portable.join("Checkpoints"))?, 3);
        assert_eq!(merged.import(&portable.join("Checkpoints"))?, 0);
        assert!(merged.book.tag(&p1).label.is_empty() && !merged.book.tag(&p1).practice);
        assert!(merged.book.attempts(&p1).is_empty());

        // Tampering with an exported save is detected on reopen.
        fs::write(
            portable.join("Checkpoints").join(format!("{}.save", p3.id)),
            b"tampered",
        )?;
        let damaged = Store::open(portable, None)?;
        assert_eq!(damaged.book.points.len(), 2);
        assert_eq!(damaged.warnings.len(), 1);

        // Read-only source archive refuses private archive export.
        drop(store);
        fs::write(archive_dir.join("labels.json"), b"{")?;
        let readonly = Store::open(archive_dir, None)?;
        assert!(
            readonly
                .export(&export_parent, &group, Format::Archive)
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn private_archive_export_preserves_unknown_metadata() -> Result<()> {
        let temp = crate::tests::temp();
        let archive_dir = temp.0.join("src-archive");
        let export_parent = temp.0.join("exports");
        fs::create_dir(&export_parent)?;
        let digest = hash(b"export-meta");
        let point = Point {
            id: format!("WATCHER.autosave-{digest}"),
            name: "WATCHER.autosave".into(),
            date: 100.,
            digest,
            state: serde_json::json!({"seed": 7, "floor_num": 5, "cards": []}),
        };
        let store = Store::open(archive_dir.clone(), None)?;
        store.persist(&point, b"export-meta")?;
        drop(store);

        let extra_nested = serde_json::json!({"version": 4, "items": [1, null, {"ok": true}]});
        let attempt_extra = serde_json::json!({"branch": "wrath"});
        fs::write(
            archive_dir.join("labels.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                (point.id.clone()): {
                    "label": "Keep",
                    "cleared": false,
                    "practice": true,
                    "attempts": [{
                        "started": "2026-12-24 12:00:00 UTC",
                        "visits": [],
                        "future_attempt": attempt_extra
                    }],
                    "future_nested": extra_nested
                }
            }))?,
        )?;
        let store = Store::open(archive_dir, None)?;
        let exported = store.export(
            &export_parent,
            std::slice::from_ref(&point.id),
            Format::Archive,
        )?;
        let json: Value = serde_json::from_slice(&fs::read(exported.join("labels.json"))?)?;
        assert_eq!(json[&point.id]["future_nested"], extra_nested);
        assert_eq!(
            json[&point.id]["attempts"][0]["future_attempt"],
            attempt_extra
        );
        Ok(())
    }
}
