#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod about;
mod card_frame;
mod compare;
mod deck;
mod filters;
mod graph;
mod hero;
mod history;
mod journey;
mod names;
mod notes;
#[cfg(test)]
mod perf;
mod potion;
mod preview;
mod record;
mod records;
mod restore;
mod toast;
#[cfg(test)]
use campfire_core::paths;
use campfire_core::{Book, Point, Store, archive_root, installation};
use hero::Hero;
use rune::{
    App, AppSpec, Color, Cx, El, GrowthSpec, Icon, ScrollSpec, TextEdit, TextStyle, col, el, icon,
    row, text, text_input, tok::type_,
};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::{
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::Duration,
};
#[derive(Clone)]
enum Job {
    Export(PathBuf, Vec<String>, campfire_core::share::Format),
    Health,
    Record(String, PathBuf),
    Collect(Vec<String>, String),
    Bookmark(String, bool),
    Note(String, String),
    Archive(Vec<String>, bool),
    Delete(Vec<String>),
    Recover(Vec<String>),
    Preview(campfire_core::recovery::Source),
    Restore(Box<campfire_core::recovery::Plan>),
    Locate(PathBuf),
}
#[derive(Default)]
struct Reply {
    health: Option<restore::Health>,
    plan: Option<campfire_core::recovery::Plan>,
    record: Option<(String, record::Record)>,
}
impl Job {
    fn apply(self, s: &mut Store, reply: &mut Reply) -> anyhow::Result<String> {
        Ok(match self {
            Self::Export(parent, ids, format) => {
                let dir = s.export(&parent, &ids, format)?;
                format!("Saved {}", dir.file_name().unwrap().to_string_lossy())
            }
            Self::Health => {
                let mut warnings = s.warnings.clone();
                let copies = s.copies(&mut warnings).unwrap_or_else(|e| {
                    warnings.push(format!("Cannot list recovery files: {e:#}"));
                    vec![]
                });
                reply.health = Some(restore::Health {
                    last_scan: None,
                    last_success: None,
                    game: s.game.clone(),
                    warnings,
                    copies,
                });
                String::new()
            }
            Self::Record(id, path) => {
                let p = s
                    .book
                    .points
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| anyhow::anyhow!("Unknown checkpoint"))?;
                reply.record = Some((id, record::Record::load(&path, p)?));
                String::new()
            }
            Self::Collect(ids, name) => {
                s.organize(&ids, Some(&name), None)?;
                format!("Updated {}", checkpoint_count(ids.len()))
            }
            Self::Bookmark(id, on) => {
                s.organize(&[id], None, Some(on))?;
                if on { "Bookmarked" } else { "Bookmark removed" }.into()
            }
            Self::Note(id, note) => {
                s.edit(&[id], Some(&note), None, false)?;
                if note.is_empty() {
                    "Note removed".into()
                } else {
                    "Note saved".into()
                }
            }
            Self::Archive(ids, protect) => match s.edit(&ids, None, Some(true), protect)? {
                1 => "Checkpoint archived".into(),
                n => format!("{n} checkpoints archived"),
            },
            Self::Delete(ids) => match s.delete_archived(&ids)? {
                1 => "Checkpoint deleted".into(),
                n => format!("{n} checkpoints deleted"),
            },
            Self::Recover(ids) => {
                s.edit(&ids, None, Some(false), false)?;
                "Returned to History".into()
            }
            Self::Preview(source) => {
                reply.plan = Some(s.preview(source)?);
                String::new()
            }
            Self::Restore(plan) => {
                s.confirm(&plan)?;
                toast::loaded(plan.point())
            }
            Self::Locate(path) => {
                s.game = Some(installation::remember(&s.root, &path)?);
                String::new()
            }
        })
    }
}

fn open_folder() -> anyhow::Result<()> {
    let opener = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(archive_root()?.canonicalize()?)
        .spawn()?;
    Ok(())
}
struct Confirmation {
    question: String,
    ids: Vec<String>,
    delete: bool,
}

fn checkpoint_count(n: usize) -> String {
    if n == 1 {
        "1 checkpoint".into()
    } else {
        format!("{n} checkpoints")
    }
}

struct State {
    health: Option<restore::Health>,
    plan: Option<campfire_core::recovery::Plan>,
    journey: Option<journey::Page>,
    records: records::Index,
    deck: deck::Preference,
    book: Book,
    names: names::Names,
    history_index: RefCell<Option<history::HistoryIndex>>,
    index_enabled: bool,
    art: preview::Art,
    hover: Option<(String, preview::Preview)>,
    focus_preview: Option<(String, preview::Preview)>,
    portraits: [Option<hero::Portrait>; 4],
    tx: Option<Sender<Job>>,
    query: TextEdit,
    note: Option<TextEdit>,
    note_error: Option<String>,
    filter: Option<Hero>,
    choosing_hero: bool,
    selected: String,
    expanded: std::collections::HashMap<history::Run, bool>,
    filters: filters::Filters,
    baseline: Option<String>,
    compare_from: bool,
    compare_gold: bool,
    show_timeline: bool,
    cleared: bool,
    pending: Option<Confirmation>,
    toast: Option<toast::Toast>,
    monitor: Option<String>,
    archive_warning: bool,
    missing_game: bool,
    game_dir: Option<PathBuf>,
    art_generation: u64,
    mark_hover: bool,
    mark_focus: bool,
    busy: bool,
    about: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            health: None,
            plan: None,
            journey: None,
            records: Default::default(),
            deck: Default::default(),
            book: Book::default(),
            names: names::Names::default(),
            history_index: RefCell::new(None),
            index_enabled: false,
            art: Default::default(),
            hover: None,
            focus_preview: None,
            portraits: Default::default(),
            tx: None,
            query: TextEdit::new(""),
            note: None,
            note_error: None,
            filter: None,
            choosing_hero: true,
            selected: String::new(),
            expanded: Default::default(),
            filters: Default::default(),
            baseline: None,
            compare_from: false,
            compare_gold: false,
            show_timeline: false,
            cleared: false,
            pending: None,
            toast: None,
            monitor: None,
            archive_warning: false,
            missing_game: false,
            game_dir: None,
            art_generation: 0,
            mark_hover: false,
            mark_focus: false,
            busy: false,
            about: false,
        }
    }
}
impl State {
    pub(crate) fn set_book(&mut self, book: Book) {
        self.book = book;
        self.refresh_record();
        self.index_enabled = true;
        *self.history_index.borrow_mut() = None;
    }

    pub(crate) fn set_names(&mut self, names: names::Names) {
        self.names = names;
        *self.history_index.borrow_mut() = None;
    }

