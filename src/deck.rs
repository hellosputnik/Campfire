use crate::{CARDS, El, State, Style, col, el, line, preview, row};
use std::{fs, path::PathBuf};

#[derive(Default)]
pub struct Preference {
    grid: bool,
    path: Option<PathBuf>,
}
impl Preference {
    pub fn load(path: PathBuf) -> Self {
        Self {
            grid: fs::read_to_string(&path).is_ok_and(|s| s.trim() == "grid"),
            path: Some(path),
        }
    }
    fn set(&mut self, grid: bool) {
        if self.grid == grid {
            return;
        }
        self.grid = grid;
        if let Some(path) = &self.path
            && let Err(e) = fs::write(path, if grid { "grid" } else { "list" })
        {
            eprintln!("Could not save deck view preference. {e}");
        }
    }
}

pub fn switch(s: &State, t: &Style) -> El {
    let mut picker = row().center_y().padding(2.).radius(6.).fill(t.field);
    for (grid, key, label) in [
        (false, "deck-list", "Illustrated list"),
        (true, "deck-grid", "Full card grid"),
    ] {
        let active = s.deck.grid == grid;
        let ink = if active { t.gold } else { t.secondary };
        let mut glyph = col().gap(2.);
        for _ in 0..if grid { 2 } else { 3 } {
            let (a, b, h) = if grid { (6., 6., 5.) } else { (3., 9., 2.) };
            glyph = glyph.child(
                row()
                    .gap(2.)
                    .child(el().size(a, h).radius(0.8).fill(ink))
                    .child(el().size(b, h).radius(0.8).fill(ink)),
            );
        }
        let mut btn = row()
            .size(29., 23.)
            .center()
            .radius(4.)
            .key(key)
            .role("button")
            .focusable(true)
            .label(label)
            .hover(t.control)
            .child(glyph);
        if active {
            btn = btn.fill(t.control)
        }
        picker = picker.child(btn.on_press(move |s: &mut State| {
            s.deck.set(grid);
            s.hover = None;
            s.focus_preview = None;
        }));
    }
    picker
}

