use gtk::{glib, graphene, gsk, prelude::*};
use ritmiq_native::{
    activity::{Metric, pair},
    assets::{Fonts, Icon},
    components as ui, gallery,
    theme::{self, Theme},
};
use std::{error::Error, path::PathBuf};

fn snapshot(widget: &impl IsA<gtk::Widget>, path: PathBuf) -> Result<(), Box<dyn Error>> {
    let (width, height) = (widget.width(), widget.height());
    let snapshot = gtk::Snapshot::new();
    widget
        .parent()
        .ok_or("Sin ventana")?
        .snapshot_child(widget, &snapshot);
    let node = snapshot
        .to_node()
        .ok_or_else(|| format!("Captura vacía: {path:?}"))?;
    let renderer = gsk::CairoRenderer::new();
    renderer.realize_for_display(&widget.display())?;
    let viewport = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    let texture = renderer.render_texture(node, Some(&viewport));
    renderer.unrealize();
    texture.save_to_png(path)?;
    Ok(())
}

// Broadway throttles unmanned displays to ~1 FPS. Wait for a real allocation
// and paint, rather than assuming a given elapsed time implies a new frame.
fn settle(widget: &impl IsA<gtk::Widget>) {
    let clock = widget.frame_clock().expect("Reloj GTK");
    let loop_ = glib::MainLoop::new(None, false);
    let exit = loop_.clone();
    let id = clock.connect_after_paint(move |_| exit.quit());
    widget.queue_draw();
    loop_.run();
    clock.disconnect(id);
}

fn check_gallery(output: &std::path::Path) -> Result<(), Box<dyn Error>> {
    let gallery = gallery::build();
    let root = &gallery.root;
    root.set_size_request(934, 1000);
    let win = gtk::Window::builder()
        .decorated(false)
        .child(root)
        .default_width(934)
        .default_height(1000)
        .build();
    win.present();
    settle(root);
    println!("Galería {} × {}", root.width(), root.height());
    gallery.reduce.set_active(true);
    assert!(!root.has_css_class("motion"));
    settle(root);
    snapshot(root, output.join("components-dark.png"))?;
    settle(root);
    snapshot(root, output.join("reduced.png"))?;
    let light = gallery
        .themes
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap();
    light.set_active(true);
    assert!(root.has_css_class("light"));
    settle(root);
    snapshot(root, output.join("components-light.png"))?;
    gallery.search.set_text("sin resultados 123");
    settle(root);
    snapshot(root, output.join("empty.png"))?;
    gallery.search.set_text("");
    let settings = root.settings();
    let original = settings.gtk_interface_color_scheme();
    light
        .next_sibling()
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap()
        .set_active(true);
    for scheme in [
        gtk::InterfaceColorScheme::Light,
        gtk::InterfaceColorScheme::Dark,
    ] {
        settings.set_gtk_interface_color_scheme(scheme);
        assert_eq!(
            root.has_css_class("light"),
            scheme == gtk::InterfaceColorScheme::Light
        );
    }
    settings.set_gtk_interface_color_scheme(original);
    gallery
        .themes
        .first_child()
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap()
        .set_active(true);
    let first = gallery.tabs.first_child().unwrap();
    let mut tab = first.clone();
    for page in ["icons", "tokens"] {
        tab = tab.next_sibling().unwrap();
        tab.downcast_ref::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);
        assert_eq!(gallery.stack.visible_child_name().as_deref(), Some(page));
        settle(root);
        snapshot(root, output.join(format!("{page}.png")))?;
        if page == "icons" {
            gallery.icons.set_text("Flame");
            settle(root);
            snapshot(root, output.join("filtered.png"))?;
        }
    }
    let like = ui::favorite(false);
    like.emit_clicked();
    assert!(like.is_active());
    let scale = ui::slider("Prueba", 100.0);
    scale.set_value(120.0);
    assert_eq!(scale.value(), 100.0);
    let key = ui::button(
        "Reproducir",
        Some(Icon::Play),
        ui::Variant::Primary,
        ui::Size::Medium,
    );
    assert!(key.is_focusable());
    ui::confirm(
        root,
        "Restablecer",
        "Restablecer los valores de la muestra",
        "Restablecer",
        || panic!("Cancelación ignorada"),
    );
    let dialog = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .find(|w| w.is_modal())
        .unwrap();
    settle(&dialog);
    let cancel = gtk::prelude::GtkWindowExt::focus(&dialog)
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    cancel.emit_clicked();
    assert!(!dialog.is_visible());
    first
        .downcast_ref::<gtk::ToggleButton>()
        .unwrap()
        .set_active(true);
    gallery.reduce.set_active(false);
    settings.set_gtk_interface_reduced_motion(gtk::ReducedMotion::Reduce);
    assert!(!root.has_css_class("motion"));
    settings.set_gtk_interface_reduced_motion(gtk::ReducedMotion::NoPreference);
    assert!(root.has_css_class("motion"));
    settle(root);
    snapshot(root, output.join("motion-start.png"))?;
    settle(root);
    snapshot(root, output.join("motion-next.png"))?;
    win.destroy();
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    gtk::init()?;
    let _fonts = Fonts::load()?;
    theme::install()?;
    if std::env::args().nth(1).as_deref() == Some("--probe") {
        let view = gallery::build();
        theme::set(&view.root, Theme::System);
        println!(
            "GTK {}.{}.{} · {} · sistema {:?} · movimiento {} · Inter + JetBrains Mono",
            gtk::major_version(),
            gtk::minor_version(),
            gtk::micro_version(),
            view.root.display().type_(),
            view.root.settings().gtk_interface_color_scheme(),
            view.root.has_css_class("motion")
        );
        return Ok(());
    }
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Indica un directorio de salida")?,
    );
    std::fs::create_dir_all(&output)?;
    check_gallery(&output)?;
    for (name, mode) in [("dark", Theme::Dark), ("light", Theme::Light)] {
        for width in [2560, 1920, 1680, 934, 940] {
            let month = Metric::Month { minutes: 383 }.button();
            let streak = Metric::Streak {
                days: 17,
                fulfilled: true,
            }
            .button();
            let root = pair(&month, &streak);
            root.set_size_request(width - 328, 95);
            theme::attach(&root, mode);
            theme::reduce_motion(&root, true);
            let win = gtk::Window::builder()
                .decorated(false)
                .child(&root)
                .default_width(width - 328)
                .default_height(95)
                .build();
            win.present();
            settle(&root);
            println!("{name} {width} → {} × {}", root.width(), root.height());
            assert_eq!((root.width(), root.height()), (width - 328, 95));
            snapshot(&root, output.join(format!("{name}-{width}.png")))?;
            win.destroy();
        }
    }
    Ok(())
}