    fn avatar(&self, hero: Option<Hero>, size: f32) -> El {
        match hero.and_then(|h| self.portraits[h as usize].as_ref()) {
            Some(art) => el().size(size, size).radius(size / 2.).pixels(&art.face),
            None => icon(hero.map_or(&FIRE, Hero::emblem), size),
        }
    }

    fn send(&mut self, j: Job) {
        let _ = self.try_send(j);
    }
    fn try_send(&mut self, j: Job) -> bool {
        let opening_health = matches!(j, Job::Health);
        if !self.busy && self.tx.as_ref().is_some_and(|tx| tx.send(j).is_ok()) {
            if opening_health {
                self.clear_preview();
            }
            self.busy = true;
            self.toast = None;
            true
        } else {
            false
        }
    }
    pub fn clear_preview(&mut self) {
        self.mark_hover = false;
        self.mark_focus = false;
        self.hover = None;
        self.focus_preview = None;
    }
    fn select(&mut self, id: &str) {
        self.health = None;
        self.plan = None;
        self.journey = None;
        self.clear_preview();
        self.note = None;
        self.note_error = None;
        self.filters = Default::default();
        if !id.is_empty() || self.baseline.is_none() {
            self.selected = id.into();
        }
        self.pending = None;
    }
    fn tab(&mut self, cleared: bool) {
        self.cleared = cleared;
        self.select("");
        self.query.clear()
    }
    fn set_about(&mut self, open: bool) {
        self.clear_preview();
        self.about = open;
    }
    pub(crate) fn is_modal_blocked(&self) -> bool {
        self.plan.is_some()
            || self.health.is_some()
            || self.pending.is_some()
            || self.note.is_some()
            || self.about
    }
    fn open_capture_recovery(&mut self) {
        if !self.is_modal_blocked() {
            self.send(Job::Health);
        }
    }
}
static MARK: Icon = Icon::svg(
    "bookmark-solid",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M5 3H19V21L12 16L5 21Z"/></svg>"#,
);
static OUTLINE: Icon = Icon::svg(
    "bookmark-outline",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" d="M5 3H19V21L12 16L5 21Z"/></svg>"#,
);
fn ribbon(t: &Style, marked: bool, size: f32) -> El {
    icon(if marked { &MARK } else { &OUTLINE }, size).color(if marked {
        t.gold
    } else {
        t.secondary
    })
}
fn bookmark(s: &State, t: &Style, p: &Point) -> El {
    let marked = s.book.is_bookmarked(p);
    let id = p.id.clone();
    let label = if marked {
        "Remove bookmark"
    } else {
        "Add bookmark"
    };
    let mut button = row()
        .key("bookmark")
        .role("button")
        .label(label)
        .focusable(true)
        .size(32., 32.)
        .center()
        .radius(6.)
        .hover(t.ink.alpha(0.09))
        .child(ribbon(t, marked, 23.))
        .hover_tracks_bounds()
        .on_hover_change(|s: &mut State, enter, tx| {
            s.mark_hover = enter && tx.is_hovered("bookmark")
        })
        .on_focus_change(|s: &mut State, focus, tx| s.mark_focus = focus && tx.focus_visible())
        .on_visible(|s: &mut State, visible, _| {
            if !visible {
                s.mark_hover = false;
                s.mark_focus = false;
            }
        })
        .on_press(move |s: &mut State| s.send(Job::Bookmark(id.clone(), !marked)));
    if s.mark_focus {
        button = button.border(2., t.gold);
    }
    if (s.mark_hover || s.mark_focus) && !s.about && s.note.is_none() {
        button = button.child(
            row()
                .key("bookmark-tip")
                .anchored("bookmark", rune::Side::Bottom, rune::Align::Center, 4.)
                .padding(6.)
                .fill(t.control)
                .radius(5.)
                .hover_passes_below()
                .wheel_passes_below()
                .child(line(label, 12., 500., t.ink)),
        );
    }
    button
}
fn hero(p: &Point) -> String {
    match Hero::parse(&p.name) {
        Some((h, Some(n))) => format!("{} · Profile {n}", h.name()),
        Some((h, None)) => h.name().into(),
        None => p.name.clone(),
    }
}
fn floor(p: &Point) -> String {
    let room = p.room();
    let room = room.split(" · ").next().unwrap_or("Room");
    let room = match room {
        "TreasureRoomBoss" => "Boss treasure",
        "NeowRoom" => "Neow",
        "TrueVictoryRoom" => "Victory",
        v => v,
    };
    format!("Floor {} · {room}", p.state["floor_num"])
}
fn stage(p: &Point) -> String {
    p.room()
        .split_once(" · ")
        .map_or("Room save", |(_, s)| s)
        .into()
}

static FIRE: Icon = Icon::svg("campfire", include_str!("../assets/campfire.svg"));

static FOLDER: Icon = Icon {
    name: "folder",
    view: 24.,
    body: r#"<path d="M2 6Q2 4 4 4H10L13 7H20Q22 7 22 9V18Q22 20 20 20H4Q2 20 2 18ZM2 10H22" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#,
};
static HEART: Icon = Icon::svg("heart", include_str!("../assets/heart.svg"));
static COIN: Icon = Icon::svg("gold", include_str!("../assets/gold.svg"));
static RELIC: Icon = Icon::svg("relic", include_str!("../assets/relic.svg"));
static CARDS: Icon = Icon::svg("cards", include_str!("../assets/cards.svg"));

fn line(v: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(v.into())
        .font(TextStyle::new(size, weight))
        .color(color)
}
enum Button {
    Primary,
    Secondary,
    Quiet,
    Destructive,
    Danger,
}
const SIDEBAR_WIDTH: f32 = 300.;
const DIVIDER_WIDTH: f32 = 1.;

