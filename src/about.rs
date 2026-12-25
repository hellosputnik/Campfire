use crate::{Button, El, FIRE, State, Style, col, el, icon, line, row};
use rune::Color;

pub const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD_VERSION: &str = env!("CAMPFIRE_BUILD_VERSION");

pub fn is_dev_version(version: &str) -> bool {
    let without_build = version.split('+').next().unwrap_or(version);
    let Some((_, prerelease)) = without_build.split_once('-') else {
        return false;
    };
    prerelease.split('.').any(|part| part == "dev")
}

#[cfg(test)]
pub fn format_build_version(
    package_version: &str,
    git_commit: Option<&str>,
    dirty: bool,
) -> String {
    if !is_dev_version(package_version) {
        return package_version.to_owned();
    }
    match git_commit.filter(|commit| !commit.is_empty()) {
        Some(commit) if dirty => format!("{package_version}+{commit}.dirty"),
        Some(commit) => format!("{package_version}+{commit}"),
        None => package_version.to_owned(),
    }
}

pub fn window_title(base: &str) -> String {
    window_title_for(
        base,
        PACKAGE_VERSION,
        cfg!(any(target_os = "macos", target_os = "windows")),
    )
}

pub fn window_title_for(base: &str, package_version: &str, show_dev_suffix: bool) -> String {
    if !show_dev_suffix || !is_dev_version(package_version) {
        return base.to_owned();
    }
    let dev_version = package_version.split('+').next().unwrap_or(package_version);
    if base.is_empty() || base == "Campfire" {
        return format!("Campfire — {dev_version}");
    }
    if let Some(rest) = base.strip_prefix("Campfire — ") {
        if rest == dev_version || rest.starts_with(&format!("{dev_version} — ")) {
            return base.to_owned();
        }
        return format!("Campfire — {dev_version} — {rest}");
    }
    format!("{base} — {dev_version}")
}

pub fn designation_for(package_version: &str) -> Option<&'static str> {
    is_dev_version(package_version).then_some("Development build")
}

pub fn dialog(t: &Style) -> El {
    dialog_for(t, BUILD_VERSION, PACKAGE_VERSION)
}

