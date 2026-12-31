use gtk::{gio, prelude::*};
use ritmiq_native::{assets, audio, gallery, shell::Shell, theme};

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
    if !catalogue && !demo {
        audio::init()?;
    }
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
            if !demo && !paths.is_empty() {
                shell.open_files(paths.clone());
            }
            window.connect_destroy(move |_| shell.shutdown());
        }
        window.connect_realize(|win| {
            if let Some(surface) = win.surface().and_downcast::<gtk::gdk::Toplevel>() {
                surface.set_icon_list(&[assets::window_icon()]);
            }
        });
        window.present();
    });
    if app.run_with_args(&["ritmiq-native"]) != gtk::glib::ExitCode::SUCCESS {
        return Err("GTK cerró con error".into());
    }
    Ok(())
}
