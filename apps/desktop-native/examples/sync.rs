mod common;
use common::{settle, snapshot};
use gtk::{glib, prelude::*};
use ritmiq_native::{
    assets::Fonts,
    audio,
    shell::{Shell, model::View},
    theme::{self, Theme},
};
use std::{error::Error, path::PathBuf};

fn find<T: IsA<gtk::Widget>>(parent: &impl IsA<gtk::Widget>, class: &str) -> Option<T> {
    if parent.has_css_class(class)
        && let Ok(v) = parent.clone().upcast::<gtk::Widget>().downcast::<T>()
    {
        return Some(v);
    }
    let mut child = parent.first_child();
    while let Some(c) = child {
        if let Some(item) = find(&c, class) {
            return Some(item);
        }
        child = c.next_sibling();
    }
    None
}

fn main() -> Result<(), Box<dyn Error>> {
    assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Falta carpeta de salida")?,
    );
    std::fs::create_dir_all(&out)?;
    gtk::init()?;
    audio::init()?;
    let _fonts = Fonts::load()?;
    theme::install()?;
    let db = glib::user_data_dir().join("ritmiq-native/library.sqlite3");
    assert!(!db.exists(), "La prueba requiere un perfil temporal vacío");
    for (width, height) in [(1280, 800), (934, 1000), (940, 560)] {
        let s = Shell::local();
        s.start_profile(vec![]);
        s.root.set_size_request(width, height);
        theme::reduce_motion(&s.root, true);
        let win = gtk::Window::builder()
            .decorated(false)
            .child(&s.root)
            .default_width(width)
            .default_height(height)
            .build();
        win.present();
        settle(&s.root);
        for (name, mode) in [("dark", Theme::Dark), ("light", Theme::Light)] {
            theme::set(&s.root, mode);
            settle(&s.root);
            assert!(s.main.hadjustment().upper() <= s.main.hadjustment().page_size() + 1.);
            let form = find::<gtk::Box>(&s.main, "account-form").unwrap();
            let bounds = form.compute_bounds(&s.root).unwrap();
            let split = if width < 1024 {
                width * 45 / 100
            } else {
                width / 2
            };
            let center = bounds.x() + bounds.width() / 2.;
            assert!(
                (center - ((split + width) as f32 / 2.)).abs() <= 2.,
                "El formulario está descentrado: {bounds:?}"
            );
            assert!(
                bounds.x() >= split as f32 && bounds.x() + bounds.width() <= width as f32,
                "{width} · {bounds:?}"
            );
            assert!(!s.footer.is_visible() && !s.sidebar.is_visible());
            snapshot(&s.root, out.join(format!("account-{name}-{width}.png")))?;
        }
        if width == 1280 {
            find::<gtk::Button>(&s.main, "access-submit")
                .unwrap()
                .emit_clicked();
            assert!(find::<gtk::Label>(&s.main, "access-error").is_some_and(|v| v.is_visible()));
            for class in ["access-register", "access-forgot"] {
                find::<gtk::Button>(&s.main, class).unwrap().emit_clicked();
                settle(&s.root);
                snapshot(&s.root, out.join(format!("{class}.png")))?;
                find::<gtk::Button>(&s.main, "access-back")
                    .unwrap()
                    .emit_clicked();
            }
            find::<gtk::Button>(&s.main, "local-link")
                .unwrap()
                .emit_clicked();
            assert!(s.footer.is_visible() && s.sidebar.is_visible());
            s.navigate(View::EditList(None, vec![]));
            find::<gtk::Entry>(&s.main, "list-name")
                .unwrap()
                .set_text("Persistencia local");
            find::<gtk::Button>(&s.main, "save-list")
                .unwrap()
                .emit_clicked();
        }
        s.navigate(View::Playlist(1));
        assert_eq!(
            find::<gtk::Label>(&s.main, "playlist-title")
                .unwrap()
                .text(),
            "Persistencia local"
        );
        s.close_profile();
        win.destroy();
    }
    assert!(db.is_file());
    println!("Inicio de sesión, temas y reapertura SQLite: OK");
    Ok(())
}
