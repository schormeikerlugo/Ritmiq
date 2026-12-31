use gtk::{gio, prelude::*};
use ritmiq_native::{assets, gallery, theme};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("--licenses") {
        println!("{}", assets::LICENSES);
        return Ok(());
    }
    gtk::init()?;
    let _fonts = assets::Fonts::load()?;
    theme::install()?;
    let app = gtk::Application::builder()
        .application_id("org.ritmiq.Native.Design")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(|app| {
        let gallery = gallery::build();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Ritmiq Native · Sistema de diseño")
            .default_width(1100)
            .default_height(840)
            .child(&gallery.root)
            .build();
        window.connect_realize(|win| {
            if let Some(surface) = win.surface().and_downcast::<gtk::gdk::Toplevel>() {
                surface.set_icon_list(&[assets::window_icon()]);
            }
        });
        window.present();
    });
    if app.run() != gtk::glib::ExitCode::SUCCESS {
        return Err("GTK cerró con error".into());
    }
    Ok(())
}
