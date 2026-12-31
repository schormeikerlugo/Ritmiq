use gtk::{gio, prelude::*};
use ritmiq_native::{assets, gallery, shell::Shell, theme};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("--licenses") {
        println!("{}", assets::LICENSES);
        return Ok(());
    }
    let catalogue = std::env::args().nth(1).as_deref() == Some("--gallery");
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
            } else {
                "Ritmiq Native · Vista previa sin audio"
            })
            .default_width(if catalogue { 1100 } else { 1280 })
            .default_height(840)
            .build();
        if catalogue {
            window.set_child(Some(&gallery::build().root));
        } else {
            let shell = Shell::build();
            window.set_child(Some(&shell.root));
            window.connect_destroy(move |_| shell.stop_clock());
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
