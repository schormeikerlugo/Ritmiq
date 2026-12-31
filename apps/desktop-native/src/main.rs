use gtk::{gio, prelude::*};
use ritmiq_native::{assets, gallery, shell::Shell, theme};

// Hyprland normally multiplies even a fully opaque GTK surface by the global
// desktop opacity. Override it for this process only, after the first commit.
fn opaque_window(window: &gtk::ApplicationWindow) {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return;
    }
    let weak = window.downgrade();
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
        if !weak.upgrade().is_some_and(|w| w.is_mapped()) {
            return;
        }
        gio::spawn_blocking(|| {
            let pid = std::process::id();
            // Both installations use the Hyprland Lua dispatcher. Only the
            // numeric PID and fixed property names enter the expression.
            let batch = ["opacity", "opacity_inactive", "opacity_fullscreen"]
                .into_iter()
                .flat_map(|key| [key.to_string(), format!("{key}_override")])
                .map(|prop| format!(
                    r#"dispatch hl.dsp.window.set_prop({{window="pid:{pid}",prop="{prop}",value="1"}})"#
                ))
                .collect::<Vec<_>>()
                .join("; ");
            let result = std::process::Command::new("hyprctl")
                .args(["--batch", &batch])
                .output();
            if !result.is_ok_and(|r| {
                r.status.success()
                    && String::from_utf8_lossy(&r.stdout)
                        .split_whitespace()
                        .filter(|s| *s == "ok")
                        .count()
                        == 6
            }) {
                eprintln!("Hyprland no confirmó la opacidad de Ritmiq Native.");
            }
        });
    });
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args_os().nth(1);
    if mode.as_ref().is_some_and(|s| s == "--licenses") {
        println!("{}", assets::LICENSES);
        return Ok(());
    }
    let catalogue = mode.as_ref().is_some_and(|s| s == "--gallery");
    let demo = mode.as_ref().is_some_and(|s| s == "--demo");
    let paths = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect::<Vec<_>>();
    gtk::init()?;
    let _fonts = assets::Fonts::load()?;
    theme::install()?;
    let app = gtk::Application::builder()
        .application_id(if catalogue {
            "org.ritmiq.Native.Design"
        } else {
            "org.ritmiq.Native"
        })
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(if catalogue {
                "Ritmiq Native · Sistema de diseño"
            } else if demo {
                "Ritmiq Native · Muestra sin audio"
            } else {
                "Ritmiq Native"
            })
            .default_width(if catalogue { 1100 } else { 1280 })
            .default_height(840)
            .build();
        if catalogue {
            window.set_child(Some(&gallery::build().root));
        } else {
            let shell = if demo { Shell::build() } else { Shell::local() };
            window.set_child(Some(&shell.root));
            if !demo && let Err(e) = shell.enable_mpris() {
                eprintln!("MPRIS no disponible: {e}");
            }
            if !demo {
                shell.start_profile(paths.clone());
            }
            window.connect_destroy(move |_| shell.close_profile());
        }
        window.connect_realize(|win| {
            if let Some(surface) = win.surface().and_downcast::<gtk::gdk::Toplevel>() {
                surface.set_icon_list(&[assets::window_icon()]);
            }
        });
        window.connect_map(opaque_window);
        window.present();
    });
    if app.run_with_args(&["ritmiq-native"]) != gtk::glib::ExitCode::SUCCESS {
        return Err("GTK cerró con error".into());
    }
    Ok(())
}
