//! Mica on Windows 11 22H2 and later: where the entry declares that the
//! system draws it, the main window asks for it and its base layer is
//! clear, so the material shows behind the rail; the card stays solid.
//! A ring cut out of the base takes Mica's solid fallback.
//! Under 暖纸, and where the system draws none, the window asks for no
//! backdrop and the base keeps its color. The declaration holds for the
//! whole process, so this binary holds this one test.

mod support;

use howl_ui::theme::{Palette, Theme};
use nsh_core::Command;
use nsh_core::desktop::{Backdrop, DesktopCommand};
use nsh_core::platform::Os;
use nsh_testing::Headless;
use support::drive::{Driver, packed, start_on, until};
use support::{config, invite, server};

/// The backdrop the app last asked the main window for: as it opened it,
/// or in a later change.
fn backdrop(app: &Headless) -> Option<Backdrop> {
    let mut main = None;
    let mut last = None;
    for (node, c) in app.screen().commands() {
        let Command::Desktop(d) = c else { continue };
        match &**d {
            DesktopCommand::OpenWindow(o) if o.options.id == "main" => {
                main = Some(*node);
                last = o.options.attributes.backdrop;
            }
            DesktopCommand::SetAttributes(a) if main == Some(*node) => {
                last = a.backdrop.or(last);
            }
            _ => {}
        }
    }
    last
}

/// The fill of the view with this id, as the screen draws it.
fn fill(app: &Headless, id: &str) -> Option<u32> {
    let style = app.screen().view_style(&format!("id:{id}")).unwrap();
    style.and_then(|s| s.background_color)
}

/// The view with this id draws no fill: what is under it shows.
fn clear(app: &Headless, id: &str) -> bool {
    fill(app, id).is_none_or(|c| c & 0xff == 0)
}

/// The app on Windows in the servers' view.
fn windows_app(dir: &std::path::Path) -> Driver {
    let (addr, key) = server();
    let mut app = start_on(Os::Windows, config(dir, addr, key, Some(invite(addr))));
    app.wait_id("id:rail");
    app
}

/// The base shows `p`'s rail color, under a card of `p`'s window color.
fn solid_base(app: &Headless, p: &Palette) -> bool {
    backdrop(app) == Some(Backdrop::None)
        && fill(app, "rail") == Some(packed(p.surface_rail))
        && fill(app, "card") == Some(packed(p.surface_window))
        && fill(app, "dock-avatar") == Some(packed(p.surface_rail))
}

#[test]
fn the_base_shows_mica_where_the_system_draws_it_but_under_warm_paper() {
    let dirs = tempfile::tempdir().unwrap();
    let light = Theme::Light.palette();

    let app = windows_app(&dirs.path().join("before"));
    assert!(
        solid_base(&app, &light),
        "no backdrop before the declaration"
    );
    drop(app);

    howl_desktop::use_system_backdrop();
    let mut app = windows_app(&dirs.path().join("after"));
    until(&mut app, "Mica", |a| backdrop(a) == Some(Backdrop::Window));
    assert!(clear(&app, "rail"));
    // The avatar's ring stays close to the material it is cut out of.
    assert_eq!(fill(&app, "dock-avatar"), Some(packed(light.surface_mica)));
    assert_eq!(fill(&app, "card"), Some(packed(light.surface_window)));

    app.press("id:settings").unwrap();
    app.press("role:tab[外观]").unwrap();
    app.press("role:radio[暖纸]").unwrap();
    let warm = Theme::Warm.palette();
    until(&mut app, "the paper base", |a| solid_base(a, &warm));
    app.press("role:radio[清透]").unwrap();
    until(&mut app, "Mica again", |a| {
        backdrop(a) == Some(Backdrop::Window) && clear(a, "rail")
    });
}