pub fn dialog_for(t: &Style, build_version: &str, package_version: &str) -> El {
    let designation = designation_for(package_version);
    let version_line = format!("Version {build_version}");
    let mut card = col()
        .key("about-dialog")
        .role("dialog")
        .label("About Campfire")
        .modal(true, |s: &mut State| s.set_about(false))
        .w(380.)
        .padding(22.)
        .gap(12.)
        .fill(t.bg)
        .radius(10.)
        .border(1., t.rule)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.)
                .child(icon(&FIRE, 44.))
                .child(line("Campfire", 20., 700., t.ink)),
        )
        .child(
            line(version_line.clone(), 13.5, 550., t.ink)
                .key("about-version")
                .label(version_line)
                .w_full()
                .wrap_anywhere(),
        );
    if let Some(label) = designation {
        card = card.child(
            row().w_full().child(
                el().key("about-designation")
                    .label(label)
                    .px(10.)
                    .py(4.)
                    .radius(6.)
                    .fill(t.tile)
                    .border(1., t.rule)
                    .child(line(label, 12.5, 650., t.gold)),
            ),
        );
    }
    card = card
        .child(
            t.sub("Local checkpoint history for Slay the Spire.")
                .w_full()
                .wrap(),
        )
        .child(row().w_full().child(el().grow(1.)).child(t.button(
            "close-about",
            "Close",
            Button::Primary,
            |s| s.set_about(false),
        )));
    el().absolute(0., 0.)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.36))
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, AppSpec, State, view};
    use rune::{Env, Key, KeyEvent};

    fn click(rt: &mut rune::Runtime<State>, key: &str) {
        rt.try_click(key).unwrap();
        rt.frame(0.1);
    }

    #[test]
    fn build_version_keeps_stable_and_rc_exact_and_formats_dev_states() {
        assert_eq!(
            format_build_version("0.3.0", Some("7337395"), false),
            "0.3.0"
        );
        assert_eq!(
            format_build_version("0.3.0", Some("7337395"), true),
            "0.3.0"
        );
        assert_eq!(
            format_build_version("0.3.0-rc.1", Some("7337395"), false),
            "0.3.0-rc.1"
        );
        assert_eq!(
            format_build_version("0.3.0-rc.1", Some("7337395"), true),
            "0.3.0-rc.1"
        );
        assert_eq!(
            format_build_version("0.3.0-dev", Some("7337395"), false),
            "0.3.0-dev+7337395"
        );
        assert_eq!(
            format_build_version("0.3.0-dev", Some("7337395"), true),
            "0.3.0-dev+7337395.dirty"
        );
        assert_eq!(format_build_version("0.3.0-dev", None, false), "0.3.0-dev");
        assert_eq!(format_build_version("0.3.0-dev", None, true), "0.3.0-dev");
    }

    #[test]
    fn window_title_marks_dev_builds_on_desktop_and_preserves_context_and_stable_titles() {
        assert_eq!(
            window_title_for("Campfire", "0.3.0-dev", true),
            "Campfire — 0.3.0-dev"
        );
        assert_eq!(
            window_title_for("Campfire — Run timeline", "0.3.0-dev", true),
            "Campfire — 0.3.0-dev — Run timeline"
        );
        assert_eq!(
            window_title_for("Campfire — 0.3.0-dev", "0.3.0-dev", true),
            "Campfire — 0.3.0-dev"
        );
        assert_eq!(
            window_title_for("Run timeline", "0.3.0-dev", true),
            "Run timeline — 0.3.0-dev"
        );
        assert_eq!(window_title_for("Campfire", "0.3.0", true), "Campfire");
        assert_eq!(
            window_title_for("Campfire — Run timeline", "0.3.0", true),
            "Campfire — Run timeline"
        );
        assert_eq!(window_title_for("Campfire", "0.3.0-rc.1", true), "Campfire");
        assert_eq!(window_title_for("Campfire", "0.3.0-dev", false), "Campfire");
    }

    #[test]
    fn designation_only_applies_to_dev_builds() {
        assert_eq!(designation_for("0.3.0-dev"), Some("Development build"));
        assert_eq!(designation_for("0.3.0-rc.1"), None);
        assert_eq!(designation_for("0.3.0"), None);
    }

    #[test]
    fn about_dialog_matches_current_build_identity_and_dismisses_cleanly() {
        let dev = is_dev_version(PACKAGE_VERSION);
        if dev {
            assert!(BUILD_VERSION.starts_with(PACKAGE_VERSION));
            if cfg!(any(target_os = "macos", target_os = "windows")) {
                assert_eq!(
                    window_title("Campfire"),
                    format!("Campfire — {PACKAGE_VERSION}")
                );
            }
        } else {
            assert_eq!(BUILD_VERSION, PACKAGE_VERSION);
            assert_eq!(window_title("Campfire"), "Campfire");
        }

        let mut rt = App::new(AppSpec {
            on_key: Some(crate::history::key),
            ..AppSpec::new(window_title("Campfire"), (840., 560.), State::default, view)
        })
        .headless_runtime((840., 560.), Env::new(true, 1.));
        rt.state.about = true;
        rt.frame(0.);

        assert!(rt.find("about-dialog").is_some());
        assert!(rt.find("about-version").is_some());
        assert_eq!(rt.find("about-designation").is_some(), dev);
        assert!(rt.overflow_warnings().is_empty());

        let tree = format!("{:?}", rt.accessibility_tree());
        assert!(
            tree.contains(&format!("Version {BUILD_VERSION}")),
            "missing build version in accessibility tree: {tree}"
        );
        assert_eq!(tree.contains("Development build"), dev);

        click(&mut rt, "close-about");
        assert!(!rt.state.about);
        assert!(rt.find("about-dialog").is_none());

        rt.update(|s, _| s.about = true);
        rt.frame(0.2);
        assert!(rt.find("about-dialog").is_some());
        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(0.3);
        assert!(!rt.state.about);
        assert!(rt.find("about-dialog").is_none());
    }

    #[test]
    fn about_dialog_renders_dev_rc_and_stable_identities() {
        fn render_case(
            build_version: &'static str,
            package_version: &'static str,
            expect_dev: bool,
        ) {
            struct Case {
                build_version: &'static str,
                package_version: &'static str,
            }
            let mut rt = App::new(AppSpec::new(
                "Campfire",
                (840., 560.),
                || Case {
                    build_version: "",
                    package_version: "",
                },
                |case, cx| {
                    let t = Style::new(cx.system_dark());
                    dialog_for(&t, case.build_version, case.package_version)
                },
            ))
            .headless_runtime((840., 560.), Env::new(true, 1.));
            rt.state.build_version = build_version;
            rt.state.package_version = package_version;
            rt.frame(0.);
            assert!(rt.find("about-dialog").is_some());
            assert!(rt.find("about-version").is_some());
            assert_eq!(rt.find("about-designation").is_some(), expect_dev);
            assert!(rt.overflow_warnings().is_empty());
            let tree = format!("{:?}", rt.accessibility_tree());
            assert!(tree.contains(&format!("Version {build_version}")));
            assert_eq!(tree.contains("Development build"), expect_dev);
        }

        for (build_version, package_version, expect_dev) in [
            ("0.3.0-dev+7337395.dirty", "0.3.0-dev", true),
            ("0.3.0-dev+7337395", "0.3.0-dev", true),
            ("0.3.0-dev", "0.3.0-dev", true),
            ("0.3.0-rc.1", "0.3.0-rc.1", false),
            ("0.3.0", "0.3.0", false),
        ] {
            render_case(build_version, package_version, expect_dev);
        }
    }
}