#[derive(Clone, Copy)]
struct Style {
    dark: bool,
    ink: Color,
    secondary: Color,
    bg: Color,
    bar: Color,
    tile: Color,
    control: Color,
    rule: Color,
    ember: Color,
    selection: Color,
    sidebar: Color,
    field: Color,
    upgrade: Color,
    health: Color,
    gold: Color,
    card: Color,
}
impl Style {
    fn new(dark: bool) -> Self {
        let c = |dark_hex, light_hex| Color::srgb(if dark { dark_hex } else { light_hex });
        Self {
            dark,
            ink: c(0xf6ebcd, 0x302a23),
            secondary: c(0xbcafa1, 0x64584d),
            bg: c(0x24201f, 0xf5eedb),
            bar: c(0x191615, 0xebe0c6),
            tile: c(0x342f2c, 0xfff9e9),
            control: c(0x403832, 0xfbf4e3),
            rule: c(0x4d423a, 0xcebd9b),
            selection: c(0x463831, 0x664433),
            sidebar: c(0x1e1b1a, 0xeee5d1),
            field: c(0x151211, 0xfffbee),
            ember: c(0xffad5c, 0x9c4118),
            upgrade: c(0x98df83, 0x326c31),
            health: c(0xff8378, 0xae372e),
            gold: c(0xffd16e, 0x865213),
            card: c(0xf0dfbd, 0x5a412d),
        }
    }
    fn sub(&self, v: impl Into<String>) -> El {
        line(v, 12., 400., self.secondary)
    }
    fn divider(&self) -> El {
        el().w_full().h(1.).fill(self.rule)
    }
    fn button(
        &self,
        key: &str,
        title: &str,
        kind: Button,
        f: impl Fn(&mut State) + Send + Sync + 'static,
    ) -> El {
        self.button_face(key, title, kind)
            .on_press(move |s: &mut State| f(s))
    }
    fn button_face(&self, key: &str, title: &str, kind: Button) -> El {
        let (fill, ink) = match kind {
            Button::Primary if self.dark => (self.ember, Color::srgb(0x341e11)),
            Button::Primary => (self.ember, Color::srgb(0xfff9e9)),
            Button::Secondary => (self.control, self.ink),
            Button::Danger => (Color::TRANSPARENT, self.health),
            Button::Destructive => (Color::srgb(0x9e3029), Color::WHITE),
            Button::Quiet => (Color::TRANSPARENT, self.ink),
        };
        let mut button = row()
            .key(key.to_owned())
            .role("button")
            .label(title.to_owned())
            .focusable(true)
            .px(12.)
            .h(30.)
            .center()
            .radius(6.)
            .fill(fill)
            .hover(self.ink.alpha(0.09));
        if key == "open-folder" {
            button = button.gap(7.).child(icon(&FOLDER, 15.).color(self.ink))
        }
        button.child(line(title, 13., 500., ink))
    }
    fn character_picker(&self, s: &State, count: usize) -> El {
        let label = s.filter.map_or("All characters", Hero::name);
        let mut picker = col().gap(6.).w_full().child(
            row()
                .center_y()
                .w_full()
                .child(
                    line(
                        if count == 1 {
                            "1 checkpoint".into()
                        } else {
                            format!("{count} checkpoints")
                        },
                        12.,
                        550.,
                        self.secondary,
                    )
                    .grow(1.),
                )
                .child(
                    row()
                        .key("characters")
                        .role("button")
                        .label(format!("Filter by character, {label}"))
                        .focusable(true)
                        .px(8.)
                        .h(26.)
                        .gap(6.)
                        .radius(6.)
                        .center_y()
                        .hover(self.control)
                        .child(line(
                            label,
                            12.,
                            600.,
                            s.filter.map_or(self.ink, |h| h.color(self.dark)),
                        ))
                        .child(line(
                            if s.choosing_hero { "▴" } else { "▾" },
                            12.,
                            500.,
                            self.secondary,
                        ))
                        .on_press(|s: &mut State| {
                            s.pending = None;
                            s.clear_preview();
                            s.choosing_hero = !s.choosing_hero
                        }),
                ),
        );
        if s.choosing_hero {
            let mut choices = row().w_full().gap(3.);
            for choice in std::iter::once(None).chain(Hero::ALL.into_iter().map(Some)) {
                let name = choice.map_or("All", Hero::name);

                choices = choices.child(
                    col()
                        .key(format!("filter-{name}"))
                        .role("button")
                        .label(name)
                        .focusable(true)
                        .grow(1.)
                        .w(0.)
                        .center()
                        .gap(3.)
                        .py(5.)
                        .radius(7.)
                        .fill(if s.filter == choice {
                            self.control
                        } else {
                            self.bar
                        })
                        .hover(self.ink.alpha(0.09))
                        .child(s.avatar(choice, 35.))
                        .child(line(name, 10.5, 550., self.ink))
                        .on_press(move |s: &mut State| {
                            s.select("");
                            s.filter = choice;
                        }),
                )
            }
            picker = picker.child(choices);
        }
        picker
    }

