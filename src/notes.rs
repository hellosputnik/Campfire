use crate::{Button, El, Job, State, Style, TextEdit, col, el, line, row, text_input, type_};
use rune::{Color, PointerPress, PopupItem, PopupMenu, Tx};

pub fn with_menu(item: El, id: String, empty: bool, can_compare: bool) -> El {
    item.on_secondary_press(move |s: &mut State, press: PointerPress, tx: &mut Tx| {
        s.clear_preview();
        let title = if empty { "Add note…" } else { "Edit note…" };
        let mut menu = PopupMenu::new()
            .item(PopupItem::new("note", title).access_key('n'))
            .item(
                PopupItem::new("collection", "Edit Collection…")
                    .access_key('c')
                    .enabled(!s.busy && !s.is_modal_blocked()),
            )
            .separator()
            .item(PopupItem::new("pin", "Compare from here").access_key('f'));
        if can_compare {
            menu = menu.item(
                PopupItem::new("compare", "Compare with previous checkpoint").access_key('p'),
            );
        }
        let id = id.clone();
        tx.popup_menu(
            menu,
            press,
            move |s: &mut State, picked, tx: &mut Tx| match picked {
                Some("note") => begin(s, &id, tx),
                Some("collection") => crate::journey::open_collection_editor(s, &id, tx),
                Some("pin") => s.start_comparison(&id),
                Some("compare") => {
                    if let Some(from) = s.previous(&id).map(|p| p.id.clone()) {
                        s.start_comparison(&from);
                        s.choose_endpoint(&id);
                    }
                }
                _ => {}
            },
        )
    })
}

pub fn begin(s: &mut State, id: &str, tx: &mut Tx) {
    if let Some(p) = s.book.points.iter().find(|p| p.id == id) {
        let mut draft = TextEdit::new(s.book.label(p));
        draft.set_max_len(Some(100));
        s.end_comparison();
        s.select(id);
        s.note = Some(draft);
        tx.focus("note-text", false);
    }
}

fn save(s: &mut State) {
    if !s.busy
        && let Some(draft) = &s.note
    {
        let note = draft.text.trim();
        if s.book
            .points
            .iter()
            .any(|p| p.id == s.selected && s.book.label(p) != note)
        {
            s.note_error = None;
            s.send(Job::Note(s.selected.clone(), note.to_owned()));
            if !s.busy {
                s.note_error =
                    Some("Archive unavailable. Copy this note before restarting.".into());
            }
        } else {
            s.note = None;
        }
    }
}

pub fn complete(s: &mut State, id: &str, submitted: &str, result: &anyhow::Result<String>) {
    if s.selected != id || s.note.is_none() {
        return;
    }
    match result {
        Ok(_)
            if s.note
                .as_ref()
                .is_some_and(|draft| draft.text.trim() == submitted) =>
        {
            s.note = None
        }
        Ok(_) => (),
        Err(e) => s.note_error = Some(format!("Save failed: {e:#}")),
    }
}

