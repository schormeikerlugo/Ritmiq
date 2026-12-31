use gtk::{InterfaceColorScheme, ReducedMotion, gdk, glib, prelude::*};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

impl Theme {
    pub fn light(self, scheme: InterfaceColorScheme) -> bool {
        self == Self::Light || (self == Self::System && scheme == InterfaceColorScheme::Light)
    }
}

pub fn install() -> Result<(), String> {
    let provider = gtk::CssProvider::new();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let output = errors.clone();
    provider.connect_parsing_error(move |_, section, error| {
        output.borrow_mut().push(format!("{section}: {error}"));
    });
    provider.load_from_string(concat!(
        include_str!(concat!(env!("OUT_DIR"), "/tokens.css")),
        include_str!("design.css"),
        include_str!("activity.css"),
        include_str!("shell/style.css"),
        include_str!("shell/catalog.css"),
        include_str!("shell/desktop.css"),
        include_str!("shell/experience.css"),
        include_str!("shell/controls.css"),
        include_str!("shell/search.css")
    ));
    if !errors.borrow().is_empty() {
        return Err(errors.borrow().join("\n"));
    }
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().ok_or("Sin pantalla GTK")?,
        &provider,
        // Desktop-wide gtk-4.0/gtk.css is loaded at USER, above APPLICATION.
        // Keep our scoped component rules independent of the host button
        // metrics and palette. Never change GtkSettings or the user's files.
        gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
    );
    Ok(())
}

fn class(root: &gtk::Widget, name: &str, enabled: bool) {
    if enabled {
        root.add_css_class(name)
    } else {
        root.remove_css_class(name)
    }
}

fn refresh(root: &gtk::Widget) {
    let settings = root.settings();
    let theme = if root.has_css_class("system") {
        Theme::System
    } else if root.has_css_class("prefer-light") {
        Theme::Light
    } else {
        Theme::Dark
    };
    class(
        root,
        "light",
        theme.light(settings.gtk_interface_color_scheme()),
    );
    class(
        root,
        "motion",
        !root.has_css_class("reduce")
            && settings.is_gtk_enable_animations()
            && settings.gtk_interface_reduced_motion() != ReducedMotion::Reduce,
    );
}

pub fn set(root: &impl IsA<gtk::Widget>, theme: Theme) {
    let root = root.as_ref();
    class(root, "system", theme == Theme::System);
    class(root, "prefer-light", theme == Theme::Light);
    refresh(root);
}

pub fn reduce_motion(root: &impl IsA<gtk::Widget>, reduce: bool) {
    class(root.as_ref(), "reduce", reduce);
    refresh(root.as_ref());
}

pub fn attach(root: &impl IsA<gtk::Widget>, theme: Theme) {
    let root = root.as_ref();
    root.add_css_class("ritmiq");
    set(root, theme);
    for property in [
        "gtk-interface-color-scheme",
        "gtk-interface-reduced-motion",
        "gtk-enable-animations",
    ] {
        root.settings().connect_closure(
            &format!("notify::{property}"),
            false,
            glib::closure_local!(
                #[watch]
                root,
                move |_: gtk::Settings, _: glib::ParamSpec| refresh(root)
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_palette_overrides_system() {
        use InterfaceColorScheme::*;
        assert!(!Theme::Dark.light(Light));
        assert!(Theme::Light.light(Dark));
        assert!(Theme::System.light(Light));
        assert!(!Theme::System.light(Dark));
        assert!(!Theme::System.light(Unsupported));
    }
}