    fn sidebar(&self, s: &State, history: &history::History, selected: &str) -> El {
        let visible = &history.visible;
        let mut tabs = row()
            .w_full()
            .padding(2.)
            .gap(2.)
            .fill(self.ink.alpha(0.08))
            .radius(7.);
        for (key, title, cleared) in [("history", "History", false), ("bin", "Archived", true)] {
            let active = s.cleared == cleared;
            tabs = tabs.child(
                el().key(key)
                    .role("button")
                    .label(title)
                    .focusable(true)
                    .grow(1.)
                    .w(0.)
                    .h(24.)
                    .center()
                    .radius(5.)
                    .fill(if active {
                        self.control
                    } else {
                        self.control.alpha(0.)
                    })
                    .hover(self.ink.alpha(0.06))
                    .child(line(
                        title,
                        12.,
                        if active { 650. } else { 400. },
                        if active { self.gold } else { self.secondary },
                    ))
                    .on_press(move |s: &mut State| s.tab(cleared)),
            );
        }
        enum SidebarRow {
            Header {
                key: String,
                point_idx: usize,
                run: history::Run,
                open: bool,
                count: usize,
            },
            Point {
                point_idx: usize,
                can_compare: bool,
            },
        }
        let mut rows = Vec::with_capacity(history.groups.len() + visible.len());
        for group in &history.groups {
            rows.push(SidebarRow::Header {
                key: format!("run-{}", group.points[0].id),
                point_idx: group.indices[0],
                run: group.run.clone(),
                open: group.open,
                count: group.points.len(),
            });
            if !group.open {
                continue;
            }
            for (&p, &point_idx) in group.points.iter().zip(&group.indices) {
                rows.push(SidebarRow::Point {
                    point_idx,
                    can_compare: p.id.as_str() != group.oldest,
                });
            }
        }
        let rows = Rc::new(rows);
        let key_rows = Rc::clone(&rows);
        let build_rows = Rc::clone(&rows);
        let style = *self;
        let selected_id = selected.to_owned();
        let list = col()
            .key("sidebar-rows")
            .w_full()
            .gap(2.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                66.,
                move |s: &State, i| match &key_rows[i] {
                    SidebarRow::Header { key, .. } => Cow::Owned(key.clone()),
                    SidebarRow::Point { point_idx, .. } => {
                        Cow::Borrowed(s.book.points[*point_idx].id.as_str())
                    }
                },
                move |s: &State, i| match &build_rows[i] {
                    SidebarRow::Header {
                        point_idx,
                        run,
                        open,
                        count,
                        ..
                    } => style.run_header_for(
                        s,
                        &s.book.points[*point_idx],
                        run.clone(),
                        *open,
                        *count,
                    ),
                    SidebarRow::Point {
                        point_idx,
                        can_compare,
                    } => {
                        style.sidebar_row(s, &s.book.points[*point_idx], &selected_id, *can_compare)
                    }
                },
            )
            .virtual_keep_mounted_up_to(64);
        let mut controls = col()
            .px(12.)
            .gap(10.)
            .w_full()
            .child(
                text_input(&s.query, type_::BODY)
                    .key("search")
                    .on_escape(|s: &mut State, tx: &mut rune::Tx| {
                        if s.plan.is_some() {
                            s.plan = None;
                            s.clear_preview();
                        } else if s.health.is_some() {
                            s.health = None;
                            s.clear_preview();
                        } else if s.pending.is_some() {
                            s.pending = None;
                            s.clear_preview();
                        } else if let Some(page) = &mut s.journey {
                            if page.close_subpanel() {
                                tx.blur();
                            } else {
                                s.journey = None;
                                s.clear_preview();
                            }
                        } else if s.baseline.is_some() && !tx.text_focused() {
                            s.end_comparison();
                            tx.blur();
                        } else {
                            s.query.clear();
                            s.select("");
                            tx.blur();
                        }
                    })
                    .placeholder("Search by card, floor, or seed", self.secondary)
                    .label("Search")
                    .color(self.ink)
                    .h(29.)
                    .px(9.)
                    .py(5.)
                    .w_full()
                    .fill(self.field)
                    .radius(6.)
                    // Rune also accesses this field during focus synchronization.
                    // Keep this binding free of navigation side effects.
                    .on_edit(|s: &mut State| &mut s.query),
            )
            .child(tabs)
            .child(self.character_picker(s, history.count));
        if let Some(id) = &s.baseline {
            let mut picker = row().w_full().gap(5.);
            for (key, title, from, target) in [
                ("pick-from", "From", true, id),
                ("pick-to", "To", false, &s.selected),
            ] {
                let label = s
                    .book
                    .points
                    .iter()
                    .find(|p| &p.id == target && (from || target != id))
                    .map_or_else(
                        || title.to_owned(),
                        |p| format!("{title}   Floor {}", p.state["floor_num"]),
                    );
                picker = picker.child(
                    graph::toggle(self, key, &label, s.compare_from == from, move |s| {
                        s.compare_from = from;
                        s.clear_preview();
                    })
                    .grow(1.)
                    .w(0.),
                );
            }
            controls = controls.child(picker);
        }
        let mut left = col()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .fill(self.bar)
            .pt(14.)
            .gap(10.)
            .child(controls)
            .child(
                col()
                    .key("history-list")
                    .fill(self.sidebar)
                    .pt(9.)
                    .grow(1.)
                    .shrink()
                    .w_full()
                    .px(8.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            );
        if s.baseline.is_some() || s.journey.is_some() || s.plan.is_some() || s.health.is_some() {
            return left;
        }
        let eligible_count = visible
            .iter()
            .filter(|p| {
                s.cleared
                    || s.book
                        .tag_ref(p)
                        .is_none_or(|t| t.label.is_empty() && !t.bookmarked && !t.practice)
            })
            .count();
        if eligible_count > 0 && (s.cleared || eligible_count > 1) {
            let delete = s.cleared;
            let count = checkpoint_count(eligible_count);
            let (key, title, kind, question) = if delete {
                let notes = visible
                    .iter()
                    .filter(|p| !s.book.label(p).is_empty())
                    .count();
                let note_text = match notes {
                    0 => String::new(),
                    1 => " and 1 note".into(),
                    n => format!(" and {n} notes"),
                };
                (
                    "delete-visible",
                    format!("Delete {count}"),
                    Button::Danger,
                    format!(
                        "This permanently deletes {count}{note_text} from the expanded results in Archived, including associated notes and restore history. You can’t undo this. Game saves and recovery backups won’t change."
                    ),
                )
            } else {
                let mut question = format!(
                    "These {count} will move to Archived. You can return them to History at any time. Your game saves won’t change."
                );
                if eligible_count < visible.len() {
                    question.push_str(" Bookmarks and notes will stay in History.");
                }
                (
                    "clear-visible",
                    format!("Archive {count}"),
                    Button::Quiet,
                    question,
                )
            };
            let action = self.button(key, &title, kind, move |s| {
                if !s.busy {
                    let ids: Vec<_> = s
                        .history()
                        .visible
                        .into_iter()
                        .filter(|p| {
                            s.cleared
                                || s.book.tag_ref(p).is_none_or(|t| {
                                    t.label.is_empty() && !t.bookmarked && !t.practice
                                })
                        })
                        .map(|p| p.id.clone())
                        .collect();
                    s.clear_preview();
                    s.pending = Some(Confirmation {
                        question: question.clone(),
                        ids,
                        delete,
                    });
                }
            });
            left = left.child(col().w_full().px(12.).pb(10.).child(action.w_full()));
        }
        left
    }
    fn sidebar_row(&self, s: &State, p: &Point, selected: &str, can_compare: bool) -> El {
        let id = p.id.clone();
        let from = s.baseline.as_deref() == Some(id.as_str());
        let pinned = if s.compare_from {
            id == s.selected
        } else {
            from
        };
        let chosen = if s.baseline.is_some() {
            id == s.active_id() && !pinned
        } else {
            id == selected
        };
        let fg = if chosen {
            Color::srgb(0xffda91)
        } else {
            self.ink
        };
        let muted = if chosen {
            Color::WHITE.alpha(0.86)
        } else {
            self.secondary
        };
        let character = Hero::parse(&p.name).map(|(h, _)| h);
        let shade = character.map_or(fg, |h| h.color(chosen || self.dark));
        let hero_name = hero(p);
        let room_full = p.room();
        let (room_base, room_stage) = room_full
            .split_once(" · ")
            .unwrap_or((room_full.as_str(), "Room save"));
        let room_label = match room_base {
            "TreasureRoomBoss" => "Boss treasure",
            "NeowRoom" => "Neow",
            "TrueVictoryRoom" => "Victory",
            v => v,
        };
        let floor_label = format!("Floor {} · {room_label}", p.state["floor_num"]);
        let tag = s.book.tag_ref(p);
        let mut heading = row().center_y().w_full().gap(4.);
        if s.book.is_bookmarked(p) {
            let mark = ribbon(self, true, 15.);
            heading = heading.child(if chosen {
                mark.color(Color::srgb(0xffd16e))
            } else {
                mark
            });
        }
        let item = row()
            .key(id.clone())
            .role("button")
            .focusable(true)
            .label(format!("{hero_name} · {floor_label}"))
            .w_full()
            .px(8.)
            .py(9.)
            .center_y()
            .gap(9.)
            .radius(7.)
            .fill(if chosen { self.selection } else { self.sidebar })
            .border(
                1.,
                if chosen {
                    Color::srgb(0xffad5c).alpha(0.74)
                } else if pinned {
                    self.gold
                } else {
                    self.sidebar
                },
            )
            .hover(self.ink.alpha(0.07))
            .child(s.avatar(character, 43.));
        let mut info = col()
            .grow(1.)
            .w(0.)
            .gap(4.)
            .child(
                heading
                    .child(
                        line(floor_label, 13., 650., fg)
                            .grow(1.)
                            .shrink()
                            .truncate_fade(),
                    )
                    .child(line(
                        if from {
                            "From".into()
                        } else if id == s.selected && s.baseline.is_some() {
                            "To".into()
                        } else {
                            format!("{} HP", p.state["current_health"])
                        },
                        12.,
                        500.,
                        fg,
                    )),
            )
            .child(
                row()
                    .w_full()
                    .gap(6.)
                    .center_y()
                    .child(line(hero_name, 12., 650., shade).shrink().truncate_fade())
                    .child(line(room_stage, 11.5, 400., muted)),
            );
        let label = tag.map_or("", |t| t.label.as_str());
        let item = notes::with_menu(item, id.clone(), label.is_empty(), can_compare);
        if !label.is_empty() {
            info = info.child(line(label, 12., 400., muted).w_full().truncate_fade())
        }
        item.child(info.child(line(p.when(), 11., 400., muted)))
            .on_press(move |s: &mut State| s.choose_endpoint(&id))
    }
    fn section_header(&self, s: &State, title: &str, counts: Vec<(&'static str, usize)>) -> El {
        let mut header = row()
            .w_full()
            .center_y()
            .gap(10.)
            .flex_wrap()
            .child(line(title, 18., 700., self.ink));
        if title == "Deck" {
            header = header.child(deck::switch(s, self));
        }
        header = header.child(el().grow(1.));
        for (tier, count) in counts {
            let color = match tier {
                "rare" if count > 0 => self.gold,
                "uncommon" if count > 0 => Hero::Defect.color(self.dark),
                _ => self.secondary,
            };
            header = header.child(self.stat(s, title == "Deck", tier, count, color));
        }
        header
    }
    fn detail(&self, s: &State, p: &Point, width: f32) -> El {
        let st = &p.state;
        let cards = p.cards();
        let deck_header = self.section_header(s, "Deck", s.names.card_counts(&cards));
        let upgraded = cards.iter().filter(|name| name.contains('+')).count();
        let mut stats = row().w_full().gap(18.).center_y();
        for (symbol, value, color) in [
            (
                &HEART,
                format!("{}/{} HP", st["current_health"], st["max_health"]),
                self.health,
            ),
            (&COIN, format!("{} gold", st["gold"]), self.gold),
            (&CARDS, format!("{} cards", cards.len()), self.card),
        ] {
            stats = stats.child(
                row()
                    .center_y()
                    .gap(6.)
                    .child(icon(symbol, 27.))
                    .child(line(value, 15., 700., color)),
            )
        }
        let mut groups = std::collections::BTreeMap::new();
        for (index, card) in cards.into_iter().enumerate() {
            let misc = st["cards"][index]["misc"].as_i64().unwrap_or(0);
            *groups
                .entry((s.names.card(&card), card, misc))
                .or_insert(0usize) += 1
        }
        let unique = groups.len();
        let groups: Vec<_> = groups
            .into_iter()
            .filter(|((_, card, _), _)| {
                s.filters
                    .cards
                    .visible(s.names.card_tier(card), card.contains('+'))
            })
            .collect();
        let grid = deck::render(
            s,
            self,
            &groups,
            width - SIDEBAR_WIDTH - DIVIDER_WIDTH - 48.,
        );
        let relics: Vec<_> = st["relics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .collect();
        let relic_header = self.section_header(s, "Relics", s.names.relic_counts(&relics));
        let mut icons = col().w_full().gap(4.);
        let per_row = (((width - 349.) / 48.).floor() as usize).max(1);
        let mut missing = row().flex_wrap().gap(8.).w_full();
        let mut has_missing = false;
        let mut strip = row().w_full().gap(4.).center_y();
        let mut n = 0;
        for (i, &id) in relics.iter().enumerate() {
            let tier = s.names.relic_tier(id);
            if !s.filters.relics.visible(tier, false) {
                continue;
            }
            let alpha = s.filters.relics.alpha(tier, false);
            let info = s.names.relic_info.get(id);
            let Some((info, img)) = info.and_then(|v| s.art.get(&v.path).map(|img| (v, img)))
            else {
                has_missing = true;
                let mut item = row()
                    .center_y()
                    .gap(5.)
                    .opacity(alpha)
                    .child(icon(&RELIC, 23.))
                    .child(
                        line(s.names.relic(id), 13., 500., self.ink)
                            .shrink()
                            .wrap_anywhere(),
                    );
                if let Some(info) = info {
                    item = preview::target(s, item, format!("relic-{i}-{id}"), info.clone());
                }
                missing = missing.child(item);
                continue;
            };
            let item = el()
                .size(44., 44.)
                .opacity(alpha)
                .center()
                .radius(6.)
                .hover(self.ink.alpha(0.09))
                .child(el().size(42., 42.).pixels(img));
            strip = strip.child(preview::target(
                s,
                item,
                format!("relic-{i}-{id}"),
                info.clone(),
            ));
            n += 1;
            if n == per_row {
                icons = icons.child(strip);
                strip = row().w_full().gap(4.).center_y();
                n = 0;
            }
        }
        if n > 0 {
            icons = icons.child(strip)
        }
        if has_missing {
            icons = icons.child(missing)
        }
        let character = Hero::parse(&p.name).map(|(h, _)| h);
        let summary = col()
            .grow(1.)
            .w(0.)
            .gap(12.)
            .child(
                row()
                    .center_y()
                    .w_full()
                    .gap(6.)
                    .child(line(floor(p), 27., 700., self.ink).shrink().wrap())
                    .child(bookmark(s, self, p)),
            )
            .child(
                row()
                    .center_y()
                    .gap(14.)
                    .w_full()
                    .child(
                        line(
                            hero(p),
                            14.,
                            650.,
                            character.map_or(self.gold, |h| h.color(self.dark)),
                        )
                        .shrink()
                        .wrap_anywhere(),
                    )
                    .child(self.sub(format!("Act {}", st["act_num"].as_i64().unwrap_or(1))))
                    .child(self.sub(format!(
                        "Ascension {}",
                        st["ascension_level"].as_i64().unwrap_or(0)
                    )))
                    .child(
                        self.sub(format!("Seed {}", p.seed()))
                            .shrink()
                            .wrap_anywhere(),
                    ),
            )
            .child(
                row()
                    .center_y()
                    .gap(14.)
                    .w_full()
                    .child(self.sub(stage(p)))
                    .child(self.sub(p.when())),
            )
            .child(stats);
        let mut header = row().w_full().center_y().child(summary);
        // Keep the room title and all three stats together at smaller window sizes.
        if width >= 936.
            && let Some(art) = character.and_then(|h| s.portraits[h as usize].as_ref())
        {
            let w = (width - 760.).min(204.);
            header = header.child(el().size(w, w * 0.625).radius(9.).pixels(&art.scene));
        }
        let content = col()
            .w_full()
            .padding(24.)
            .gap(15.)
            .child(header)
            .child(self.divider())
            .child(
                deck_header
                    .child(self.sub(format!("{unique} unique")))
                    .child(self.stat(s, true, "upgraded", upgraded, self.upgrade)),
            )
            .child(grid)
            .child(self.divider())
            .child(relic_header)
            .child(icons);
        col()
            .key(format!("deck-{}", p.id))
            .grow(1.)
            .shrink()
            .w(0.)
            .h_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset_state(preview::on_scroll)
            .child(content)
    }
}
fn locate(s: &mut State, tx: &mut rune::Tx) {
    if s.busy || s.tx.is_none() {
        return;
    }
    if installation::override_path().is_some() {
        toast::show(
            s,
            tx,
            Err(anyhow::anyhow!(
                "Remove CAMPFIRE_GAME_PATH and restart Campfire before choosing a folder."
            )),
            vec![],
        );
        return;
    }
    let prompt = "Choose your Slay the Spire installation folder";
    tx.open_folder(
        rune::FileDialogOptions {
            title: prompt.into(),
            ..Default::default()
        }
        .message(prompt),
        |s: &mut State, answer, tx| match answer {
            Ok(Some(path)) => {
                if !s.try_send(Job::Locate(path)) {
                    toast::show(
                        s,
                        tx,
                        Err(anyhow::anyhow!(
                            "Could not update game folder right now. Try again."
                        )),
                        vec![],
                    );
                }
            }
            Ok(None) => (),
            Err(e) => toast::show(
                s,
                tx,
                Err(anyhow::anyhow!("Could not open folder picker: {e}")),
                vec![],
            ),
        },
    )
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    s.art.begin_frame();
    let t = Style::new(cx.system_dark());
    let history = s.history();
    let selected = history.selected;
    let mut top = row()
        .w_full()
        .px(16.)
        .py(8.)
        .center_y()
        .gap(10.)
        .fill(t.bar)
        .child(icon(&FIRE, 45.))
        .child(line("Campfire", 21., 750., t.ink))
        .child(el().grow(1.));
    if s.busy {
        top = top.child(t.sub("Working…"));
    }
    if let Some(message) = &s.monitor
        && s.tx.is_none()
    {
        top = top.child(line(message, 13., 500., t.gold).shrink().wrap_anywhere());
    } else if s.archive_warning || s.monitor.is_some() {
        top = top.child(line("Review capture warnings", 13., 500., t.gold));
    }
    let mut footer = row()
        .w_full()
        .center_y()
        .gap(10.)
        .px(16.)
        .py(13.)
        .fill(t.bar)
        .child(
            t.button_face("open-folder", "Open Campfire folder", Button::Quiet)
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    if let Err(e) = open_folder() {
                        toast::show(s, tx, Err(e), vec![]);
                    }
                }),
        )
        .child(el().grow(1.));
    let panel = col().grow(1.).w(0.).h_full().center().padding(32.).gap(14.);
    let detail = if let Some(plan) = &s.plan {
        footer = footer
            .child(t.button("cancel-load", "Cancel", Button::Secondary, |s| {
                s.plan = None;
                s.clear_preview();
            }))
            .child(t.button(
                "confirm-load",
                "Replace both saves",
                Button::Destructive,
                |s| {
                    if !s.busy
                        && let Some(plan) = s.plan.take()
                    {
                        s.clear_preview();
                        s.send(Job::Restore(Box::new(plan)));
                    }
                },
            ));
        restore::preview(&t, plan)
    } else if let Some(health) = &s.health {
        footer = footer.child(t.button("close-health", "Done", Button::Secondary, |s| {
            s.health = None;
            s.clear_preview();
        }));
        restore::browser(s, &t, health)
    } else if let Some(page) = &s.journey {
        footer =
            footer.child(
                t.button("close-run", "Back to checkpoint", Button::Secondary, |s| {
                    s.journey = None;
                    s.clear_preview();
                }),
            );
        journey::view(
            s,
            &t,
            page,
            cx.window_size().0 - SIDEBAR_WIDTH - DIVIDER_WIDTH,
        )
    } else if let Some(pending) = &s.pending {
        let (title, action, kind) = if pending.delete {
            (
                "Delete permanently?",
                format!("Delete {}", checkpoint_count(pending.ids.len())),
                Button::Destructive,
            )
        } else {
            ("Move to Archived?", "Archive".to_owned(), Button::Secondary)
        };
        panel
            .child(line(title, 21., 650., t.ink))
            .child(line(&pending.question, 14., 400., t.ink).w_full().wrap())
            .child(
                row()
                    .gap(10.)
                    .child(t.button("cancel", "Cancel", Button::Secondary, |s| {
                        s.pending = None;
                        s.clear_preview();
                    }))
                    .child(t.button("confirm", &action, kind, |s| {
                        if !s.busy
                            && let Some(pending) = s.pending.take()
                            && pending.delete == s.cleared
                        {
                            s.clear_preview();
                            s.send(if pending.delete {
                                Job::Delete(pending.ids)
                            } else {
                                Job::Archive(pending.ids, true)
                            })
                        }
                    })),
            )
    } else if let Some(from) = s
        .baseline
        .as_ref()
        .and_then(|id| s.book.points.iter().find(|p| p.id == *id))
    {
        let to = s
            .book
            .points
            .iter()
            .find(|p| p.id == s.selected && p.id != from.id);
        footer = footer.child(t.button(
            "end-compare",
            "Done",
            Button::Primary,
            State::end_comparison,
        ));
        compare::view(
            s,
            &t,
            from,
            to,
            cx.window_size().0 - SIDEBAR_WIDTH - DIVIDER_WIDTH,
        )
    } else if let Some(p) = selected {
        let id = p.id.clone();
        footer = footer.child(journey::action(&t, p));
        if s.book.points.len() > 1 {
            let pin = id.clone();
            footer = footer.child(t.button(
                "start-compare",
                "Compare",
                Button::Secondary,
                move |s| s.start_comparison(&pin),
            ));
        }
        if s.cleared {
            footer = footer.child(t.button(
                "recover",
                "Return to history",
                Button::Primary,
                move |s| s.send(Job::Recover(vec![id.clone()])),
            ));
        } else {
            let restore_id = id.clone();
            footer = footer.child(t.button("clear", "Archive", Button::Secondary, move |s| {
                s.send(Job::Archive(vec![id.clone()], false))
            }));
            if !s.missing_game {
                footer = footer.child(t.button(
                    "restore",
                    "Load checkpoint",
                    Button::Primary,
                    move |s| {
                        s.send(Job::Preview(campfire_core::recovery::Source::Checkpoint(
                            restore_id.clone(),
                        )))
                    },
                ));
            }
        }
        t.detail(s, p, cx.window_size().0)
    } else {
        let (title, hint) = if history.count > 0 {
            ("Runs collapsed", "Expand a run to see its checkpoints.")
        } else if s.filter.is_some() {
            (
                "No matching checkpoints",
                "Try a different character or clear the filter.",
            )
        } else if !s.query.text.is_empty() {
            ("No matches", "Try another card or floor.")
        } else if s.cleared {
            (
                "No archived checkpoints",
                "Archive a checkpoint in History to move it here.",
            )
        } else if s.missing_game {
            (
                "No checkpoints yet",
                "Campfire will capture autosaves once the game is located.",
            )
        } else {
            (
                "Waiting for a checkpoint",
                "Keep this window open while you play.",
            )
        };
        let empty = panel
            .child(s.avatar(s.filter, 82.))
            .child(line(title, 20., 650., t.ink))
            .child(t.sub(hint));
        if history.count == 0 && s.filter.is_some() {
            empty.child(t.button(
                "reset-filter",
                "Show all characters",
                Button::Secondary,
                |s| {
                    s.filter = None;
                    s.select("")
                },
            ))
        } else {
            empty
        }
    };
    let mut root = col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_window_focus(|s: &mut State, focused, _| {
            if !focused {
                s.clear_preview();
            }
        })
        .child(top)
        .child(t.divider());
    if s.missing_game {
        let overridden = installation::override_path().is_some();
        let mut notice = row()
            .key("missing-game")
            .w_full()
            .px(20.)
            .py(12.)
            .gap(12.)
            .center_y()
            .fill(t.tile)
            .child(
                col()
                    .grow(1.)
                    .w(0.)
                    .gap(4.)
                    .child(line("Couldn’t find Slay the Spire", 16., 650., t.ink))
                    .child(
                        t.sub(if overridden {
                            "Correct or remove CAMPFIRE_GAME_PATH and restart Campfire."
                        } else {
                            "Choose your Slay the Spire installation folder to continue."
                        })
                        .w_full()
                        .wrap(),
                    ),
            );
        if !overridden {
            notice = notice.child(
                t.button_face("choose-game", "Choose Folder…", Button::Primary)
                    .on_press(locate),
            );
        }
        root = root.child(notice).child(t.divider());
    }
    let root = root
        .child(
            row()
                .w_full()
                .grow(1.)
                .shrink()
                .child(t.sidebar(s, &history, selected.map_or("", |p| p.id.as_str())))
                .child(el().w(DIVIDER_WIDTH).h_full().fill(t.rule))
                .child(detail),
        )
        .child(t.divider())
        .child(footer);
    let root = if let Some(note) = &s.note {
        root.child(notes::editor(s, note, &t))
    } else {
        toast::overlay(preview::overlay(root, s, &t), s, &t, cx.window_size())
    };
    if s.about {
        root.child(about::dialog(&t))
    } else {
        root
    }
}
fn refresh_game(h: &rune::AppHandle<State>, game: Option<&Path>, generation: u64) {
    let missing = game.is_none();
    let game_dir = game.map(Path::to_owned);
    let names = game
        .map(names::Names::load)
        .unwrap_or_else(names::Names::offline);
    let portraits = Hero::ALL.map(|hero| game.and_then(|g| hero::Portrait::load(g, hero)));
    let (art_tx, art_rx) = mpsc::channel::<String>();
    h.update(move |s, _| {
        s.missing_game = missing;
        s.game_dir = game_dir;
        s.art_generation = generation;
        s.records.clear();
        s.refresh_record();
        s.art = Default::default();
        if !missing {
            s.art.tx = Some(art_tx)
        }
        s.set_names(names);
        s.portraits = portraits;
        s.monitor = None;
        s.clear_preview();
    });
    let Some(game) = game else { return };
    let jar = game.join("desktop-1.0.jar");
    let ui = h.clone();
    std::thread::spawn(move || {
        let frames = card_frame::Frames::load(&jar);
        let font = names::game_entry(&jar, "font/Kreon-Bold.ttf");
        ui.update(move |s, tx| {
            if s.art_generation != generation {
                return;
            }
            if let Some(font) = font {
                tx.add_font(font);
            }
            s.art.frames = frames;
        });
        for path in art_rx {
            if let Some(image) = preview::load(&jar, &path) {
                ui.update(move |s, _| {
                    if s.art_generation == generation {
                        s.art.insert(path, image);
                    }
                });
            }
        }
    });
}

fn shortcut(spec: &str) -> rune::Shortcut {
    spec.parse().expect("valid Campfire menu shortcut")
}

fn about_menu_item() -> rune::MenuItem<State> {
    #[cfg(target_os = "macos")]
    {
        rune::MenuItem::about("About Campfire", |s: &mut State, _| {
            s.set_about(true);
        })
        .id("about-campfire")
    }
    #[cfg(not(target_os = "macos"))]
    {
        rune::MenuItem::new("About Campfire", |s: &mut State, _| {
            s.set_about(true);
        })
        .id("about-campfire")
        .menu("Help")
        .menu_access_key('h')
        .access_key('a')
    }
}

fn file_menu_items() -> [rune::MenuItem<State>; 5] {
    [
        rune::MenuItem::new("Open Run History…", journey::open_run_history)
            .id("open-run-history")
            .menu("File")
            .menu_access_key('f')
            .access_key('o')
            .key_equivalent(shortcut("mod+o"))
            .keys_first(),
        rune::MenuItem::new("Export…", journey::open_export)
            .id("export-run")
            .menu("File")
            .access_key('e')
            .key_equivalent(shortcut("mod+shift+e"))
            .keys_first(),
        rune::MenuItem::separator().menu("File"),
        rune::MenuItem::new("Locate Game…", locate)
            .id("locate-game")
            .menu("File")
            .access_key('l'),
        rune::MenuItem::new("Capture & Recovery", |s: &mut State, _: &mut rune::Tx| {
            s.open_capture_recovery();
        })
        .id("capture-recovery")
        .menu("File")
        .access_key('c'),
    ]
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", about::BUILD_VERSION);
        return;
    }
    // The Dock can retain a placeholder after the bundle is rebuilt in place.
    #[cfg(target_os = "macos")]
    if let Err(error) = rune::set_app_icon(include_bytes!("../assets/Campfire.icns").as_slice()) {
        eprintln!("Could not set Campfire Dock icon: {error}");
    }
    let app = App::new(AppSpec {
        min_size: Some((840., 560.)),
        poll: Some(toast::poll),
        on_key: Some(history::key),
        ..AppSpec::new(
            about::window_title("Campfire"),
            (970., 690.),
            || State {
                deck: archive_root()
                    .map(|root| deck::Preference::load(root.join("deck-view")))
                    .unwrap_or_default(),
                ..State::default()
            },
            view,
        )
    });
    let app = app.menu_item(about_menu_item());
    let app = file_menu_items().into_iter().fold(app, App::menu_item);
    let app = app.chrome(rune::Chrome {
        full_size_content: false,
        ..Default::default()
    });
    let handle = app.handle();
    app.on_ready(move |_| {
        let (tx, rx) = mpsc::channel::<Job>();
        let h = handle.clone();
        std::thread::spawn(move || {
            let mut store = match Store::open_default() {
                Ok(v) => v,
                Err(e) => {
                    h.update(move |s, _| {
                        s.monitor = Some(format!("Could not open archive. {e:#}"))
                    });
                    return;
                }
            };
            let mut generation = 1;
            let watcher = records::watch(h.clone());
            let book = store.book.clone();
            let warning = !store.warnings.is_empty();
            h.update(move |s, _| {
                s.set_book(book);
                s.archive_warning = warning;
                s.tx = Some(tx);
            });
            refresh_game(&h, store.game.as_deref(), generation);
            records::request(&watcher, generation, store.game.as_deref(), &store.book);
            let mut last: Option<String> = None;
            let mut last_scan = None;
            let mut last_success = None;
            loop {
                match rx.recv_timeout(Duration::from_millis(600)) {
                    Ok(job) => {
                        let archived = matches!(job, Job::Archive(..));
                        let locating = matches!(job, Job::Locate(_));
                        let deleting = matches!(job, Job::Delete(_));
                        let collecting = matches!(job, Job::Collect(..));
                        let submitted = match &job {
                            Job::Note(id, text) => Some((id.clone(), text.clone())),
                            _ => None,
                        };
                        let mutates_book = matches!(
                            job,
                            Job::Collect(..)
                                | Job::Bookmark(..)
                                | Job::Note(..)
                                | Job::Archive(..)
                                | Job::Delete(..)
                                | Job::Recover(..)
                                | Job::Restore(..)
                        );
                        let mut reply = Reply::default();
                        let result = job.apply(&mut store, &mut reply);
                        if let Some(health) = &mut reply.health {
                            health.last_scan = last_scan.clone();
                            health.last_success = last_success.clone();
                            if let Some(warning) = &last {
                                health.warnings.push(warning.clone())
                            }
                        }
                        if locating && result.is_ok() {
                            generation += 1;
                            refresh_game(&h, store.game.as_deref(), generation);
                            last = None;
                            last_scan = None;
                            last_success = None;
                        }
                        if (locating || deleting) && result.is_ok() {
                            records::request(
                                &watcher,
                                generation,
                                store.game.as_deref(),
                                &store.book,
                            );
                        }
                        let book = (mutates_book && result.is_ok()).then(|| store.book.clone());
                        h.update(move |s, tx| {
                            let undo = if archived
                                && result.is_ok()
                                && let Some(ref next_book) = book
                            {
                                next_book
                                    .points
                                    .iter()
                                    .filter(|p| next_book.is_cleared(p) && !s.book.is_cleared(p))
                                    .map(|p| p.id.clone())
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            if let Some(book) = book {
                                s.set_book(book);
                            }
                            if let Some((id, record)) = reply.record
                                && let Some(page) = &mut s.journey
                                && page.id == id
                            {
                                page.open_record(record);
                            }
                            if collecting
                                && result.is_ok()
                                && let Some(page) = s.journey.take()
                            {
                                journey::jump(s, &page.id);
                            }
                            if let Some((id, text)) = submitted {
                                notes::complete(s, &id, &text, &result);
                            }
                            if s.note.is_none()
                                && s.journey.is_none()
                                && !s.selected.is_empty()
                                && s.history().selected.is_none_or(|p| p.id != s.selected)
                            {
                                s.select("");
                            }
                            toast::show(s, tx, result, undo);
                            if let Some(plan) = reply.plan {
                                s.clear_preview();
                                s.plan = Some(plan);
                            }
                            if let Some(health) = reply.health {
                                s.clear_preview();
                                s.health = Some(health);
                            }
                            s.busy = false;
                        });
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        if store.refresh_installation() {
                            generation += 1;
                            refresh_game(&h, store.game.as_deref(), generation);
                            records::request(
                                &watcher,
                                generation,
                                store.game.as_deref(),
                                &store.book,
                            );
                            last = None;
                            last_scan = None;
                            last_success = None;
                        }
                        if store.game.is_none() {
                            continue;
                        }
                        let old = store.book.points.len();
                        let msg = store
                            .scan()
                            .err()
                            .map(|e| format!("Capture warning. {e:#}"));
                        last_scan = Some(campfire_core::recovery::now());
                        if msg.is_none() {
                            last_success = last_scan.clone();
                        }
                        let changed_points = old != store.book.points.len();
                        if changed_points {
                            records::request(
                                &watcher,
                                generation,
                                store.game.as_deref(),
                                &store.book,
                            );
                        }
                        if last != msg || changed_points {
                            last = msg.clone();
                            let book = changed_points.then(|| store.book.clone());
                            h.update(move |s, _| {
                                s.monitor = msg;
                                if let Some(book) = book {
                                    s.set_book(book);
                                }
                            });
                        }
                    }
                }
            }
        });
    })
    .run();
}
