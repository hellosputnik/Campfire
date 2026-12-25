use super::*;

#[derive(Clone)]
pub enum Source {
    Checkpoint(String),
    Copy(CopyInfo),
}

#[derive(Clone)]
pub struct CopyInfo {
    path: PathBuf,
    name: String,
    digest: String,
    pub when: String,
    pub verified: bool,
}
impl CopyInfo {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Clone)]
pub struct Plan {
    source: Source,
    point: Point,
    dir: PathBuf,
    expected: [Option<String>; 2],
    pub current: String,
}
impl Plan {
    pub fn point(&self) -> &Point {
        &self.point
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn has_backup(&self) -> bool {
        self.expected[0].is_some()
    }
    pub fn recovery_path(&self) -> Option<&Path> {
        match &self.source {
            Source::Copy(info) => Some(info.path()),
            _ => None,
        }
    }
}

fn stamp(time: SystemTime) -> String {
    time::OffsetDateTime::from(time)
        .format(time::macros::format_description!(
            "[year]-[month]-[day] [hour]:[minute]:[second] UTC"
        ))
        .unwrap_or_default()
}
pub fn now() -> String {
    stamp(SystemTime::now())
}

impl Store {
    pub fn copies(&self, warnings: &mut Vec<String>) -> Result<Vec<CopyInfo>> {
        let dir = self.root.join("Before restore");
        if !dir.try_exists()? {
            return Ok(vec![]);
        }
        ensure!(
            fs::symlink_metadata(&dir)?.is_dir(),
            "Invalid recovery directory"
        );
        let mut copies = vec![];
        for entry in fs::read_dir(&dir)? {
            let result = (|| -> Result<()> {
                let entry = entry?;
                if !entry.file_type()?.is_dir() {
                    return Ok(());
                }
                let folder = entry.path();
                let manifest = folder.join("restore-completed.json");
                let record: Option<Value> = if manifest.try_exists()? {
                    Some(serde_json::from_slice(
                        &prior(&manifest)?.context("Missing restore record")?,
                    )?)
                } else {
                    None
                };
                for file in fs::read_dir(&folder)? {
                    let file = file?;
                    let filename = file.file_name().to_string_lossy().into_owned();
                    let name = filename.strip_suffix(".backUp").unwrap_or(&filename);
                    if !valid(name) || !file.file_type()?.is_file() {
                        continue;
                    }
                    let path = file.path();
                    let digest = hash(&fs::read(&path)?);
                    if let Some(record) = &record {
                        let key = if filename == name {
                            "prior_primary_sha256"
                        } else {
                            "prior_backup_sha256"
                        };
                        if record["name"] != name || record[key] != digest {
                            warnings.push(format!(
                                "Recovery copy failed verification: {}",
                                path.display()
                            ));
                            continue;
                        }
                    }
                    copies.push(CopyInfo {
                        path,
                        name: name.into(),
                        digest,
                        when: stamp(file.metadata()?.modified()?),
                        verified: record.is_some(),
                    });
                }
                Ok(())
            })();
            if let Err(e) = result {
                warnings.push(format!("Skipped a recovery folder: {e:#}"));
            }
        }
        copies.sort_by(|a, b| b.when.cmp(&a.when).then(a.path.cmp(&b.path)));
        Ok(copies)
    }

