mod common;
use common::{settle, snapshot};
use gtk::{gdk, prelude::*};
use ritmiq_native::{
    assets::Fonts,
    shell::{
        Shell,
        model::{Panel, View},
    },
    theme::{self, Theme},
};
use std::{error::Error, path::PathBuf};

fn widgets(parent: &impl IsA<gtk::Widget>) -> Vec<gtk::Widget> {
    fn walk(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
        if !w.is_visible() {
            return;
        }
        out.push(w.clone());
        let mut next = w.first_child();
        while let Some(c) = next {
            walk(&c, out);
            next = c.next_sibling();
        }
    }
    let mut list = Vec::new();
    walk(parent.as_ref(), &mut list);
    list
}

fn get<T: IsA<gtk::Widget>>(parent: &impl IsA<gtk::Widget>, class: &str) -> T {
    widgets(parent)
        .into_iter()
        .filter(|w| w.has_css_class(class))
        .find_map(|w| w.downcast::<T>().ok())
        .unwrap_or_else(|| panic!("Falta {class}"))
}

fn click(parent: &impl IsA<gtk::Widget>, name: &str) {
    let buttons = widgets(parent)
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Button>().ok());
    let b = buttons
        .filter(|b| b.is_sensitive())
        .find(|b| {
            b.tooltip_text().as_deref() == Some(name)
                || b.label().as_deref() == Some(name)
                || widgets(b).iter().any(|w| {
                    w.downcast_ref::<gtk::Label>()
                        .is_some_and(|l| l.text() == name)
                })
        })
        .unwrap_or_else(|| panic!("Falta el botón {name}"));
    b.emit_clicked();
}

fn rows(s: &Shell, class: &str) -> usize {
    widgets(&s.main)
        .iter()
        .filter(|w| w.has_css_class(class))
        .count()
}

fn select_all(s: &Shell) {
    let consumed = s.keys.emit_by_name::<bool>(
        "key-pressed",
        &[&gdk::Key::a, &0u32, &gdk::ModifierType::CONTROL_MASK],
    );
    assert!(consumed);
}

fn popover(s: &Shell, caption: &str, action: &str) {
    let menu = widgets(&s.main)
        .into_iter()
        .find(|w| w.tooltip_text().as_deref() == Some(caption))
        .expect("Menú ausente")
        .downcast::<gtk::MenuButton>()
        .unwrap();
    menu.popup();
    let pop = menu.popover().expect("Menú sin contenido");
    click(&pop, action);
}

fn confirm() {
    let window = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .find(|w| w.is_modal())
        .expect("Falta confirmación");
    get::<gtk::Button>(&window, "danger").emit_clicked();
}

fn exercise(s: &std::rc::Rc<Shell>) {
    click(&s.main, "Buscar en biblioteca");
    let search = get::<gtk::Entry>(&s.main, "search");
    search.set_text("cafe");
    assert_eq!(rows(s, "library-line"), 1);
    search.set_text("");
    let sort = get::<gtk::DropDown>(&s.main, "sort");
    sort.set_selected(1);
    assert_eq!(
        get::<gtk::Label>(&s.main, "entry-title").text(),
        "Café de domingo"
    );
    sort.set_selected(2);
    sort.set_selected(0);
    click(&s.main, "Buscar en biblioteca");
    click(&s.main, "Nueva playlist");
    let title = get::<gtk::Entry>(&s.main, "list-name");
    title.set_text("Favoritas");
    click(&s.main, "Guardar");
    assert_eq!(rows(s, "error"), 1);
    title.set_text("Prueba local");
    click(&s.main, "Guardar");
    assert_eq!(rows(s, "song"), 0);
    click(&s.main, "Añadir canciones");
    click(&s.main, "Añadir Bruma");
    click(&s.main, "Añadir Mapa nocturno");
    click(&s.main, "Atrás");
    assert_eq!(rows(s, "song"), 2);
    popover(s, "Opciones de Bruma", "Bajar una posición");
    click(&s.main, "Reproducir playlist");
    assert_eq!(s.position().0, Some(0));
    s.toggle_play();
    popover(
        s,
        "Más opciones de la playlist",
        "Renombrar o cambiar portada",
    );
    get::<gtk::Entry>(&s.main, "list-name").set_text("Renombrada");
    click(&s.main, "Guardar");
    assert_eq!(
        get::<gtk::Label>(&s.main, "playlist-title").text(),
        "Renombrada"
    );
    popover(s, "Opciones de Bruma", "Quitar de esta playlist");
    confirm();
    assert_eq!(rows(s, "song"), 1);
    popover(s, "Más opciones de la playlist", "Eliminar playlist");
    confirm();
    assert_eq!(rows(s, "library-line"), 9);
    click(&s.main, "Descargados");
    click(&s.main, "Seleccionar");
    select_all(s);
    assert_eq!(rows(s, "marked"), 16);
    click(&s.main, "Quitar descargas de muestra");
    assert_eq!(rows(s, "song"), 0);
    click(&s.main, "Canciones");
    assert_eq!(rows(s, "song"), 48);
    click(&s.main, "Seleccionar");
    let first = widgets(&s.main)
        .into_iter()
        .find_map(|w| w.downcast::<gtk::CheckButton>().ok())
        .unwrap();
    first.set_active(true);
    assert_eq!(rows(s, "marked"), 1);
    click(&s.main, "Añadir a otra playlist");
    click(&s.main, "Sin canciones");
    s.navigate(View::Playlist(8));
    assert_eq!(rows(s, "song"), 1);
    s.navigate(View::Playlist(1));
    get::<gtk::Entry>(&s.main, "playlist-search").set_text("atlas sur");
    assert_eq!(rows(s, "song"), 6);
    click(&s.main, "Seleccionar canciones");
    select_all(s);
    assert_eq!(rows(s, "marked"), 6);
    click(&s.main, "Reproducir selección");
    assert_eq!(s.position().0, Some(0));
    assert!(s.keys.emit_by_name::<bool>(
        "key-pressed",
        &[&gdk::Key::Right, &0u32, &gdk::ModifierType::empty()]
    ));
    assert_eq!(s.position().0, Some(8));
    s.toggle_play();
    popover(s, "Opciones de Mapa nocturno", "Ver álbum");
    click(&s.main, "Guardar como playlist");
    assert_eq!(rows(s, "song"), 6);
    s.back();
    click(&s.main, "Abrir playlist");
    assert_eq!(rows(s, "song"), 6);
    s.navigate(View::Library);
    assert_eq!(rows(s, "library-line"), 10);
    println!(
        "Filtros, orden, alta, cambio de nombre, orden de pistas, confirmaciones, selección y guardado: OK"
    );
}

