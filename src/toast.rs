use crate::{Button, Point, State, Style, line};
use rune::{Color, Curve, Easing, El, Icon, Transition, Tx, icon, row};

static CHECK: Icon = Icon {
    name: "success",
    view: 24.,
    body: r#"<path fill="currentColor" fill-rule="evenodd" d="M12 1a11 11 0 1 0 0 22 11 11 0 1 0 0-22ZM5.5 12.5l4.5 4.5 8.5-9-1.6-1.5-7 7.3-2.9-2.9Z"/>"#,
};

pub struct Toast {
    message: String,
    until: Option<f64>,
    undo: Vec<String>,
}

pub fn loaded(p: &Point) -> String {
    let st = &p.state;
    format!(
        "Loaded Floor {} · {}/{} HP",
        st["floor_num"], st["current_health"], st["max_health"]
    )
}

pub fn show(s: &mut State, tx: &mut Tx, result: anyhow::Result<String>, undo: Vec<String>) {
    s.toast = match result {
        Ok(message) if message.is_empty() => None,
        Ok(message) => {
            let until = tx.clock() + if undo.is_empty() { 2. } else { 5. };
            tx.wake_at(until);
            Some(Toast {
                message,
                until: Some(until),
                undo,
            })
        }
        Err(e) => Some(Toast {
            message: format!("{e:#}"),
            until: None,
            undo: Vec::new(),
        }),
    };
    tx.animated();
}

pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    if let Some(until) = s.toast.as_ref().and_then(|t| t.until) {
        if now >= until {
            s.toast = None;
            tx.animated();
            return true;
        }
        tx.wake_at(until);
    }
    false
}

pub fn overlay(root: El, s: &State, t: &Style, (width, height): (f32, f32)) -> El {
    let Some(toast) = &s.toast else { return root };
    let left = crate::SIDEBAR_WIDTH + crate::DIVIDER_WIDTH;
    let detail_width = width - left;
    let success = toast.until.is_some();
    let mut panel = row()
        .key("toast")
        .role(if success { "status" } else { "alert" })
        .label(toast.message.clone())
        .center_y()
        .gap(8.)
        .px(16.)
        .py(10.)
        .fill(t.tile)
        .border(1., t.rule)
        .radius(if success { 20. } else { 10. })
        .shadow(2., 5., Color::BLACK.alpha(0.15));
    if success {
        panel = panel.child(icon(&CHECK, 18.).color(t.upgrade)).child(line(
            &toast.message,
            14.,
            550.,
            t.ink,
        ));
        if !toast.undo.is_empty() {
            panel = panel
                .py(5.)
                .child(t.button("undo-archive", "Undo", Button::Quiet, |s| {
                    if let Some(toast) = s.toast.take()
                        && !toast.undo.is_empty()
                    {
                        s.send(crate::Job::Recover(toast.undo));
                    }
                }));
        }
    } else {
        panel = panel
            .w(detail_width.min(660.) - 40.)
            .child(
                line(&toast.message, 14., 500., t.ink)
                    .grow(1.)
                    .w(0.)
                    .wrap_anywhere(),
            )
            .child(
                t.button("dismiss-error", "Dismiss", Button::Secondary, |s| {
                    s.toast = None
                }),
            );
    }
    root.child(
        row()
            .absolute(left, 0.)
            .w(detail_width)
            .h(height - 66.)
            .center()
            .items_end()
            .transition(Transition::opacity())
            .transition_motion(
                Curve::tween(0.15, Easing::EASE_IN_OUT),
                Curve::tween(0.15, Easing::EASE_OUT),
            )
            .child(panel),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{App, AppSpec, Env};

    #[test]
    fn toast_timing_and_layout() {
        for (size, dark) in [
            ((840., 560.), true),
            ((840., 560.), false),
            ((970., 690.), true),
            ((1280., 800.), false),
        ] {
            let mut rt = App::new(AppSpec {
                poll: Some(poll),
                ..AppSpec::new("Campfire", size, State::default, crate::view)
            })
            .headless_runtime(size, Env::new(dark, 1.));
            rt.frame(0.);
            rt.update(|s, tx| {
                let p = Point {
                    id: "test".into(),
                    name: "WATCHER.autosave".into(),
                    date: 0.,
                    digest: String::new(),
                    state: serde_json::json!({"floor_num":34,"current_health":53,"max_health":72}),
                };
                assert_eq!(loaded(&p), "Loaded Floor 34 · 53/72 HP");
                show(s, tx, Ok(loaded(&p)), vec![]);
                s.book.points.push(p);
            });
            rt.frame(0.06);
            let ([x, y, w, h], alpha) = rt.presented("toast").unwrap();
            let ([left, _, width, _], _) = rt.presented("deck-test").unwrap();
            let center = left + width / 2.;
            assert!(
                (x + w / 2. - center).abs() < 1. && (y + h - (size.1 - 66.)).abs() < 1.,
                "{x} {y} {w} {h}"
            );
            assert!(alpha > 0. && alpha < 1., "{alpha}");
            rt.frame(0.2);
            assert_eq!(rt.presented("toast").unwrap().1, 1.);
            for _ in 0..10 {
                rt.frame(0.1);
            }
            rt.update(|s, tx| show(s, tx, Ok("Note saved".into()), vec![]));
            for _ in 0..17 {
                rt.frame(0.1);
            }
            assert!(rt.state.toast.is_some());
            for _ in 0..7 {
                rt.frame(0.1);
            }
            assert!(rt.presented("toast").is_none());
            rt.update(|s, tx| {
                show(
                    s,
                    tx,
                    Err(anyhow::anyhow!("Save changed during restore")),
                    vec![],
                )
            });
            for _ in 0..25 {
                rt.frame(0.1);
            }
            let ([x, _, w, _], _) = rt.presented("toast").unwrap();
            assert!((x + w / 2. - center).abs() < 1. && x > left && x + w < size.0);
            rt.try_click("dismiss-error").unwrap();
            rt.frame(0.2);
            assert!(rt.state.toast.is_none());
            assert!(rt.overflow_warnings().is_empty());
        }
    }
}
