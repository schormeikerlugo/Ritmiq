//! Interactive, data-free component catalogue for the parallel native binary.
use crate::{
    activity::{self, Metric},
    assets::{self, Icon},
    components::{self as ui, Size, Variant, column, heading, label, row},
    theme::{self, Theme},
};
use gtk::{Align, PolicyType, accessible::Property, gdk, glib, prelude::*};
use std::cell::Cell;

const TABS: [&str; 3] = ["components", "icons", "tokens"];

pub struct Gallery {
    pub root: gtk::Box,
    pub stack: gtk::Stack,
    pub tabs: gtk::Box,
    pub themes: gtk::Box,
    pub reduce: gtk::Switch,
    pub search: gtk::Entry,
    pub icons: gtk::Entry,
}

fn toolbar(root: &gtk::Box) -> (gtk::Box, gtk::Switch) {
    let bar = row(12);
    bar.add_css_class("toolbar");
    bar.append(&assets::logo(100));
    let brand = label("Native", "secondary");
    brand.set_hexpand(true);
    bar.append(&brand);
    bar.append(&label("Reducir movimiento", "secondary"));
    let reduce = ui::switch("Reducir movimiento");
    reduce.connect_active_notify(glib::clone!(
        #[weak]
        root,
        move |switch| {
            theme::reduce_motion(&root, switch.is_active());
        }
    ));
    bar.append(&reduce);
    let themes = ui::segments(
        &[
            ("Oscuro", Icon::Moon),
            ("Claro", Icon::Sun),
            ("Sistema", Icon::Monitor),
        ],
        0,
        glib::clone!(
            #[weak]
            root,
            move |index| {
                theme::set(&root, [Theme::Dark, Theme::Light, Theme::System][index]);
            }
        ),
    );
    bar.append(&themes);
    root.append(&bar);
    (themes, reduce)
}

