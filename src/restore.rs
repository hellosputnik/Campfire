use crate::{El, ScrollSpec, Style, col, floor, hero, line};
use campfire_core::recovery::Plan;

pub struct Health {
    pub last_scan: Option<String>,
    pub last_success: Option<String>,
    pub game: Option<std::path::PathBuf>,
    pub warnings: Vec<String>,
    pub copies: Vec<campfire_core::recovery::CopyInfo>,
}

pub fn browser(s: &crate::State, t: &Style, health: &Health) -> El {
    use crate::{Button, Job, row};
    let mut body = col().w_full().padding(20.).gap(10.).child(
        row()
            .w_full()
            .center_y()
            .child(line("Capture health", 20., 700., t.ink).grow(1.))
            .child(
                t.button("refresh-health", "Refresh", Button::Secondary, |s| {
                    s.send(Job::Health)
                }),
            ),
    );
    let latest = s
        .book
        .points
        .first()
        .map(|p| format!("{} · {}", floor(p), p.when()));
    let installation = health.game.as_ref().map(|p| p.display().to_string());
    for (label, value) in [
        ("Game", installation.as_deref().unwrap_or("Not located")),
        (
            "Last scan",
            health.last_scan.as_deref().unwrap_or("Waiting"),
        ),
        (
            "Last successful scan",
            health
                .last_success
                .as_deref()
                .unwrap_or("None this session"),
        ),
        (
            "Newest checkpoint",
            latest.as_deref().unwrap_or("No captures"),
        ),
    ] {
        body = body.child(t.sub(format!("{label}: {value}")).w_full().wrap_anywhere());
    }
    for warning in &health.warnings {
        body = body.child(line(warning, 13., 500., t.gold).w_full().wrap_anywhere());
    }
    body=body.child(t.divider()).child(line("Before restore",18.,650.,t.ink))
        .child(t.sub("Review one saved file to load it into both slots. A new recovery copy is made first.").w_full().wrap());
    if health.copies.is_empty() {
        body = body.child(t.sub("No recovery copies available."));
    }
    for (i, info) in health.copies.iter().enumerate() {
        let path = info.path();
        let label = path.file_name().unwrap().to_string_lossy();
        let stamp = if info.verified {
            "Verified"
        } else {
            "No original checksum"
        };
        let mut item = row()
            .w_full()
            .gap(8.)
            .center_y()
            .padding(10.)
            .radius(7.)
            .fill(t.tile)
            .child(
                col()
                    .grow(1.)
                    .w(0.)
                    .gap(5.)
                    .child(
                        line(label.to_string(), 14., 600., t.ink)
                            .w_full()
                            .wrap_anywhere(),
                    )
                    .child(t.sub(format!("{} · {stamp}", info.when)).w_full().wrap()),
            );
        if !s.missing_game {
            let source = campfire_core::recovery::Source::Copy(info.clone());
            item = item.child(t.button(
                &format!("review-copy-{i}"),
                "Review",
                Button::Secondary,
                move |s| s.send(Job::Preview(source.clone())),
            ));
        }
        body = body.child(item);
    }
    col()
        .key("health-panel")
        .w(0.)
        .grow(1.)
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body)
}

pub fn preview(t: &Style, plan: &Plan) -> El {
    let p = plan.point();
    let mut body = col()
        .w_full()
        .padding(24.)
        .gap(12.)
        .child(line("Review checkpoint", 22., 700., t.ink))
        .child(
            line(format!("{} · {}", hero(p), floor(p)), 17., 650., t.gold)
                .w_full()
                .wrap(),
        )
        .child(
            t.sub(format!(
                "{} / {} HP · {} gold · Seed {}",
                p.state["current_health"],
                p.state["max_health"],
                p.state["gold"],
                p.seed()
            ))
            .w_full()
            .wrap(),
        );
    if let Some(path) = plan.recovery_path() {
        body = body.child(
            t.sub(format!("Recovery copy: {}", path.display()))
                .w_full()
                .wrap_anywhere(),
        );
    } else {
        body = body.child(t.sub(p.when()));
    }
    body=body.child(t.divider())
        .child(line("Current save",16.,650.,t.ink))
        .child(t.sub(&plan.current).w_full().wrap())
        .child(t.sub(if plan.has_backup(){"Backup present"}else{"Backup will be created"}))
        .child(t.sub(format!("Target: {} and its .backUp",plan.dir().join(&p.name).display())).w_full().wrap_anywhere())
        .child(t.divider())
        .child(line("Quit Slay the Spire and wait for Steam sync. Both files will receive this checkpoint. Existing files are copied to Before restore.",14.,500.,t.ink).w_full().wrap());
    col()
        .key("review-load")
        .w(0.)
        .grow(1.)
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body)
}
