use crate::{El, ScrollSpec, Style, col, floor, hero, line};
use campfire_core::recovery::Plan;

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