fn controls() -> (gtk::Box, gtk::Entry) {
    let page = column(16);
    let month = Metric::Month { minutes: 383 }.button();
    let streak = Metric::Streak {
        days: 17,
        fulfilled: true,
    }
    .button();
    page.append(&activity::pair(&month, &streak));
    let detail = label("", "secondary");
    detail.set_visible(false);
    for (button, message) in [
        (
            month,
            "Este mes · 383 minutos de escucha en el perfil de muestra.",
        ),
        (
            streak,
            "Racha · 17 días seguidos. Ya cumpliste la meta de hoy.",
        ),
    ] {
        let text = detail.clone();
        button.connect_clicked(move |_| {
            let show = !text.is_visible() || text.text() != message;
            text.set_text(message);
            text.set_visible(show);
        });
    }
    page.append(&detail);
    page.append(&heading("Controles", 2));
    let panel = row(12);
    panel.add_css_class("panel");
    let play = ui::button(
        "Reproducir",
        Some(Icon::Play),
        Variant::Primary,
        Size::Medium,
    );
    let pause = ui::button("Pausar", Some(Icon::Pause), Variant::Primary, Size::Medium);
    let transport = gtk::Stack::new();
    transport.add_named(&play, Some("play"));
    transport.add_named(&pause, Some("pause"));
    for (button, next) in [(play, "pause"), (pause, "play")] {
        button.connect_clicked(glib::clone!(
            #[weak]
            transport,
            move |_| {
                transport.set_visible_child_name(next);
                if let Some(active) = transport.visible_child() {
                    active.grab_focus();
                }
            }
        ));
    }
    panel.append(&transport);
    let shuffle = ui::icon_button(Icon::Shuffle, "Aleatorio");
    shuffle.set_sensitive(false);
    panel.append(&shuffle);
    let mute = ui::icon_button(Icon::Volume2, "Silenciar");
    let volume = ui::slider("Volumen", 75.0);
    let previous = Cell::new(75.0);
    mute.connect_clicked(glib::clone!(
        #[weak]
        volume,
        move |_| {
            if volume.value() > 0.0 {
                previous.set(volume.value());
                volume.set_value(0.0);
            } else {
                volume.set_value(previous.get());
            }
        }
    ));
    let percent = label("75 %", "mono");
    percent.set_width_chars(5);
    volume.connect_value_changed(glib::clone!(
        #[weak]
        mute,
        #[weak]
        percent,
        move |scale| {
            let (icon, name) = if scale.value() == 0.0 {
                (Icon::VolumeX, "Restaurar volumen")
            } else {
                (Icon::Volume2, "Silenciar")
            };
            if mute.tooltip_text().as_deref() != Some(name) {
                mute.set_child(Some(&icon.image(20)));
                mute.set_tooltip_text(Some(name));
                mute.update_property(&[Property::Label(name)]);
            }
            percent.set_text(&format!("{:.0} %", scale.value()));
        }
    ));
    panel.append(&mute);
    panel.append(&volume);
    panel.append(&percent);
    let spacer = row(0);
    spacer.set_hexpand(true);
    panel.append(&spacer);
    let reset = ui::button(
        "Restablecer",
        Some(Icon::RefreshCw),
        Variant::Subtle,
        Size::Small,
    );
    reset.connect_clicked(glib::clone!(
        #[weak]
        transport,
        #[weak]
        volume,
        move |button| {
            let volume = volume.clone();
            let transport = transport.clone();
            ui::confirm(
                button,
                "¿Restablecer controles?",
                "Se pausará la muestra y el volumen volverá al 75 %.",
                "Restablecer",
                move || {
                    volume.set_value(75.0);
                    transport.set_visible_child_name("play");
                },
            );
        }
    ));
    panel.append(&reset);
    page.append(&panel);
    let header = row(12);
    let title = heading("Canciones", 2);
    title.set_hexpand(true);
    header.append(&title);
    let search = ui::search("Filtrar canciones…");
    header.append(&search);
    header.append(&label("Ctrl K", "mono"));
    page.append(&header);
    let list = column(0);
    list.add_css_class("track-list");
    let mut songs = Vec::new();
    for (name, artist, duration, data) in [
        (
            "Mapa nocturno",
            "Atlas Sur",
            "3:45",
            include_str!("../assets/cover-0.svg"),
        ),
        (
            "Bruma",
            "Luz Polar",
            "4:16",
            include_str!("../assets/cover-1.svg"),
        ),
        (
            "La última señal",
            "Nara",
            "4:47",
            include_str!("../assets/cover-2.svg"),
        ),
    ] {
        let cover = gtk::Svg::from_bytes(&glib::Bytes::from_static(data.as_bytes()));
        let track = ui::track_row(&cover, name, artist, duration, songs.is_empty());
        list.append(&track);
        songs.push((format!("{name} {artist}").to_lowercase(), track));
    }
    let empty = label("No hay canciones que coincidan.", "secondary");
    empty.set_visible(false);
    list.append(&empty);
    search.connect_changed(move |field| {
        let query = field.text().trim().to_lowercase();
        let mut found = false;
        for (text, track) in &songs {
            let visible = text.contains(&query);
            found |= visible;
            track.set_visible(visible);
        }
        empty.set_visible(!found);
    });
    page.append(&list);
    (page, search)
}

fn catalogue() -> (gtk::Box, gtk::Entry) {
    let page = column(16);
    let header = row(12);
    let input = ui::search("Buscar icono…");
    input.set_hexpand(true);
    header.append(&input);
    let result = label("93 iconos", "secondary");
    header.append(&result);
    page.append(&header);
    let grid = gtk::FlowBox::builder()
        .homogeneous(true)
        .row_spacing(8)
        .column_spacing(8)
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(3)
        .max_children_per_line(16)
        .build();
    for &icon in Icon::ALL {
        let name = format!("{icon:?}");
        let content = column(10);
        content.append(&icon.image(24));
        let caption = label(&name, "mono");
        caption.set_xalign(0.5);
        content.append(&caption);
        let tile = gtk::Button::builder()
            .child(&content)
            .css_classes(["tile"])
            .build();
        tile.update_property(&[Property::Label(&format!("Copiar nombre: {name}"))]);
        tile.set_tooltip_text(Some("Copiar nombre"));
        tile.connect_clicked(glib::clone!(
            #[weak]
            result,
            move |button| {
                button.clipboard().set_text(&name);
                result.set_text(&format!("Copiado: {name}"));
            }
        ));
        grid.append(&tile);
    }
    input.connect_changed(glib::clone!(
        #[weak]
        grid,
        move |input| {
            let query = input.text().trim().to_ascii_lowercase();
            let mut count = 0;
            for (i, icon) in Icon::ALL.iter().enumerate() {
                let show = format!("{icon:?}").to_ascii_lowercase().contains(&query);
                grid.child_at_index(i as i32).unwrap().set_visible(show);
                count += usize::from(show);
            }
            result.set_text(&match count {
                0 => "Sin resultados".into(),
                1 => "1 icono".into(),
                _ => format!("{count} iconos"),
            });
        }
    ));
    page.append(&grid);
    (page, input)
}