    fn source_bytes(&self, source: &Source) -> Result<(String, Vec<u8>)> {
        match source {
            Source::Checkpoint(id) => {
                let p = self
                    .book
                    .points
                    .iter()
                    .find(|p| p.id == *id)
                    .context("Unknown checkpoint")?;
                let data = fs::read(self.root.join("Checkpoints").join(format!("{}.save", p.id)))?;
                p.verify(&data)?;
                Ok((p.name.clone(), data))
            }
            Source::Copy(info) => {
                let folder = info.path.parent().context("Missing recovery folder")?;
                let base = self.root.join("Before restore");
                ensure!(
                    folder.parent() == Some(base.as_path())
                        && fs::symlink_metadata(&base)?.is_dir()
                        && fs::symlink_metadata(folder)?.is_dir(),
                    "Invalid recovery folder"
                );
                let data = prior(&info.path)?.context("Recovery copy is missing")?;
                ensure!(
                    hash(&data) == info.digest,
                    "Recovery copy changed. Reopen recovery."
                );
                Ok((info.name.clone(), data))
            }
        }
    }
    pub fn preview(&self, source: Source) -> Result<Plan> {
        self.preview_with(source, |bytes| self.decode(bytes))
    }
    fn preview_with(
        &self,
        source: Source,
        decode: impl Fn(&[u8]) -> Result<Value>,
    ) -> Result<Plan> {
        self.writable()?;
        check_recovery(&self.root)?;
        let (name, data) = self.source_bytes(&source)?;
        let state = decode(&data)?;
        let digest = hash(&data);
        let mut point = Point {
            id: format!("{name}-{digest}"),
            name,
            date: 0.,
            digest,
            state,
        };
        point.verify(&data)?;
        if let Source::Checkpoint(id) = &source {
            let p = self
                .book
                .points
                .iter()
                .find(|p| p.id == *id)
                .context("Unknown checkpoint")?;
            ensure!(
                point.state["seed"] == p.state["seed"]
                    && point.state["floor_num"] == p.state["floor_num"],
                "Checkpoint metadata mismatch"
            );
            point.date = p.date;
        }
        let dir = self.game_dir()?.join("saves");
        let main = prior(&dir.join(&point.name))?;
        let backup = prior(&dir.join(format!("{}.backUp", point.name)))?;
        let current = match main.as_deref() {
            None => "No current autosave".into(),
            Some(bytes) => match decode(bytes) {
                Ok(v) => format!(
                    "Floor {} · {}/{} HP",
                    v["floor_num"], v["current_health"], v["max_health"]
                ),
                Err(_) => "Current autosave could not be decoded".into(),
            },
        };
        Ok(Plan {
            source,
            point,
            dir,
            expected: [backup.as_deref().map(hash), main.as_deref().map(hash)],
            current,
        })
    }
    pub fn confirm(&mut self, plan: &Plan) -> Result<()> {
        self.load_and_record(plan, closed)
    }
    fn load_and_record(&mut self, plan: &Plan, check: impl Fn() -> Result<()>) -> Result<()> {
        self.confirm_with(plan, check)?;
        // A successful load is evidence of the starting point only. The player
        // explicitly links visits; timestamps and repeated seeds cannot prove them.
        if let Source::Checkpoint(id) = &plan.source {
            let mut tags = self.book.tags.clone();
            tags.entry(id.clone()).or_default().attempts.push(Attempt {
                started: now(),
                visits: vec![],
                ..Attempt::default()
            });
            self.save_tags(tags)
                .context("Saves loaded successfully, but the replay could not be recorded")?;
        }
        Ok(())
    }
    fn confirm_with(&self, plan: &Plan, check: impl Fn() -> Result<()>) -> Result<()> {
        self.writable()?;
        check_recovery(&self.root)?;
        ensure!(
            self.game_dir()?.join("saves") == plan.dir,
            "Installation changed. Preview again."
        );
        let (name, bytes) = self.source_bytes(&plan.source)?;
        plan.point.verify(&bytes)?;
        replace_checked(
            &plan.dir,
            &self.root.join("Before restore").join(nonce()),
            &name,
            &bytes,
            Some(&plan.expected),
            check,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn record_only_successful_loads_and_explicit_visits() -> Result<()> {
        let temp = crate::tests::temp();
        let root = &temp.0;
        fs::create_dir(root.join("saves"))?;
        let mut store = Store::open(root.clone(), root.clone())?;
        let point = |b: &[u8]| Point {
            name: "WATCHER.autosave".into(),
            id: format!("WATCHER.autosave-{}", hash(b)),
            date: 1.,
            digest: hash(b),
            state: serde_json::json!({"seed":3,"floor_num":8,"cards":[]}),
        };
        let a = point(b"root");
        let b = point(b"visit");
        store.persist(&a, b"root")?;
        store.persist(&b, b"visit")?;
        store.book.points.extend([a.clone(), b.clone()]);
        let plan = store.preview_with(Source::Checkpoint(a.id.clone()), |_| Ok(a.state.clone()))?;
        assert!(
            store
                .load_and_record(&plan, || bail!("Game running"))
                .is_err()
        );
        assert!(store.book.attempts(&a).is_empty());
        store.load_and_record(&plan, || Ok(()))?;
        assert!(store.book.attempts(&a)[0].visits.is_empty());
        store.book.points[1].state["seed"] = Value::from(4);
        assert!(store.link_visit(&a.id, 0, &b.id, true).is_err());
        store.book.points[1] = b.clone();
        store.link_visit(&a.id, 0, &b.id, true)?;
        assert!(store.link_visit(&a.id, 0, &b.id, true).is_err());
        drop(store);
        let mut store = Store::open(root.clone(), None)?;
        assert_eq!(
            store.book.attempts(&a)[0].visits,
            std::slice::from_ref(&b.id)
        );
        store.edit(std::slice::from_ref(&b.id), None, Some(true), false)?;
        store.delete_archived(&[b.id])?;
        assert!(store.book.attempts(&a)[0].visits.is_empty());
        Ok(())
    }
    #[test]
    fn failed_restores_and_recovery_copies_skip_replays_and_links_validate_settings() -> Result<()>
    {
        let temp = crate::tests::temp();
        let root = &temp.0;
        let saves = root.join("saves");
        fs::create_dir(&saves)?;
        fs::write(saves.join("WATCHER.autosave"), b"initial-live")?;
        let mut store = Store::open(root.clone(), root.clone())?;
        let make = |name: &str, raw: &[u8], seed: i64, asc: i64, daily: i64, floor: i64| Point {
            name: name.into(),
            id: format!("{name}-{}", hash(raw)),
            date: floor as f64,
            digest: hash(raw),
            state: serde_json::json!({
                "seed": seed,
                "ascension_level": asc,
                "daily_date": daily,
                "floor_num": floor,
                "cards": []
            }),
        };
        let start = make("WATCHER.autosave", b"start", 99, 10, 0, 5);
        let archived_visit = make("WATCHER.autosave", b"visit-arch", 99, 10, 0, 9);
        let other_col_visit = make("WATCHER.autosave", b"visit-col", 99, 10, 0, 12);
        let diff_profile = make("1_WATCHER.autosave", b"diff-prof", 99, 10, 0, 9);
        let diff_asc = make("WATCHER.autosave", b"diff-asc", 99, 11, 0, 9);
        let diff_daily = make("WATCHER.autosave", b"diff-daily", 99, 10, 20261224, 9);
        for (p, raw) in [
            (&start, b"start".as_slice()),
            (&archived_visit, b"visit-arch".as_slice()),
            (&other_col_visit, b"visit-col".as_slice()),
            (&diff_profile, b"diff-prof".as_slice()),
            (&diff_asc, b"diff-asc".as_slice()),
            (&diff_daily, b"diff-daily".as_slice()),
        ] {
            store.persist(p, raw)?;
            store.book.points.push(p.clone());
        }
        store.edit(
            std::slice::from_ref(&archived_visit.id),
            None,
            Some(true),
            false,
        )?;
        store.organize(
            std::slice::from_ref(&other_col_visit.id),
            Some("Branch B"),
            None,
        )?;
        // Failed restore when destination changes after preview records no replay start.
        let plan = store.preview_with(Source::Checkpoint(start.id.clone()), |_| {
            Ok(start.state.clone())
        })?;
        fs::write(saves.join("WATCHER.autosave"), b"changed-externally")?;
        assert!(store.load_and_record(&plan, || Ok(())).is_err());
        assert!(store.book.attempts(&start).is_empty());
        // Failed restore due to unresolved recovery marker records no replay start.
        let plan = store.preview_with(Source::Checkpoint(start.id.clone()), |_| {
            Ok(start.state.clone())
        })?;
        let pending_dir = root.join("Before restore/unfinished");
        fs::create_dir_all(&pending_dir)?;
        let marker = pending_dir.join(PENDING);
        fs::write(&marker, b"{}")?;
        assert!(store.load_and_record(&plan, || Ok(())).is_err());
        assert!(store.book.attempts(&start).is_empty());
        fs::remove_dir_all(&pending_dir)?;
        // Two successful checkpoint restores create two replay attempts.
        for _ in 0..2 {
            let plan = store.preview_with(Source::Checkpoint(start.id.clone()), |_| {
                Ok(start.state.clone())
            })?;
            store.load_and_record(&plan, || Ok(()))?;
        }
        assert_eq!(store.book.attempts(&start).len(), 2);
        // Loading a recovery copy succeeds without adding a replay start.
        let mut warnings = vec![];
        let copy = store.copies(&mut warnings)?.pop().unwrap();
        assert!(copy.verified);
        let copy_plan = store.preview_with(Source::Copy(copy), |_| Ok(start.state.clone()))?;
        store.load_and_record(&copy_plan, || Ok(()))?;
        assert_eq!(store.book.attempts(&start).len(), 2);
        // Reject self-link, mismatched profile/ascension/daily_date, and invalid attempt index.
        for bad in [&start.id, &diff_profile.id, &diff_asc.id, &diff_daily.id] {
            assert!(store.link_visit(&start.id, 0, bad, true).is_err());
        }
        assert!(
            store
                .link_visit(&start.id, 2, &archived_visit.id, true)
                .is_err()
        );
        // Allow linking archived captures and other collections with matching settings in order,
        // and allow linking a repeated capture across multiple attempts.
        store.link_visit(&start.id, 0, &archived_visit.id, true)?;
        store.link_visit(&start.id, 0, &other_col_visit.id, true)?;
        store.link_visit(&start.id, 1, &archived_visit.id, true)?;
        assert_eq!(
            store.book.attempts(&start)[0].visits,
            [archived_visit.id.clone(), other_col_visit.id.clone()]
        );
        // Unlinking leaves the checkpoint and its collection intact.
        store.link_visit(&start.id, 0, &other_col_visit.id, false)?;
        assert_eq!(
            store.book.attempts(&start)[0].visits,
            std::slice::from_ref(&archived_visit.id)
        );
        assert_eq!(store.book.collection(&other_col_visit), "Branch B");
        drop(store);
        let mut store = Store::open(root.clone(), None)?;
        assert_eq!(store.book.attempts(&start).len(), 2);
        assert_eq!(
            store.book.attempts(&start)[0].visits,
            std::slice::from_ref(&archived_visit.id)
        );
        assert_eq!(
            store.book.attempts(&start)[1].visits,
            std::slice::from_ref(&archived_visit.id)
        );
        // Deleting a starting checkpoint removes its replay history while keeping visits intact.
        store.edit(std::slice::from_ref(&start.id), None, Some(true), false)?;
        store.delete_archived(std::slice::from_ref(&start.id))?;
        assert!(store.book.attempts(&start).is_empty());
        assert!(store.book.points.iter().any(|p| p.id == archived_visit.id));
        Ok(())
    }
    #[test]
    fn load_and_record_preserves_unknown_tag_and_attempt_metadata() -> Result<()> {
        let temp = crate::tests::temp();
        let root = &temp.0;
        fs::create_dir(root.join("saves"))?;
        let point = Point {
            name: "WATCHER.autosave".into(),
            id: format!("WATCHER.autosave-{}", hash(b"replay-meta")),
            date: 1.,
            digest: hash(b"replay-meta"),
            state: serde_json::json!({"seed":3,"floor_num":8,"cards":[]}),
        };
        let store = Store::open(root.clone(), root.clone())?;
        store.persist(&point, b"replay-meta")?;
        drop(store);

        let labels_path = root.join("labels.json");
        fs::write(
            &labels_path,
            serde_json::to_vec_pretty(&serde_json::json!({
                (point.id.clone()): {
                    "label": "Start",
                    "cleared": false,
                    "attempts": [{
                        "started": "2026-12-24 10:00:00 UTC",
                        "visits": [],
                        "future_attempt": {"result": "win"}
                    }],
                    "future_tag": {"nested": [1, true, null]}
                }
            }))?,
        )?;
        let mut store = Store::open(root.clone(), root.clone())?;
        let plan = store.preview_with(Source::Checkpoint(point.id.clone()), |_| {
            Ok(point.state.clone())
        })?;
        store.load_and_record(&plan, || Ok(()))?;
        let json: Value = serde_json::from_slice(&fs::read(&labels_path)?)?;
        assert_eq!(json[&point.id]["attempts"].as_array().unwrap().len(), 2);
        assert_eq!(
            json[&point.id]["attempts"][0]["future_attempt"],
            serde_json::json!({"result": "win"})
        );
        assert_eq!(
            json[&point.id]["future_tag"],
            serde_json::json!({"nested": [1, true, null]})
        );
        Ok(())
    }
    #[test]
    fn preview_rechecks_both_targets_and_recovers_verified_copy() -> Result<()> {
        let temp = crate::tests::temp();
        let root = &temp.0;
        let dir = root.join("saves");
        fs::create_dir(&dir)?;
        let name = "DEFECT.autosave";
        let main = dir.join(name);
        let backup = dir.join(format!("{name}.backUp"));
        fs::write(&main, b"original")?;
        replace(
            &dir,
            &root.join("Before restore/first"),
            name,
            b"new",
            || Ok(()),
        )?;
        let store = Store::open(root.clone(), root.clone())?;
        let mut warnings = vec![];
        let copy = store.copies(&mut warnings)?.pop().unwrap();
        assert!(copy.verified);
        let preview = || {
            store.preview_with(Source::Copy(copy.clone()), |_| {
                Ok(serde_json::json!({"seed":3,"floor_num":8,"cards":[]}))
            })
        };
        for path in [&main, &backup] {
            let plan = preview()?;
            fs::write(path, b"external")?;
            assert!(store.confirm_with(&plan, || Ok(())).is_err());
            assert_eq!(fs::read(path)?, b"external");
            fs::write(path, b"new")?;
        }
        store.confirm_with(&preview()?, || Ok(()))?;
        assert_eq!(fs::read(main)?, b"original");
        assert_eq!(fs::read(backup)?, b"original");
        let plan = preview()?;
        fs::write(copy.path(), b"changed")?;
        assert!(store.confirm_with(&plan, || Ok(())).is_err());
        assert_eq!(store.copies(&mut warnings)?.len(), 2);
        assert_eq!(warnings.len(), 1);
        Ok(())
    }
}
