use crate::{App, AppSpec, Hero, Point, State, Store, history, names, toast, view};
use rune::{Env, TextEdit};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = env::temp_dir().join(format!(
        "campfire-desktop-bench-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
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

fn synthetic_localized_names() -> names::Names {
    let mut cards = serde_json::Map::new();
    for line in include_str!("../assets/cards.tsv").lines() {
        let id = line.split('\t').next().unwrap();
        let display = match id {
            "Strike_R" | "Strike_G" | "Strike_B" | "Strike_P" => "Strike".to_owned(),
            "Defend_R" | "Defend_G" | "Defend_B" | "Defend_P" => "Defend".to_owned(),
            "Adaptation" => "Rushdown".to_owned(),
            "RitualDagger" => "Ritual Dagger".to_owned(),
            other => other.to_owned(),
        };
        cards.insert(
            id.to_owned(),
            json!({ "NAME": display, "DESCRIPTION": "Synthetic description." }),
        );
    }
    let mut relics = serde_json::Map::new();
    for line in include_str!("../assets/relics.tsv").lines() {
        let id = line.split('\t').next().unwrap();
        let display = match id {
            "PureWater" => "Pure Water".to_owned(),
            other => other.to_owned(),
        };
        relics.insert(
            id.to_owned(),
            json!({ "NAME": display, "FLAVOR": "Synthetic.", "DESCRIPTIONS": ["Synthetic."] }),
        );
    }
    names::Names::with_text(Value::Object(cards), Value::Object(relics))
}

fn synthetic_book(count: usize) -> (TempDir, campfire_core::Book) {
    let root = TempDir(temp_dir(&format!("book-{count}")));
    let dir = root.0.join("Checkpoints");
    fs::create_dir_all(&dir).unwrap();

    let per_run = 50usize;
    let mut labels = BTreeMap::<String, Value>::new();
    let mut points = Vec::with_capacity(count);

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

        let digest = format!("{idx:064x}");
        let id = format!("{name}-{digest}");

        let hero_base = hero_idx * 6;
        let deck_len = 22 + (step % 13);
        let mut cards = Vec::with_capacity(deck_len);
        for c in 0..deck_len {
            let card_idx = if c < 4 {
                hero_base
            } else if c < 8 {
                hero_base + 1
            } else if c == 8 {
                hero_base + 2
            } else if c == 9 && step >= 6 {
                15
            } else if c == 10 && step >= 12 {
                23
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
        });

        points.push(Point {
            id: id.clone(),
            name: name.into(),
            date: 788_000_000.0 + (idx as f64) * 60.0,
            digest,
            state,
        });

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

        if archived || has_note || !collection.is_empty() || bookmarked || practice || has_replay {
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
                    json!([{ "started": "2026-12-24 12:00:00 UTC", "visits": [] }]),
                );
            }
            labels.insert(id, Value::Object(obj));
        }
    }

    // Sort newest first, matching Store::open.
    points.sort_by(|a, b| b.date.total_cmp(&a.date));
    fs::write(
        root.0.join("labels.json"),
        serde_json::to_vec(&labels).unwrap(),
    )
    .unwrap();
    let mut store = Store::open(root.0.clone(), None).unwrap();
    store.book.points = points;
    (root, store.book)
}