fn tokens() -> gtk::Box {
    let page = column(16);
    page.append(&heading("Color", 2));
    let swatches = row(8);
    swatches.set_homogeneous(true);
    for (class, name) in [
        ("bg-0", "Fondo"),
        ("bg-1", "Panel"),
        ("bg-2", "Control"),
        ("bg-3", "Hover"),
        ("accent", "Acento"),
        ("success", "Éxito"),
        ("warning", "Aviso"),
        ("danger", "Error"),
    ] {
        let swatch = column(8);
        let color = row(0);
        color.add_css_class("swatch");
        color.add_css_class(class);
        swatch.append(&color);
        swatch.append(&label(name, "secondary"));
        swatches.append(&swatch);
    }
    page.append(&swatches);
    page.append(&heading("Tipografía", 2));
    for (style, size) in [
        ("xs", 12),
        ("sm", 14),
        ("md", 16),
        ("lg", 18),
        ("xl", 24),
        ("2xl", 32),
        ("3xl", 48),
    ] {
        let sample = row(16);
        let info = label(&format!("Inter  {size} px"), "mono");
        info.set_width_chars(14);
        sample.append(&info);
        sample.append(&label("Música para hoy", &format!("type-{style}")));
        page.append(&sample);
    }
    page.append(&label("JetBrains Mono · 00:00 / 03:45", "mono"));
    page
}

pub fn build() -> Gallery {
    let root = column(0);
    theme::attach(&root, Theme::Dark);
    let (themes, reduce) = toolbar(&root);
    let stack = gtk::Stack::builder()
        .vhomogeneous(false)
        .hhomogeneous(false)
        .build();
    let (components, search) = controls();
    let (catalogue, icons) = catalogue();
    for (name, view) in TABS.into_iter().zip([components, catalogue, tokens()]) {
        stack.add_named(&view, Some(name));
    }
    let content = column(24);
    content.add_css_class("content");
    let title = column(4);
    title.append(&heading("Sistema de diseño", 1));
    title.append(&label(
        "Vista previa interactiva · Datos de muestra y audio simulado",
        "secondary",
    ));
    content.append(&title);
    let tabs = ui::segments(
        &[
            ("Componentes", Icon::ListMusic),
            ("Iconos", Icon::Sparkles),
            ("Tipografía y color", Icon::Pencil),
        ],
        0,
        glib::clone!(
            #[weak]
            stack,
            move |index| {
                stack.set_visible_child_name(TABS[index]);
            }
        ),
    );
    tabs.set_halign(Align::Start);
    content.append(&tabs);
    content.append(&stack);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vexpand(true)
        .child(&content)
        .build();
    root.append(&scroller);
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        stack,
        #[weak]
        search,
        #[weak]
        icons,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, state| {
            let target = match stack.visible_child_name().as_deref() {
                Some("components") => &search,
                Some("icons") => &icons,
                _ => return glib::Propagation::Proceed,
            };
            if key == gdk::Key::k && state.contains(gdk::ModifierType::CONTROL_MASK) {
                target.grab_focus();
                target.select_region(0, -1);
            } else if key == gdk::Key::Escape && !target.text().is_empty() {
                target.set_text("");
            } else {
                return glib::Propagation::Proceed;
            }
            glib::Propagation::Stop
        }
    ));
    root.add_controller(keys);
    Gallery {
        root,
        stack,
        tabs,
        themes,
        reduce,
        search,
        icons,
    }
}
