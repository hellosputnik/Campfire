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
                    let checkpoints = dir.join("Checkpoints");
                    fs::create_dir(&checkpoints)?;
                    let mut labels = BTreeMap::new();
                    for p in points {
                        ensure!(valid_id(&p.id), "Invalid checkpoint ID");
                        let file = format!("{}.save", p.id);
                        let bytes = prior(&self.root.join("Checkpoints").join(&file))?
                            .context("Missing save")?;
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
}