pub fn editor(s: &State, draft: &TextEdit, t: &Style) -> El {
    let existing = s
        .book
        .points
        .iter()
        .any(|p| p.id == s.selected && !s.book.label(p).is_empty());
    let title = if existing { "Edit note" } else { "Add note" };
    let remove = existing && draft.text.trim().is_empty();
    let action = if remove { "Remove note" } else { "Save note" };
    el().absolute(0., 0.)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.36))
        .child(
            col()
                .key("note-editor")
                .role("dialog")
                .label(title)
                .modal(true, |s: &mut State| {
                    s.note = None;
                    s.clear_preview();
                })
                .w(400.)
                .padding(18.)
                .gap(14.)
                .fill(t.bg)
                .radius(10.)
                .border(1., t.rule)
                .child(line(title, 18., 650., t.ink))
                .child(if let Some(error) = &s.note_error {
                    line(error, 13., 500., t.gold).w_full().wrap_anywhere()
                } else {
                    el()
                })
                .child(
                    text_input(draft, type_::BODY)
                        .key("note-text")
                        .label("Checkpoint note")
                        .placeholder("Searchable note", t.secondary)
                        .color(t.ink)
                        .w_full()
                        .h(32.)
                        .px(9.)
                        .py(6.)
                        .radius(6.)
                        .fill(t.field)
                        .border(1., t.rule)
                        .on_edit_opt(|s: &mut State| s.note.as_mut())
                        .on_submit(|s: &mut State, _| save(s)),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.)
                        .center_y()
                        .child(
                            t.sub(format!("{}/100", draft.text.chars().count()))
                                .grow(1.),
                        )
                        .child(t.button("cancel-note", "Cancel", Button::Secondary, |s| {
                            s.note = None;
                            s.clear_preview();
                        }))
                        .child(t.button(
                            "save-note",
                            if s.busy { "Working…" } else { action },
                            if remove {
                                Button::Secondary
                            } else {
                                Button::Primary
                            },
                            save,
                        )),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, AppSpec, Point, view};
    use rune::{Env, Key, KeyEvent};
    #[test]
    fn notes_target_the_right_clicked_checkpoint() {
        for dark in [true, false] {
            let size = (840., 560.);
            let mut rt = App::new(AppSpec::new("Campfire", size, State::default, view))
                .headless_runtime(size, Env::new(dark, 1.));
            let (tx, rx) = std::sync::mpsc::channel();
            rt.state.tx = Some(tx);
            for id in ["first", "second"] {
                rt.state.book.points.push(Point {
                    id: id.into(),
                    name: "WATCHER.autosave".into(),
                    date: 0.,
                    digest: String::new(),
                    state: serde_json::json!({"floor_num":1,"cards":[],"relics":[]}),
                });
            }
            rt.frame(0.);
            assert!(rt.find("deck-first").is_some());
            assert!(rt.find("note-editor").is_none());
            let (folder_x, folder_y) = rt.find("open-folder").unwrap();
            let (archive_x, archive_y) = rt.find("clear").unwrap();
            let (restore_x, restore_y) = rt.find("restore").unwrap();
            assert!(folder_x < 150. && folder_x < archive_x && archive_x < restore_x);
            assert!(folder_y > 500. && folder_y == archive_y && archive_y == restore_y);
            rt.try_click("clear").unwrap();
            assert!(matches!(rx.try_recv(),Ok(Job::Archive(ids,false)) if ids==["first"]));
            rt.state.busy = false;
            rt.try_click("restore").unwrap();
            rt.frame(0.1);
            assert!(
                matches!(rx.try_recv(),Ok(Job::Preview(campfire_core::recovery::Source::Checkpoint(id))) if id=="first")
            );
            assert!(rt.find("confirm").is_none());
            rt.state.busy = false;
            rt.try_click("clear-visible").unwrap();
            rt.frame(0.1);
            assert!(rt.find("confirm").is_some());
            assert_eq!(rt.state.pending.as_ref().unwrap().ids.len(), 2);
            assert!(rt.overflow_warnings().is_empty());
            rt.try_click("cancel").unwrap();
            rt.frame(0.1);
            for cancel in [true, false] {
                let (x, y) = rt.find("second").unwrap();
                rt.secondary_down(x, y);
                rt.secondary_up(x, y);
                rt.frame(0.1);
                rt.resolve_popup(Some("note")).unwrap();
                rt.frame(0.1);
                assert!(rt.find("note-text").is_some());
                rt.key(KeyEvent::from(Key::Text("Heart practice".into())));
                rt.frame(0.1);
                assert_eq!(rt.state.note.as_ref().unwrap().text, "Heart practice");
                assert!(rt.overflow_warnings().is_empty());
                if cancel {
                    rt.try_click("cancel-note").unwrap();
                    assert!(rx.try_recv().is_err());
                } else {
                    rt.key(KeyEvent::from(Key::Enter));
                    rt.frame(0.1);
                    assert!(rt.find("note-editor").is_some());
                    rt.update(|s, _| {
                        complete(
                            s,
                            "second",
                            "Heart practice",
                            &Err(anyhow::anyhow!("disk full")),
                        );
                        s.busy = false;
                    });
                    rt.frame(0.1);
                    assert_eq!(rt.state.note.as_ref().unwrap().text, "Heart practice");
                    assert!(
                        rt.state
                            .note_error
                            .as_deref()
                            .unwrap()
                            .contains("disk full")
                    );
                    assert!(matches!(rx.try_recv(), Ok(Job::Note(..))));
                    rt.try_click("save-note").unwrap();
                    rt.update(|s, _| {
                        complete(s, "second", "Heart practice", &Ok("saved".into()));
                        s.busy = false;
                    });
                }
                rt.frame(0.1);
                assert!(rt.find("note-editor").is_none());
            }
            assert!(
                matches!(rx.try_recv(),Ok(Job::Note(id,note)) if id=="second" && note=="Heart practice")
            );
            rt.try_click("bin").unwrap();
            rt.frame(0.1);
            assert!(rt.state.cleared);
            rt.try_click("history").unwrap();
            rt.frame(0.1);
            assert!(!rt.state.cleared);
            assert!(rt.find("filter-All").is_some());
            rt.try_click("characters").unwrap();
            rt.frame(0.1);
            assert!(rt.find("filter-All").is_none());
            rt.try_click("characters").unwrap();
            rt.frame(0.1);
            assert!(rt.find("filter-All").is_some());
        }
    }
}
