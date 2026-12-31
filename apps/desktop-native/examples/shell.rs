mod common;
use common::{settle, snapshot};
use gtk::{gdk, prelude::*};
use ritmiq_native::{
    assets::Fonts,
    layout,
    shell::{
        Shell,
        model::{Panel, View},
    },
    theme::{self, Theme},
};
use std::{error::Error, path::PathBuf};

fn bounds(w: &impl IsA<gtk::Widget>, s: &Shell) -> [i32; 4] {
    let b = w.compute_bounds(&s.root).unwrap();
    [b.x(), b.y(), b.width(), b.height()].map(|v| v.round() as i32)
}

fn key(s: &Shell, key: gdk::Key) {
    let consumed = s
        .keys
        .emit_by_name::<bool>("key-pressed", &[&key, &0u32, &gdk::ModifierType::empty()]);
    assert!(consumed);
}

fn find(widget: &gtk::Widget, class: &str) -> Option<gtk::Widget> {
    if widget.has_css_class(class) {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(found) = find(&c, class) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn interactions(dir: PathBuf) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(&dir)?;
    let s = Shell::build();
    let window = gtk::Window::builder()
        .decorated(false)
        .child(&s.root)
        .default_width(1280)
        .default_height(720)
        .build();
    window.present();
    settle(&s.root);
    let wait = |ms| {
        gtk::glib::MainContext::default().block_on(gtk::glib::timeout_future(
            std::time::Duration::from_millis(ms),
        ));
        settle(&s.root);
    };
    let get = |class| find(s.root.upcast_ref(), class).unwrap_or_else(|| panic!("Falta {class}"));
    let [_, _, w, h] = bounds(&get("avatar"), &s);
    assert_eq!((w, h), (36, 36));
    assert!(s.root.has_css_class("motion"));
    wait(450);
    snapshot(&s.root, dir.join("start.png"))?;
    wait(650);
    snapshot(&s.root, dir.join("pulse.png"))?;
    let tile = get("tile-play");
    let side = get("side-play");
    for (button, size) in [(&tile, 30), (&side, 24)] {
        assert_eq!((button.width(), button.height()), (size, size));
    }
    for class in [
        "list-link",
        "play-all",
        "music-card",
        "side-play",
        "tile-play",
    ] {
        get(class).set_state_flags(gtk::StateFlags::PRELIGHT, false);
    }
    tile.parent()
        .unwrap()
        .ancestor(gtk::Button::static_type())
        .unwrap()
        .set_state_flags(gtk::StateFlags::PRELIGHT, false);
    wait(360);
    snapshot(&s.root, dir.join("hover.png"))?;
    theme::reduce_motion(&s.root, true);
    wait(320);
    snapshot(&s.root, dir.join("reduced.png"))?;
    wait(410);
    snapshot(&s.root, dir.join("still.png"))?;
    theme::reduce_motion(&s.root, false);
    wait(3700);
    assert!(!get("fulfilled").has_css_class("burst"));
    assert!(!get("month").has_css_class("burst"));
    let begin = std::time::Instant::now();
    s.navigate(View::Playlist(1));
    let ready = begin.elapsed();
    assert!(get("playlist-title").is_mapped());
    assert!(!get("previous-page").can_target());
    settle(&s.root);
    let initial = get("previous-page").opacity();
    wait(45);
    let mid = get("previous-page").opacity();
    assert!(mid < initial && mid > 0.);
    snapshot(&s.root, dir.join("playlist-mid.png"))?;
    wait(190);
    assert!(find(s.root.upcast_ref(), "previous-page").is_none());
    snapshot(&s.root, dir.join("playlist-end.png"))?;
    println!("Playlist montada en {ready:?}, opacidad anterior {initial:.2} → {mid:.2} → 0");
    s.navigate(View::Library);
    s.navigate(View::Playlist(2));
    assert!(get("previous-page").next_sibling().is_none());
    theme::reduce_motion(&s.root, true);
    assert!(find(s.root.upcast_ref(), "previous-page").is_none());
    s.navigate(View::Home);
    assert!(find(s.root.upcast_ref(), "previous-page").is_none());
    window.destroy();
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Falta carpeta de salida")?,
    );
    let quick = std::env::args().any(|arg| arg == "--quick");
    gtk::init()?;
    gtk::Settings::default()
        .unwrap()
        .set_gtk_cursor_blink(false);
    let _fonts = Fonts::load()?;
    theme::install()?;
    if std::env::args().any(|arg| arg == "--interaction") {
        return interactions(dir);
    }
    let mut records = Vec::new();
    for (width, height) in [
        (934, 1000),
        (1680, 680),
        (940, 560),
        (1920, 1080),
        (2560, 1440),
    ] {
        if quick && ![934, 1680].contains(&width) {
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
        let mut save = |mode: &str, id: &str| -> Result<(), Box<dyn Error>> {
            let folder = dir.join(mode).join(format!("{width}x{height}"));
            std::fs::create_dir_all(&folder)?;
            settle(&s.root);
            assert_eq!((s.root.width(), s.root.height()), (width, height));
            let mut geometry = vec![
                ("sidebar", bounds(&s.sidebar, &s)),
                ("bar", bounds(&s.bar, &s)),
                ("search", bounds(&s.search, &s)),
                ("main", bounds(&s.main, &s)),
                ("player", bounds(&s.footer, &s)),
                ("queue", bounds(&s.queue, &s)),
                ("panel", bounds(&s.detail, &s)),
            ];
            for class in ["play", "seek", "volume"] {
                let control = find(s.footer.upcast_ref(), class).unwrap();
                geometry.push((class, bounds(&control, &s)));
            }
            for (name, [x, y, w, h]) in &geometry {
                assert!(
                    *x >= 0 && *y >= 0 && x + w <= width && y + h <= height,
                    "{width} {id}: {name} fuera de la ventana: {geometry:?}"
                );
            }
            let [x, y, w, h] = bounds(&s.footer, &s);
            assert_eq!(
                (x, y, w, h),
                (
                    8,
                    height - layout::player_height(height),
                    width - 16,
                    layout::player_height(height)
                )
            );
            assert!(s.main.width() >= layout::MIN_CENTER);
            if id == "home" {
                assert_eq!(bounds(&s.bar, &s), [256, 8, width - 280, 56]);
            }
            if id == "both" {
                assert_eq!(s.queue.width(), if width < 1440 { 0 } else { 340 });
                assert_eq!(s.detail.width(), 380);
            }
            let boxes = geometry
                .iter()
                .filter(|(_, r)| r[2] > 0)
                .map(|(key, r)| format!(r#""{key}":{{"rect":{r:?}}}"#))
                .collect::<Vec<_>>()
                .join(",");
            records.push(format!(
                r#"{{"filename":"{mode}/{width}x{height}/{id}.png","boxes":{{{boxes}}}}}"#
            ));
            snapshot(&s.root, folder.join(format!("{id}.png")))?;
            Ok(())
        };
        save("dark", "home")?;
        if !quick {
            theme::set(&s.root, Theme::Light);
            save("light", "home")?;
            theme::set(&s.root, Theme::Dark);
        }
        s.navigate(View::Playlist(1));
        s.play((0..48).collect(), 0);
        s.seek(74);
        key(&s, gdk::Key::space);
        assert_eq!(s.position(), (Some(0), 74, false));
        save("dark", "paused")?;
        s.toggle_panel(Panel::Queue);
        save("dark", "queue")?;
        s.toggle_panel(Panel::Artist);
        save("dark", "both")?;
        if !quick {
            if width >= 1440 {
                s.toggle_panel(Panel::Queue);
            }
            s.toggle_panel(Panel::Lyrics);
            settle(&s.root);
            save("dark", "lyrics")?;
            let active = find(s.detail.upcast_ref(), "active-line").expect("Línea activa");
            let [_, y, _, h] = bounds(&active, &s);
            assert!(
                y >= 68 && y + h < height - layout::player_height(height),
                "Letra no visible a y={y}"
            );
            key(&s, gdk::Key::Escape);
            if width < 1440 {
                key(&s, gdk::Key::Escape);
            }
            key(&s, gdk::Key::Right);
            assert_eq!(s.position(), (Some(1), 0, true));
            key(&s, gdk::Key::Left);
            key(&s, gdk::Key::space);
            assert_eq!(s.position(), (Some(0), 0, false));
            key(&s, gdk::Key::m);
            let volume = find(s.footer.upcast_ref(), "volume")
                .unwrap()
                .downcast::<gtk::Scale>()
                .unwrap();
            assert_eq!(volume.value(), 0.0);
            key(&s, gdk::Key::m);
            assert_eq!(volume.value(), 75.0);
            key(&s, gdk::Key::Up);
            assert_eq!(volume.value(), 80.0);
            key(&s, gdk::Key::Down);
            assert!(s.keys.emit_by_name::<bool>(
                "key-pressed",
                &[&gdk::Key::k, &0u32, &gdk::ModifierType::CONTROL_MASK]
            ));
            assert!(
                gtk::prelude::GtkWindowExt::focus(&window)
                    .unwrap()
                    .is_ancestor(&s.search)
            );
            s.search.set_text("Atlas Sur");
            save("dark", "search")?;
            key(&s, gdk::Key::Escape);
            assert!(s.search.text().is_empty());
            s.navigate(View::Settings);
            save("dark", "settings")?;
        }
        println!("Ventana {width}×{height}: OK");
        window.destroy();
    }
    // Test the transitions on both sides of the breakpoints, including
    // intermediate widths not in the reference image matrix.
    if !quick {
        for width in [1079, 1080, 1152, 1310, 1439, 1440] {
            for height in [720, 721] {
                let s = Shell::build();
                theme::reduce_motion(&s.root, true);
                s.root.set_size_request(width, height);
                let window = gtk::Window::builder()
                    .decorated(false)
                    .child(&s.root)
                    .default_width(width)
                    .default_height(height)
                    .build();
                s.play(vec![0, 1, 2], 0);
                s.toggle_play();
                s.toggle_panel(Panel::Queue);
                s.toggle_panel(Panel::Artist);
                window.present();
                settle(&s.root);
                settle(&s.root);
                assert_eq!(bounds(&s.footer, &s)[2], width - 16, "{width}×{height}");
                assert!(s.main.width() >= layout::MIN_CENTER);
                let control = find(s.footer.upcast_ref(), "play")
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap();
                control.emit_clicked();
                assert!(s.position().2);
                control.emit_clicked();
                assert!(!s.position().2);
                println!("Cambio de disposición {width}×{height}: OK");
                window.destroy();
            }
        }
    }
    std::fs::write(
        dir.join("manifest.json"),
        format!("{{\"records\":[{}]}}", records.join(",\n")),
    )?;
    Ok(())
}
