use crate::{App, AppSpec, Hero, Point, State, card_frame, hero, names, paths, view};
use serde_json::json;

#[test]
#[ignore = "requires Slay the Spire installed or CAMPFIRE_GAME_PATH set"]
fn character_previews() {
    let (_, game) = paths().unwrap();
    let jar = game.join("desktop-1.0.jar");
    let cases = [
        (
            Hero::Ironclad,
            "IRONCLAD",
            "red",
            "R",
            "Inflame",
            "Burning Blood",
        ),
        (
            Hero::Silent,
            "1_THE_SILENT",
            "green",
            "G",
            "Footwork",
            "Ring of the Snake",
        ),
        (
            Hero::Defect,
            "2_DEFECT",
            "blue",
            "B",
            "Defragment",
            "Cracked Core",
        ),
        (
            Hero::Watcher,
            "WATCHER",
            "purple",
            "P",
            "MentalFortress",
            "PureWater",
        ),
    ];
    for (size, dark) in [((970., 690.), true), ((1200., 760.), false)] {
        let mut rt = App::new(AppSpec::new("Campfire", size, State::default, view))
            .headless_runtime(size, rune::Env::new(dark, 1.));
        rt.state.art.frames = card_frame::Frames::load(&jar);
        rt.state.names = names::Names::load(&game);
        rt.state.portraits = Hero::ALL.map(|h| Some(hero::Portrait::load(&game, h).unwrap()));
        for (_, id, _, suffix, power, relic) in cases {
            rt.state.book.points.push(Point {
                id: id.into(),
                name: format!("{id}.autosave"),
                date: 0.,
                digest: String::new(),
                state: json!({"floor_num":1,"seed":42,"current_health":70,"max_health":80,"gold":99,
                    "act_num":1,"ascension_level":0,"cards":[
                        {"id":format!("Strike_{suffix}"),"upgrades":0},
                        {"id":format!("Defend_{suffix}"),"upgrades":1},
                        {"id":power,"upgrades":0},
                        {"id":"Bash","upgrades":0}
                    ],"relics":[relic]}),
            });
            for item in [
                format!("Strike_{suffix}"),
                format!("Defend_{suffix}"),
                power.into(),
                "Bash".into(),
            ] {
                let path = rt.state.names.preview(&item, 0).unwrap().path;
                rt.state
                    .art
                    .insert(path.clone(), super::load(&jar, &path).unwrap());
            }
            let path = rt.state.names.relic_info[relic].path.clone();
            rt.state
                .art
                .insert(path.clone(), super::load(&jar, &path).unwrap());
        }
        rt.frame(0.);
        for (hero, id, color, suffix, power, relic) in cases {
            rt.try_click(&format!("filter-{}", hero.name())).unwrap();
            rt.frame(0.1);
            assert!(rt.find("filter-All").is_some());
            assert!(rt.find(&format!("deck-{id}")).is_some());
            for (key, expected) in [
                (format!("card-Strike_{suffix}-0"), color),
                (format!("card-Defend_{suffix}+-0"), color),
                (format!("card-{power}-0"), color),
                ("card-Bash-0".into(), "red"),
                (format!("relic-0-{relic}"), ""),
            ] {
                let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("missing {key}"));
                // Simulate a cold image cache for the rounded power frame.
                let delayed = if key == format!("card-{power}-0") {
                    let path = rt.state.names.preview(power, 0).unwrap().path;
                    let image = rt.state.art.images.remove(&path).unwrap();
                    Some((path, image))
                } else {
                    None
                };
                rt.pointer_move(x, y);
                rt.frame(0.016);
                if !expected.is_empty() {
                    let layers = [
                        "item-preview",
                        "card-art",
                        "card-frame",
                        "card-type",
                        "card-energy",
                    ];
                    let first = layers.map(|name| rt.presented(name).unwrap());
                    let desc = format!("description-{key}");
                    let (text_rect, alpha) = rt.presented(&desc).unwrap();
                    assert!(alpha > 0. && alpha < 1.);
                    if let Some((path, image)) = delayed {
                        rt.update(move |s, _| {
                            s.art.images.insert(path, image);
                        });
                    }
                    for dt in [0.016, 0.04, 0.1, 0.2] {
                        rt.frame(dt);
                        assert_eq!(rt.presented(&desc).unwrap().0, text_rect);
                        for (name, (rect, opacity)) in layers.into_iter().zip(first) {
                            assert_eq!(opacity, 1., "{name}");
                            assert_eq!(rt.presented(name), Some((rect, 1.)), "{key} {name}");
                        }
                    }
                    assert_eq!(rt.presented(&desc).unwrap().1, 1.);
                }
                rt.frame(0.1);
                let (actual, item) = rt
                    .state
                    .hover
                    .as_ref()
                    .unwrap_or_else(|| panic!("no hover for {key}"));
                assert_eq!(actual, &key);
                if expected.is_empty() {
                    assert_eq!(item.relic.as_ref().unwrap().owner, Some(hero));
                    assert!(rt.find("relic-owner").is_some());
                    assert!(rt.find("relic-tier").is_some());
                } else {
                    assert_eq!(item.path.split('/').nth(2), Some(expected));
                    assert_eq!(item.upgraded, key.contains('+'));
                    let (cx, cy) = rt.find("card-energy").unwrap();
                    let (tx, ty) = rt.find("card-type").unwrap();
                    assert!(cx < tx && cy < ty);
                }
                assert!(rt.overflow_warnings().is_empty(), "{key}");
                // Cross directly between card tiles before leaving the deck.
                if key == "card-Bash-0" || expected.is_empty() {
                    rt.pointer_move(5., 10.);
                    rt.frame(0.1);
                    assert!(rt.find("item-preview").is_none());
                }
            }
            println!("{hero:?} {color} dark={dark} passed");
        }
    }
}
