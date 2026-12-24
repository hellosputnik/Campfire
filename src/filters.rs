use crate::{Color, El, State, Style, col, el, line};

#[derive(Default)]
pub struct Filters {
    pub cards: Filter,
    pub relics: Filter,
}
#[derive(Default)]
pub struct Filter {
    selected: Option<&'static str>,
    hover: Option<&'static str>,
}
impl Filter {
    fn matches(key: &str, tier: &str, upgraded: bool) -> bool {
        key == tier || (key == "upgraded" && upgraded)
    }
    pub fn visible(&self, tier: &str, upgraded: bool) -> bool {
        self.selected
            .is_none_or(|key| Self::matches(key, tier, upgraded))
    }
    pub fn alpha(&self, tier: &str, upgraded: bool) -> f32 {
        if self.selected.is_none()
            && self
                .hover
                .is_some_and(|key| !Self::matches(key, tier, upgraded))
        {
            0.48
        } else {
            1.
        }
    }
}
impl Filters {
    fn for_section(&mut self, deck: bool) -> &mut Filter {
        if deck {
            &mut self.cards
        } else {
            &mut self.relics
        }
    }
}
impl Style {
    pub fn stat(&self, s: &State, deck: bool, tier: &'static str, count: usize, ink: Color) -> El {
        let title = format!("{count} {tier}");
        let filter = if deck {
            &s.filters.cards
        } else {
            &s.filters.relics
        };
        let active = filter.selected == Some(tier);
        let highlighted = active || filter.hover == Some(tier);
        let item = col()
            .gap(2.)
            .pt(3.)
            .child(line(&title, 12., if active { 700. } else { 550. }, ink))
            .child(
                el().w_full()
                    .h(1.)
                    .fill(if highlighted { ink } else { Color::TRANSPARENT }),
            );
        if count == 0 {
            return item;
        }
        let section = if deck { "deck" } else { "relics" };
        item.key(format!("{section}-{tier}"))
            .role("button")
            .label(format!("{title} in {section}"))
            .focusable(true)
            .on_hover_change(move |s: &mut State, enter, _| {
                let f = s.filters.for_section(deck);
                if enter {
                    f.hover = Some(tier)
                } else if f.hover == Some(tier) {
                    f.hover = None
                }
            })
            .on_press(move |s: &mut State| {
                if s.selected.is_empty()
                    && let Some(p) = s.history().selected
                {
                    s.selected = p.id.clone();
                }
                let f = s.filters.for_section(deck);
                f.selected = if f.selected == Some(tier) {
                    None
                } else {
                    Some(tier)
                };
                f.hover = None;
                s.hover = None;
                s.focus_preview = None;
            })
    }
}