fn main() -> Result<(), Box<dyn Error>> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Falta carpeta de salida")?,
    );
    let quick = std::env::args().any(|a| a == "--quick");
    gtk::init()?;
    gtk::Settings::default()
        .unwrap()
        .set_gtk_cursor_blink(false);
    let _fonts = Fonts::load()?;
    theme::install()?;
    for (width, height) in [
        (934, 1000),
        (1680, 680),
        (940, 560),
        (1920, 1080),
        (2560, 1440),
    ] {
        if quick && width != 934 {
            continue;
        }
        let s = Shell::build();
        theme::reduce_motion(&s.root, true);
        s.root.set_size_request(width, height);
        let window = gtk::Window::builder()
            .decorated(false)
            .child(&s.root)
            .default_width(width)
            .default_height(height)
            .build();
        window.present();
        settle(&s.root);
        let save = |mode: &str, id: &str| -> Result<(), Box<dyn Error>> {
            let dir = out.join(mode).join(format!("{width}x{height}"));
            std::fs::create_dir_all(&dir)?;
            settle(&s.root);
            assert_eq!((s.root.width(), s.root.height()), (width, height));
            let adj = s.main.hadjustment();
            assert!(
                adj.upper() <= adj.page_size() + 1.0,
                "{id} {width} desbordamiento: {} / {}",
                adj.upper(),
                adj.page_size()
            );
            snapshot(&s.root, dir.join(format!("{id}.png")))?;
            Ok(())
        };
        click(&s.sidebar, "Biblioteca");
        assert_eq!(rows(&s, "library-line"), 9);
        save("dark", "library")?;
        theme::set(&s.root, Theme::Light);
        save("light", "library")?;
        theme::set(&s.root, Theme::Dark);
        click(&s.main, "Artistas");
        assert_eq!(rows(&s, "library-line"), 8);
        save("dark", "artists")?;
        click(&s.main, "Atlas Sur");
        save("dark", "artist")?;
        click(&s.main, "Abrir álbum Meridiano");
        assert_eq!(rows(&s, "album-song"), 6);
        save("dark", "album")?;
        theme::set(&s.root, Theme::Light);
        save("light", "album")?;
        theme::set(&s.root, Theme::Dark);
        click(&s.main, "Atrás");
        s.back();
        click(&s.main, "Descargados");
        assert_eq!(rows(&s, "song"), 16);
        save("dark", "saved")?;
        click(&s.sidebar, "Ruta nocturna");
        save("dark", "playlist")?;
        click(&s.main, "Seleccionar canciones");
        select_all(&s);
        assert_eq!(rows(&s, "marked"), 48);
        save("dark", "selection")?;
        if width == 934 {
            s.play(vec![0, 1], 0);
            s.toggle_play();
            s.toggle_panel(Panel::Artist);
            save("dark", "selection-narrow")?;
            assert_eq!(rows(&s, "marked"), 48);
            s.toggle_panel(Panel::Artist);
            s.navigate(View::Library);
            exercise(&s);
        }
        window.destroy();
        println!("Catálogo {width}×{height}: OK");
    }
    Ok(())
}