type Group = ((String, String, i64), usize);
pub fn render(s: &State, t: &Style, groups: &[Group], width: f32) -> El {
    let grid = s.deck.grid;
    let gap = if grid { 10. } else { 16. };
    let min = if grid { 148. } else { 226. };
    let cols = (((width + gap) / (min + gap)).floor() as usize).max(1);
    let slot = (width + gap) / cols as f32 - gap;
    let mut deck = col().w_full().gap(if grid { 12. } else { 7. });
    for (index, chunk) in groups.chunks(cols).enumerate() {
        if index > 0 && !grid {
            deck = deck.child(el().w_full().h(1.).fill(t.rule.alpha(0.62)))
        }
        let mut strip = row().w_full().gap(gap);
        for ((name, id, misc), count) in chunk {
            let key = format!("card-{id}-{misc}");
            let info = s.names.preview(id, *misc);
            let art = info.as_ref().and_then(|card| s.art.get(&card.path));
            let upgraded = id.contains('+');
            let color = if upgraded { t.upgrade } else { t.ink };
            let copies = *count > 1;
            let w = slot - 7.;
            let h = w * 906. / 684.;
            let mut tile =
                if grid {
                    let mut tile = el()
                        .size(slot, h + 6.)
                        .key(format!("grid-{id}-{misc}"))
                        .label(format!("{name} ×{count}"));
                    if let Some(card) = info.as_ref()
                        && let Some(face) = s.art.frames.inline(card, art, w)
                    {
                        if copies && let Some(back) = s.art.frames.inline(card, art, w) {
                            tile = tile.child(
                                back.absolute(7., 6.)
                                    .opacity(0.65)
                                    .key(format!("stack-{id}-{misc}")),
                            );
                        }
                        tile = tile.child(face.absolute(0., 0.)).description(&card.body);
                    } else {
                        let mut fallback = col()
                            .size(w, h)
                            .center()
                            .padding(10.)
                            .gap(8.)
                            .fill(t.tile)
                            .radius(8.);
                        if let Some(img) = art {
                            fallback =
                                fallback.child(el().size(w - 24., (w - 24.) * 0.76).pixels(img))
                        } else {
                            fallback = fallback.child(rune::icon(&CARDS, 44.));
                        }
                        tile = tile.child(
                            fallback.child(line(name, 14., 600., color).w_full().wrap_anywhere()),
                        );
                    }
                    if copies {
                        tile = tile.child(
                            row()
                                .size(38., 22.)
                                .center()
                                .absolute(slot - 38., h - 16.)
                                .radius(5.)
                                .fill(t.bar)
                                .border(1., t.secondary)
                                .child(line(format!("×{count}"), 13., 700., t.gold)),
                        );
                    }
                    tile
                } else {
                    let mut item = row().w(slot).center_y().gap(9.).py(3.).radius(5.);
                    if let Some(card) = info {
                        let mut thumb = el().size(65., 51.);
                        if copies {
                            let mut back = el()
                                .size(61., 47.)
                                .absolute(4., 4.)
                                .radius(5.)
                                .fill(t.control);
                            if let Some(img) = art {
                                back = back.pixels(img)
                            }
                            thumb = thumb.child(back.opacity(0.55));
                        }
                        let mut face = el().size(61., 47.).absolute(0., 0.).radius(5.).fill(t.tile);
                        if let Some(img) = art {
                            face = face.pixels(img)
                        } else {
                            face = face.center().child(rune::icon(&CARDS, 30.))
                        }
                        item = item.child(thumb.child(face));
                        let mut top = row()
                            .center_y()
                            .w_full()
                            .gap(4.)
                            .child(line(name, 13., 650., color).grow(1.).w(0.).wrap_anywhere());
                        if copies {
                            top = top.child(t.sub(format!("×{count}")))
                        }
                        let body = card.body.split_whitespace().collect::<Vec<_>>().join(" ");
                        item =
                            item.child(col().grow(1.).w(0.).gap(3.).child(top).child(
                                line(body, 12., 400., t.secondary).w_full().wrap_anywhere(),
                            ));
                        preview::target(item.hover(t.ink.alpha(0.06)), key, card)
                    } else {
                        item = item
                            .child(el().size(65., 51.).center().child(rune::icon(&CARDS, 30.)))
                            .child(line(name, 13., 600., color).grow(1.).w(0.).wrap_anywhere());
                        if copies {
                            item = item.child(t.sub(format!("×{count}")))
                        }
                        item.key(key)
                    }
                };
            tile = tile.opacity(s.filters.cards.alpha(s.names.card_tier(id), upgraded));
            strip = strip.child(tile);
        }
        deck = deck.child(strip);
    }
    deck
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preference_round_trip() {
        let path = std::env::temp_dir().join(format!("campfire-deck-test-{}", std::process::id()));
        let mut pref = Preference::load(path.clone());
        assert!(!pref.grid);
        pref.set(true);
        let mut reopened = Preference::load(path.clone());
        assert!(reopened.grid);
        reopened.set(false);
        assert!(!Preference::load(path.clone()).grid);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn large_deck_does_not_evict_itself() {
        let mut art = preview::Art::default();
        let image = rune::Pixels::from_rgba(1, 1, vec![0; 4]);
        let path = |i| format!("images/1024Portraits/{i}");
        for i in 0..50 {
            art.get(&path(i));
        }
        for i in 0..50 {
            art.insert(path(i), image.clone());
        }
        assert_eq!(art.images.len(), 50);
        art.begin_frame();
        art.get(&path(0));
        art.insert(path(51), image);
        assert_eq!(art.images.len(), 32);
        assert!(art.get(&path(0)).is_some());
    }
}
