use crate::assets::Icon;
use gtk::{Align, Orientation, accessible::Property, glib, prelude::*};

pub fn row(gap: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, gap)
}

pub fn column(gap: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, gap)
}

pub fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes([class])
        .build()
}

pub fn heading(text: &str, level: i32) -> gtk::Label {
    let title = label(text, if level == 1 { "title" } else { "section-title" });
    title.set_accessible_role(gtk::AccessibleRole::Heading);
    title.update_property(&[Property::Level(level)]);
    title
}

#[derive(Clone, Copy)]
pub enum Variant {
    Primary,
    Subtle,
    Ghost,
    Danger,
}

#[derive(Clone, Copy)]
pub enum Size {
    Small,
    Medium,
    Large,
}

pub fn button(text: &str, icon: Option<Icon>, variant: Variant, size: Size) -> gtk::Button {
    let kind = match variant {
        Variant::Primary => "primary",
        Variant::Subtle => "subtle",
        Variant::Ghost => "ghost",
        Variant::Danger => "danger",
    };
    let (class, pixels) = match size {
        Size::Small => ("sm", 14),
        Size::Medium => ("md", 16),
        Size::Large => ("lg", 20),
    };
    let content = row(8);
    content.set_halign(Align::Center);
    if let Some(icon) = icon {
        content.append(&icon.image(pixels));
    }
    content.append(&label(text, "caption"));
    let action = gtk::Button::builder()
        .css_classes(["action", class, kind])
        .valign(Align::Center)
        .child(&content)
        .build();
    action.update_property(&[Property::Label(text)]);
    action.set_cursor_from_name(Some("pointer"));
    action
}

pub fn icon_button(icon: Icon, name: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .child(&icon.image(20))
        .tooltip_text(name)
        .css_classes(["icon-button"])
        .valign(Align::Center)
        .build();
    button.update_property(&[Property::Label(name)]);
    button.set_cursor_from_name(Some("pointer"));
    button
}

pub fn switch(name: &str) -> gtk::Switch {
    let control = gtk::Switch::builder().valign(Align::Center).build();
    control.update_property(&[Property::Label(name)]);
    control
}

pub fn slider(name: &str, value: f64) -> gtk::Scale {
    let scale = gtk::Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_value(value);
    scale.set_draw_value(false);
    scale.set_width_request(112);
    scale.update_property(&[Property::Label(name)]);
    scale
}

pub fn search(placeholder: &str) -> gtk::Entry {
    let input = gtk::Entry::builder()
        .placeholder_text(placeholder)
        .css_classes(["search"])
        .valign(Align::Center)
        .build();
    input.update_property(&[Property::Label(placeholder)]);
    input.set_icon_from_paintable(
        gtk::EntryIconPosition::Primary,
        Icon::Search.image(16).paintable().as_ref(),
    );
    input.set_icon_activatable(gtk::EntryIconPosition::Primary, false);
    input
}

/// Grouped GTK toggles retain keyboard traversal and the selected state.
pub fn segments(
    items: &[(&str, Icon)],
    selected: usize,
    on_select: impl Fn(usize) + 'static,
) -> gtk::Box {
    let group = row(2);
    group.add_css_class("segments");
    group.set_valign(Align::Center);
    let callback = std::rc::Rc::new(on_select);
    let mut first = None;
    for (index, &(name, icon)) in items.iter().enumerate() {
        let content = row(6);
        content.append(&icon.image(14));
        content.append(&label(name, "caption"));
        let toggle = gtk::ToggleButton::builder().child(&content).build();
        toggle.update_property(&[Property::Label(name)]);
        toggle.set_group(first.as_ref());
        first.get_or_insert_with(|| toggle.clone());
        toggle.set_active(index == selected);
        let callback = callback.clone();
        toggle.connect_toggled(move |button| {
            if button.is_active() {
                callback(index);
            }
        });
        group.append(&toggle);
    }
    group
}

pub fn favorite(active: bool) -> gtk::ToggleButton {
    let toggle = gtk::ToggleButton::builder()
        .css_classes(["icon-button", "favorite"])
        .valign(Align::Center)
        .build();
    toggle.update_property(&[Property::Label("Favorita")]);
    let sync = |button: &gtk::ToggleButton| {
        let (image, name) = if button.is_active() {
            (Icon::Heart.filled(18), "Quitar de favoritas")
        } else {
            (Icon::Heart.image(18), "Añadir a favoritas")
        };
        button.set_child(Some(&image));
        button.set_tooltip_text(Some(name));
    };
    toggle.set_active(active);
    sync(&toggle);
    toggle.connect_toggled(sync);
    toggle
}

pub fn track_row(
    cover: &impl IsA<gtk::gdk::Paintable>,
    title: &str,
    artist: &str,
    duration: &str,
    liked: bool,
) -> gtk::Box {
    let track = row(12);
    track.add_css_class("track");
    let picture = gtk::Image::builder()
        .paintable(cover)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .pixel_size(44)
        .valign(Align::Center)
        .halign(Align::Center)
        .overflow(gtk::Overflow::Hidden)
        .build();
    track.append(&picture);
    let text = column(2);
    text.set_hexpand(true);
    text.set_valign(Align::Center);
    for (value, class) in [(title, "track-title"), (artist, "secondary")] {
        let line = label(value, class);
        line.set_ellipsize(pango::EllipsizeMode::End);
        text.append(&line);
    }
    track.append(&text);
    track.append(&favorite(liked));
    track.append(&label(duration, "secondary"));
    track
}

/// Keyboard-accessible transient dialog, with a safe initial action.
pub fn confirm(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    message: &str,
    action: &str,
    accept: impl Fn() + 'static,
) {
    let Some(window) = parent.root().and_downcast::<gtk::Window>() else {
        return;
    };
    let body = column(16);
    let dialog = gtk::Window::builder()
        .transient_for(&window)
        .modal(true)
        .destroy_with_parent(true)
        .resizable(false)
        .title(title)
        .decorated(false)
        .child(&body)
        .build();
    let mut node = parent.clone().upcast::<gtk::Widget>();
    while !node.has_css_class("ritmiq") {
        let Some(p) = node.parent() else { break };
        node = p;
    }
    body.add_css_class("ritmiq");
    body.add_css_class("dialog");
    if node.has_css_class("light") {
        body.add_css_class("light");
    }
    body.append(&heading(title, 2));
    let description = label(message, "secondary");
    description.set_wrap(true);
    description.set_max_width_chars(46);
    body.append(&description);
    let actions = row(8);
    actions.set_halign(Align::End);
    let cancel = button("Cancelar", None, Variant::Ghost, Size::Medium);
    let ok = button(action, None, Variant::Danger, Size::Medium);
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| dialog.close()
    ));
    ok.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
            accept();
        }
    ));
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                dialog.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    ));
    dialog.add_controller(keys);
    actions.append(&cancel);
    actions.append(&ok);
    body.append(&actions);
    cancel.grab_focus();
    dialog.present();
}