fn median(mut durations: Vec<Duration>) -> Duration {
    durations.sort();
    durations[durations.len() / 2]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn bench_desktop_size(count: usize, run_broad_frame: bool) {
    let (_tmp, book) = synthetic_book(count);
    let localized_names = synthetic_localized_names();

    println!("\n=== DESKTOP BENCHMARK: {count} checkpoints (localized synthetic Names) ===");

    let make_state = || {
        let mut s = State::default();
        s.set_book(book.clone());
        s.set_names(synthetic_localized_names());
        s
    };

    // Representative history() queries
    let cases: [(&str, bool, Option<Hero>, &str); 14] = [
        ("default(empty)", false, None, ""),
        ("archived(empty)", true, None, ""),
        ("broad:strike", false, None, "strike"),
        ("broad:floor1", false, None, "floor 1"),
        ("medium:lantern", false, None, "lantern"),
        ("medium:elite", false, None, "elite"),
        ("localized:rushdown", false, None, "rushdown"),
        ("narrow:note", false, None, "boss prep 6 floor"),
        ("miss", false, None, "zzzznomatch"),
        ("tag:is:bookmark", false, None, "is:bookmark"),
        ("tag:is:practice", false, None, "is:practice"),
        ("tag:is:replay", false, None, "is:replay"),
        ("hero:watcher+strike", false, Some(Hero::Watcher), "strike"),
        ("change:hp:-7", false, None, "hp:-7"),
    ];

    for (label, cleared, filter, query) in cases {
        let mut s = make_state();
        s.cleared = cleared;
        s.filter = filter;
        s.query = TextEdit::new(query);

        let t0 = Instant::now();
        let h0 = s.history();
        let cold = t0.elapsed();
        let (groups0, visible0, count0) = (h0.groups.len(), h0.visible.len(), h0.count);

        let mut warm_runs = Vec::with_capacity(5);
        for _ in 0..5 {
            let t = Instant::now();
            let h = s.history();
            warm_runs.push(t.elapsed());
            assert_eq!(h.count, count0);
            assert_eq!(h.groups.len(), groups0);
            assert_eq!(h.visible.len(), visible0);
        }
        println!(
            "  history({label:<20}): cold={:7.2} ms | warm_med(5)={:7.2} ms | groups={groups0:<4} vis={visible0:<5} count={count0}",
            ms(cold),
            ms(median(warm_runs)),
        );
    }

    // Change queries (these diff adjacent checkpoints in the same run)
    let change_cases = [
        ("change:gold:+25", "gold:+25"),
        ("change:gained:strike", "gained:strike"),
        ("change:gained:lantern", "gained:lantern"),
        ("change:lost:strike", "lost:strike"),
        ("change:upgraded:bash", "upgraded:bash"),
        ("change:value:genetic", "value:genetic"),
    ];
    for (label, query) in change_cases {
        let mut s = make_state();
        s.query = TextEdit::new(query);

        let t0 = Instant::now();
        let h0 = s.history();
        let cold = t0.elapsed();
        let (groups0, visible0, count0) = (h0.groups.len(), h0.visible.len(), h0.count);

        let mut warm_runs = Vec::with_capacity(3);
        for _ in 0..3 {
            let t = Instant::now();
            let h = s.history();
            warm_runs.push(t.elapsed());
            assert_eq!(h.count, count0);
        }
        println!(
            "  history({label:<20}): cold={:7.2} ms | warm_med(3)={:7.2} ms | groups={groups0:<4} vis={visible0:<5} count={count0}",
            ms(cold),
            ms(median(warm_runs)),
        );
    }

    // Sequential query typing simulation (warm Book, changing query each keystroke)
    {
        let mut s = make_state();
        let steps = [
            "r", "ru", "rus", "rush", "rushd", "rushdo", "rushdow", "rushdown",
        ];
        let mut first_key = Duration::ZERO;
        let mut warm_total = Duration::ZERO;
        let mut last_count = 0;
        for (i, q) in steps.iter().enumerate() {
            s.query = TextEdit::new(*q);
            let t = Instant::now();
            let h = s.history();
            let elapsed = t.elapsed();
            if i == 0 {
                first_key = elapsed;
            } else {
                warm_total += elapsed;
            }
            last_count = h.count;
        }
        let total = first_key + warm_total;
        println!(
            "  typing 'rushdown' (8 keys):   total={:7.2} ms | key1(cold)={:6.2} ms | keys2..8_avg={:5.2} ms | final_count={last_count}",
            ms(total),
            ms(first_key),
            ms(warm_total) / (steps.len() - 1) as f64,
        );
    }

    // State::previous on newest and middle/oldest checkpoints
    {
        let s = make_state();
        let newest = &s.book.points[0].id;
        let mid = &s.book.points[count / 2].id;
        let mut t_newest = Vec::with_capacity(5);
        let mut t_mid = Vec::with_capacity(5);
        for _ in 0..5 {
            let t = Instant::now();
            std::hint::black_box(s.previous(newest));
            t_newest.push(t.elapsed());

            let t = Instant::now();
            std::hint::black_box(s.previous(mid));
            t_mid.push(t.elapsed());
        }
        println!(
            "  State::previous:      newest={:6.3} ms | mid={:6.3} ms",
            ms(median(t_newest)),
            ms(median(t_mid)),
        );
    }

    // Headless Rune frame rendering (actual view() + Rune layout!)
    let mut frame_cases: Vec<(&str, &str)> = vec![
        ("frame(default)", ""),
        ("frame(narrow:note)", "boss prep 6 floor"),
        ("frame(medium:floor16)", "Floor 16"),
    ];
    if run_broad_frame {
        frame_cases.push(("frame(broad:strike)", "strike"));
    }
    for (label, query) in frame_cases {
        let size = (970., 760.);
        let mut rt = App::new(AppSpec {
            on_key: Some(history::key),
            poll: Some(toast::poll),
            ..AppSpec::new("Campfire", size, State::default, view)
        })
        .headless_runtime(size, Env::new(true, 1.));
        rt.state.set_book(book.clone());
        rt.state.set_names(synthetic_localized_names());
        rt.state.query = TextEdit::new(query);

        // Measure cold frame BEFORE calling history() so index build is honestly included in cold!
        let t0 = Instant::now();
        rt.frame(0.);
        let cold = t0.elapsed();
        let vis_count = rt.state.history().visible.len();

        let mut warm = Vec::with_capacity(3);
        for i in 1..=3 {
            // Dirty state via a no-op update so Rune actually runs view() + layout diff.
            rt.update(|_, _| {});
            let t = Instant::now();
            rt.frame(0.016 * i as f64);
            warm.push(t.elapsed());
        }
        println!(
            "  {label:<29}: cold={:7.2} ms | warm_med(3)={:7.2} ms | vis={vis_count}",
            ms(cold),
            ms(median(warm)),
        );
    }

    drop(localized_names);
}

#[test]
#[ignore = "opt-in large archive benchmark"]
fn benchmark_desktop_1k_and_10k() {
    bench_desktop_size(1_000, true);
    bench_desktop_size(10_000, true);
}
