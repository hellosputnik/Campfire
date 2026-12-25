use anyhow::Result;
use campfire_core::{Point, Store};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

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
        "campfire-bench-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&path)?;
    Ok(TempDir(path))
}

fn sha256_hex(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = ring::digest::digest(&ring::digest::SHA256, data);
    let mut out = String::with_capacity(64);
    for &byte in digest.as_ref() {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

const HEROES: [&str; 4] = [
    "IRONCLAD.autosave",
    "1_THE_SILENT.autosave",
    "2_DEFECT.autosave",
    "WATCHER.autosave",
];

const ROOMS: [&str; 7] = [
    "com.megacrit.cardcrawl.rooms.MonsterRoom",
    "com.megacrit.cardcrawl.rooms.MonsterRoomElite",
    "com.megacrit.cardcrawl.rooms.RestRoom",
    "com.megacrit.cardcrawl.rooms.ShopRoom",
    "com.megacrit.cardcrawl.rooms.EventRoom",
    "com.megacrit.cardcrawl.rooms.TreasureRoom",
    "com.megacrit.cardcrawl.rooms.MonsterRoomBoss",
];

const CARDS: [&str; 24] = [
    "Strike_R",
    "Defend_R",
    "Bash",
    "Inflame",
    "Bludgeon",
    "Battle Trance",
    "Strike_G",
    "Defend_G",
    "Neutralize",
    "Footwork",
    "Acrobatics",
    "Adrenaline",
    "Strike_B",
    "Defend_B",
    "Zap",
    "Genetic Algorithm",
    "Ball Lightning",
    "All For One",
    "Strike_P",
    "Defend_P",
    "Eruption",
    "Adaptation",
    "Scrawl",
    "RitualDagger",
];

const RELICS: [&str; 16] = [
    "Burning Blood",
    "Ring of the Snake",
    "Cracked Core",
    "PureWater",
    "Anchor",
    "Lantern",
    "Ginger",
    "Bag of Preparation",
    "Akabeko",
    "Art of War",
    "Bird Faced Urn",
    "Bronze Scales",
    "Calipers",
    "Centennial Puzzle",
    "Bag of Marbles",
    "Astrolabe",
];

struct ArchiveStats {
    checkpoints: usize,
    runs: usize,
    total_bytes: u64,
    labels_bytes: u64,
}

fn generate_synthetic_archive(root: &Path, count: usize) -> Result<ArchiveStats> {
    let dir = root.join("Checkpoints");
    fs::create_dir_all(&dir)?;

    let per_run = 50usize;
    let runs = count.div_ceil(per_run);
    let mut labels = BTreeMap::<String, Value>::new();
    let mut total_bytes = 0u64;

    // ~10 KiB deterministic payload per .save to approximate typical XOR/base64 StS autosaves.
    let mut save_buf = vec![b'A'; 10 * 1024];

    for idx in 0..count {
        let run_idx = idx / per_run;
        let step = idx % per_run;
        let hero_idx = run_idx % HEROES.len();
        let name = HEROES[hero_idx];
        let seed: i64 = 100_000_000_i64 + (run_idx as i64) * 7919 - 500_000;
        let ascension: i64 = (run_idx % 21) as i64;
        let floor: i64 = (step + 1) as i64;
        let act: i64 = (floor / 17) + 1;
        let max_hp: i64 = 72 + (hero_idx as i64) * 4;
        let hp: i64 = (max_hp - ((step as i64 * 7 + run_idx as i64 * 3) % 45)).max(1);
        let gold: i64 = 99 + (step as i64) * 25 + ((run_idx as i64) % 7) * 10;

        // Deterministic unique bytes for each checkpoint save.
        let header = format!("SYNTH-SAVE-{run_idx:05}-{step:03}-{hero_idx}");
        save_buf[..header.len()].copy_from_slice(header.as_bytes());
        save_buf[header.len()] = b':';
        let last = save_buf.len() - 1;
        save_buf[last] = b'0' + (idx % 10) as u8;

        let digest = sha256_hex(&save_buf);
        let id = format!("{name}-{digest}");

        // Realistic 22..34 card deck that evolves across floors in the run.
        let hero_base = hero_idx * 6;
        let deck_len = 22 + (step % 13);
        let mut cards = Vec::with_capacity(deck_len);
        for c in 0..deck_len {
            let card_idx = if c < 4 {
                hero_base // Basic strikes
            } else if c < 8 {
                hero_base + 1 // Basic defends
            } else if c == 8 {
                hero_base + 2 // Starter signature (Bash/Neutralize/Zap/Eruption)
            } else if c == 9 && step >= 6 {
                15 // Genetic Algorithm for value: queries
            } else if c == 10 && step >= 12 {
                23 // RitualDagger
            } else {
                (hero_base + ((c + step + run_idx) % 6)) % CARDS.len()
            };
            let upgrades = if (c == 8 && step >= 3) || (c > 8 && (c + step).is_multiple_of(5)) {
                1
            } else {
                0
            };
            let misc = if card_idx == 15 {
                1 + (step as i64) * 2
            } else if card_idx == 23 {
                15 + (step as i64) * 3
            } else {
                0
            };
            cards.push(json!({
                "id": CARDS[card_idx],
                "upgrades": upgrades,
                "misc": misc
            }));
        }

        let relic_count = (4 + step / 5).min(RELICS.len() - 3);
        let mut relics = Vec::with_capacity(relic_count);
        relics.push(json!(RELICS[hero_idx]));
        for r in 1..relic_count {
            relics.push(json!(RELICS[4 + ((r + run_idx) % (RELICS.len() - 4))]));
        }

        let room = ROOMS[(step + run_idx) % ROOMS.len()];
        let post_combat = step % 2 == 1 && room.contains("MonsterRoom");
        let path_taken: Vec<&str> = (0..step.min(50))
            .map(|f| match f % 5 {
                0 => "M",
                1 => "?",
                2 => "E",
                3 => "$",
                _ => "R",
            })
            .collect();

        let state = json!({
            "seed": seed,
            "ascension_level": ascension,
            "daily_date": 0,
            "floor_num": floor,
            "act_num": act,
            "current_room": room,
            "post_combat": post_combat,
            "current_health": hp,
            "max_health": max_hp,
            "gold": gold,
            "cards": cards,
            "relics": relics,
            "potions": ["Fire Potion", "Block Potion", "Potion Slot"],
            "metric_path_taken": path_taken,
            "metric_floor_reached": floor,
            "play_time": (step + 1) * 95,
            "seed_set": false,
            "room_x": step % 7,
            "room_y": step % 15,
            "blights": []
        });

        let point = Point {
            id: id.clone(),
            name: name.into(),
            date: 788_000_000.0 + (idx as f64) * 60.0,
            digest,
            state,
        };

        let save_path = dir.join(format!("{id}.save"));
        let json_path = dir.join(format!("{id}.json"));
        let json_bytes = serde_json::to_vec(&point)?;
        fs::write(&save_path, &save_buf)?;
        fs::write(&json_path, &json_bytes)?;
        total_bytes += save_buf.len() as u64 + json_bytes.len() as u64;

        // Populate realistic labels.json entries.
        let archived = run_idx.is_multiple_of(7);
        let has_note = idx % 10 == 0;
        let collection = if run_idx.is_multiple_of(5) && step >= 25 {
            format!("Split Attempt {}", run_idx % 11)
        } else {
            String::new()
        };
        let bookmarked = idx % 20 == 3;
        let practice = idx % 20 == 7;
        let has_replay = step == 0 && run_idx.is_multiple_of(4);
        let has_extra = idx % 50 == 1;

        if archived
            || has_note
            || !collection.is_empty()
            || bookmarked
            || practice
            || has_replay
            || has_extra
        {
            let mut obj = serde_json::Map::new();
            obj.insert(
                "label".into(),
                json!(if has_note {
                    format!("Boss prep {} floor {}", run_idx, floor)
                } else {
                    String::new()
                }),
            );
            obj.insert("cleared".into(), json!(archived));
            if !collection.is_empty() {
                obj.insert("collection".into(), json!(collection));
            }
            if bookmarked {
                obj.insert("bookmarked".into(), json!(true));
            }
            if practice {
                obj.insert("practice".into(), json!(true));
            }
            if has_replay {
                obj.insert(
                    "attempts".into(),
                    json!([{
                        "started": "2026-12-24 12:00:00 UTC",
                        "visits": []
                    }]),
                );
            }
            if has_extra {
                obj.insert("future_meta".into(), json!({"schema": 2, "tag": idx}));
            }
            labels.insert(id, Value::Object(obj));
        }
    }

    // Add 2% deleted tombstones (no checkpoint files on disk).
    let deleted_count = count / 50;
    for d in 0..deleted_count {
        let digest = sha256_hex(format!("DELETED-{d}").as_bytes());
        let id = format!("WATCHER.autosave-{digest}");
        labels.insert(
            id,
            json!({
                "label": "",
                "cleared": false,
                "deleted": true
            }),
        );
    }

    let labels_bytes = serde_json::to_vec_pretty(&labels)?;
    fs::write(root.join("labels.json"), &labels_bytes)?;

    Ok(ArchiveStats {
        checkpoints: count,
        runs,
        total_bytes: total_bytes + labels_bytes.len() as u64,
        labels_bytes: labels_bytes.len() as u64,
    })
}

fn median(mut durations: Vec<Duration>) -> Duration {
    durations.sort();
    durations[durations.len() / 2]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn bench_size(count: usize) -> Result<()> {
    let dir = temp_dir(&format!("core-{count}"))?;
    let gen_start = Instant::now();
    let stats = generate_synthetic_archive(&dir.0, count)?;
    let gen_elapsed = gen_start.elapsed();

    println!(
        "\n=== CORE BENCHMARK: {} checkpoints ({} runs, {:.2} MiB total, {:.1} KiB labels.json, generated in {:.1} ms) ===",
        stats.checkpoints,
        stats.runs,
        stats.total_bytes as f64 / (1024.0 * 1024.0),
        stats.labels_bytes as f64 / 1024.0,
        ms(gen_elapsed),
    );
    println!(
        "Note: fixture files were just written, so OS page cache is warm even on the first Store::open (cold = first open in process; warm = median of 3 reopens)."
    );

    // 1. Store::open (first open vs warm median of 3 reopens)
    let t0 = Instant::now();
    let store = Store::open(dir.0.clone(), None)?;
    let open_first = t0.elapsed();
    assert!(store.warnings.is_empty(), "warnings: {:?}", store.warnings);
    assert_eq!(store.book.points.len(), count);
    drop(store);

    let mut reopen_times = Vec::with_capacity(3);
    let mut final_store = None;
    for i in 0..3 {
        let t = Instant::now();
        let s = Store::open(dir.0.clone(), None)?;
        reopen_times.push(t.elapsed());
        assert_eq!(s.book.points.len(), count);
        if i == 2 {
            final_store = Some(s);
        }
    }
    let open_warm = median(reopen_times);
    let mut store = final_store.unwrap();
    println!(
        "  Store::open:          first={:8.2} ms | warm_med(3)={:8.2} ms",
        ms(open_first),
        ms(open_warm)
    );

    // 2. Book::clone
    let mut clone_times = Vec::with_capacity(3);
    for _ in 0..3 {
        let t = Instant::now();
        let cloned = store.book.clone();
        clone_times.push(t.elapsed());
        std::hint::black_box(cloned.points.len());
    }
    println!(
        "  Book::clone:          warm_med(3)={:8.2} ms",
        ms(median(clone_times))
    );

    // 3. Book::matches across representative queries
    let queries = [
        ("empty", ""),
        ("broad:strike", "strike"),
        ("medium:lantern", "lantern"),
        ("medium:floor16", "Floor 16"),
        ("narrow:note", "boss prep 6 floor"),
        ("miss", "zzzznomatch"),
    ];
    for (label, query) in queries {
        let t0 = Instant::now();
        let hits_cold = store
            .book
            .points
            .iter()
            .filter(|p| store.book.matches(p, query, false))
            .count();
        let cold = t0.elapsed();

        let mut warm_runs = Vec::with_capacity(5);
        for _ in 0..5 {
            let t = Instant::now();
            let hits = store
                .book
                .points
                .iter()
                .filter(|p| store.book.matches(p, query, false))
                .count();
            warm_runs.push(t.elapsed());
            assert_eq!(hits, hits_cold);
        }
        println!(
            "  Book::matches({label:<14}): cold={:7.2} ms | warm_med(5)={:7.2} ms | hits={hits_cold}",
            ms(cold),
            ms(median(warm_runs)),
        );
    }

    // 4. Bulk Store::edit (archive 500 or 1000 checkpoints)
    let bulk_n = (count / 2).min(1000);
    let bulk_ids: Vec<String> = store
        .book
        .points
        .iter()
        .take(bulk_n)
        .map(|p| p.id.clone())
        .collect();
    let t_edit = Instant::now();
    let edited = store.edit(&bulk_ids, None, Some(true), true)?;
    let edit_elapsed = t_edit.elapsed();
    println!(
        "  Store::edit(bulk {bulk_n}):  elapsed={:7.2} ms | modified={edited}",
        ms(edit_elapsed),
    );

    Ok(())
}

#[test]
#[ignore = "opt-in large archive benchmark"]
fn benchmark_core_1k_and_10k() -> Result<()> {
    bench_size(1_000)?;
    bench_size(10_000)?;
    Ok(())
}
