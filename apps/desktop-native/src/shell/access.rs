//! Desktop authentication: the same split composition and waveform as AuthHero.jsx.
use super::{remote::Api, *};
use gtk::gio;
use std::{
    f64::consts::PI,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Login,
    Register,
    Recover,
}

#[derive(Default)]
pub(super) struct Access {
    mode: Cell<Mode>,
    email: RefCell<String>,
    remember: Cell<bool>,
    hero: glib::WeakRef<gtk::Overlay>,
    tagline: glib::WeakRef<gtk::Label>,
    success: Cell<bool>,
}
impl Access {
    pub fn reset(&self) {
        self.mode.set(Mode::Login);
        self.email.take();
        self.remember.set(false);
        self.success.set(false);
    }
}

fn waveform_bar(i: usize, time: Option<f64>) -> (f64, f64) {
    let t = i as f64 / 56.;
    let wave = |freq: f64, phase: f64| (t * PI * freq + phase).sin() * 0.5 + 0.5;
    let height = 0.18 + wave(3.1, 0.) * 0.45 + wave(7.7, 1.3) * 0.20 + wave(13., 2.1) * 0.12;
    let Some(time) = time else {
        return (height, 0.75);
    };
    let duration = 2.2 + ((i * 73) % 100) as f64 * 0.018;
    let delay = ((i * 37) % 100) as f64 * 0.03;
    let amplitude = 0.35 + ((i * 53) % 100) as f64 * 0.0045;
    let phase = ((time + delay) / duration * PI).cos() * -0.5 + 0.5;
    (
        height * (1. + amplitude * (phase - 0.55)),
        0.55 + phase * 0.4,
    )
}

// A small static texture keeps the five radial gradients out of the paint
// loop, especially when GTK uses Cairo instead of the GPU.
fn backdrop() -> gtk::Picture {
    const SIZE: usize = 192;
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (x, y) = (x as f64 / SIZE as f64, y as f64 / SIZE as f64);
            let mut rgb = [10., 10., 12.];
            for (cx, cy, radius, opacity, color) in [
                (0.50, 0.50, 0.52, 0.10, [255., 93., 143.]),
                (0.80, 0.80, 0.68, 0.18, [92., 208., 255.]),
                (0.30, 0.20, 0.58, 0.25, [124., 92., 255.]),
                (0.30, 0.30, 0.55, 0.08, [61., 220., 151.]),
                (0.50, 0.60, 0.44, 0.21, [124., 92., 255.]),
            ] {
                let alpha = opacity * (1. - (x - cx).hypot(y - cy) / radius).max(0.);
                for (value, tone) in rgb.iter_mut().zip(color) {
                    *value += alpha * (tone - *value);
                }
            }
            pixels.extend(rgb.map(|x| x.round() as u8));
            pixels.push(255);
        }
    }
    let texture = gdk::MemoryTexture::new(
        SIZE as i32,
        SIZE as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(pixels),
        SIZE * 4,
    );
    gtk::Picture::builder()
        .paintable(&texture)
        .content_fit(gtk::ContentFit::Fill)
        .css_classes(["hero-glow"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}

fn waveform(root: &gtk::Overlay) -> gtk::DrawingArea {
    let bars = gtk::DrawingArea::builder()
        .content_height(150)
        .hexpand(true)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    let epoch = Instant::now();
    let weak = root.downgrade();
    bars.set_draw_func(move |_, ctx, w, h| {
        let time = weak
            .upgrade()
            .filter(|r| r.has_css_class("motion"))
            .map(|r| {
                let t = epoch.elapsed().as_secs_f64();
                if r.has_css_class("software") {
                    t.min(2.4)
                } else {
                    t
                }
            });
        let width = (w as f64).min(576.);
        let unit = width / 448.;
        let inset = (w as f64 - width) / 2.;
        for i in 0..56 {
            let (fraction, alpha) = waveform_bar(i, time);
            let x = inset + unit * (8 * i + 1) as f64;
            let height = 120. * fraction;
            let y = (h as f64 - height) / 2.;
            let radius = 3. * unit;
            let gradient = gtk::cairo::LinearGradient::new(x, 0., x + 2. * radius, 0.);
            for (p, r, g, b) in [
                (0., 124., 92., 255.),
                (0.33, 92., 208., 255.),
                (0.66, 255., 93., 143.),
                (1., 61., 220., 151.),
            ] {
                gradient.add_color_stop_rgba(p, r / 255., g / 255., b / 255., alpha);
            }
            let _ = ctx.set_source(&gradient);
            ctx.set_line_width(radius * 2.);
            ctx.set_line_cap(gtk::cairo::LineCap::Round);
            ctx.move_to(x + radius, y + radius);
            ctx.line_to(x + radius, y + height - radius);
            let _ = ctx.stroke();
        }
    });
    // A mapped Wayland surface can be visible without keyboard focus. Let
    // its frame clock suspend the animation when the compositor hides it.
    let ticking = Rc::new(Cell::new(false));
    let start = glib::clone!(
        #[weak]
        root,
        #[weak]
        bars,
        move || {
            if !root.has_css_class("motion")
                || !bars.is_mapped()
                || (root.has_css_class("software") && epoch.elapsed().as_secs_f64() >= 2.4)
                || ticking.replace(true)
            {
                return;
            }
            let period = if root
                .native()
                .and_then(|n| n.renderer())
                .is_some_and(|r| r.is::<gtk::gsk::CairoRenderer>())
            {
                83_000
            } else {
                33_000
            };
            let last = Cell::new(0);
            bars.add_tick_callback(glib::clone!(
                #[strong]
                ticking,
                #[weak]
                root,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move |bars, clock| {
                    if !root.has_css_class("motion")
                        || (root.has_css_class("software") && epoch.elapsed().as_secs_f64() >= 2.4)
                    {
                        ticking.set(false);
                        bars.queue_draw();
                        return glib::ControlFlow::Break;
                    }
                    if clock.frame_time() - last.get() >= period {
                        bars.queue_draw();
                        last.set(clock.frame_time());
                    }
                    glib::ControlFlow::Continue
                }
            ));
        }
    );
    bars.connect_map(glib::clone!(
        #[strong]
        start,
        move |_| start()
    ));
    root.connect_closure(
        "notify::css-classes",
        false,
        glib::closure_local!(
            #[watch]
            bars,
            move |_: gtk::Overlay, _: glib::ParamSpec| {
                let _ = &bars;
                start();
            }
        ),
    );
    bars
}

fn link(caption: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .label(caption)
        .css_classes(["text-link"])
        .build();
    b.set_halign(Align::Center);
    b
}
fn field(form: &gtk::Box, caption: &str, icon: Icon, placeholder: &str) -> gtk::Entry {
    let group = column(6);
    group.append(&label(caption, "access-label"));
    let e = gtk::Entry::builder()
        .placeholder_text(placeholder)
        .width_chars(1)
        .build();
    e.set_icon_from_paintable(
        gtk::EntryIconPosition::Primary,
        icon.image(16).paintable().as_ref(),
    );
    e.set_icon_activatable(gtk::EntryIconPosition::Primary, false);
    e.update_property(&[Property::Label(caption)]);
    group.append(&e);
    form.append(&group);
    e
}
fn valid_email(email: &str) -> bool {
    let Some((name, domain)) = email.split_once('@') else {
        return false;
    };
    !email.chars().any(char::is_whitespace)
        && !name.is_empty()
        && !domain.contains('@')
        && domain
            .split_once('.')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
}
impl Shell {
    pub(super) fn access_layout(&self) {
        let login = *self.view.borrow() == View::Account && !self.connected() && !self.demo;
        if login {
            self.root.add_css_class("access");
        } else {
            self.root.remove_css_class("access");
        }
        for widget in [&self.bar, &self.footer, &self.queue, &self.detail] {
            widget.set_visible(!login);
        }
        self.sidebar.set_visible(!login);
        let margin = if login { 0 } else { GAP };
        self.frame.set_margin_start(margin);
        self.frame.set_margin_end(margin);
        self.frame.set_margin_top(margin);
    }

    pub(super) fn resize_access(&self, width: i32) {
        if let Some(hero) = self.cloud.access.hero.upgrade() {
            let pane = if width < 1024 {
                width * 45 / 100
            } else {
                width / 2
            };
            hero.set_width_request(pane);
            if let Some(title) = self.cloud.access.tagline.upgrade() {
                let attrs = pango::AttrList::new();
                attrs.change(pango::AttrSize::new_size_absolute(
                    (width * 3 / 100).clamp(24, 36) * pango::SCALE,
                ));
                title.set_attributes(Some(&attrs));
            }
        }
    }
    fn access_mode(self: &Rc<Self>, mode: Mode) {
        if self.cloud.busy.get() {
            return;
        }
        self.cloud.access.mode.set(mode);
        self.cloud.access.success.set(false);
        self.cloud.status.take();
        self.page(true);
    }
    pub(super) fn login_page(self: &Rc<Self>, page: &gtk::Box, busy: bool, status: &str) {
        page.remove_css_class("page");
        page.set_orientation(gtk::Orientation::Horizontal);
        page.set_spacing(0);
        page.set_vexpand(true);
        page.add_css_class("login");
        let panel = gtk::Overlay::builder()
            .hexpand(false)
            .overflow(gtk::Overflow::Hidden)
            .build();
        // Keep the square gradient texture out of GTK's width-for-height sizing.
        panel.set_child(Some(&column(0)));
        panel.add_overlay(&backdrop());
        let hero = column(0);
        hero.add_css_class("hero");
        hero.set_hexpand(false);
        hero.set_overflow(gtk::Overflow::Hidden);
        let space = column(0);
        space.set_vexpand(true);
        hero.append(&space);
        let logo = assets::logo(128);
        logo.set_halign(Align::Center);
        logo.set_margin_top(40);
        logo.set_margin_bottom(49);
        logo.add_css_class("auth-logo");
        hero.append(&logo);
        let wave = waveform(&self.root);
        wave.set_margin_start(32);
        wave.set_margin_end(32);
        hero.append(&wave);
        let copy = column(8);
        copy.add_css_class("tag-copy");
        let tagline = label("", "tagline");
        tagline.set_markup("Donde la música suena\n<span foreground=\"#9277ff\">con</span> <span foreground=\"#66cfff\">tus</span> <span foreground=\"#87b5ee\">ami</span><span foreground=\"#eb78a4\">gos</span>");
        tagline.set_xalign(0.5);
        tagline.set_justify(gtk::Justification::Center);
        copy.append(&tagline);
        let desc = label(
            "Reproduce, comparte y descubre canciones juntos.",
            "auth-desc",
        );
        desc.set_xalign(0.5);
        copy.append(&desc);
        hero.append(&copy);
        let space = column(0);
        space.set_vexpand(true);
        hero.append(&space);
        panel.add_overlay(&hero);
        page.append(&panel);
        let access = &self.cloud.access;
        access.hero.set(Some(&panel));
        access.tagline.set(Some(&tagline));
        self.resize_access(self.dimensions.get().0);
        let pane = column(0);
        pane.set_hexpand(true);
        let scroll = scroll("login-scroll");
        scroll.set_min_content_width(430);
        scroll.set_child(Some(&pane));
        scroll.set_hexpand(true);
        page.append(&scroll);
        let form = column(14);
        form.add_css_class("account-form");
        form.add_css_class("access-card");
        form.set_width_request(420);
        form.set_valign(Align::Center);
        form.set_halign(Align::Center);
        form.set_vexpand(true);
        pane.append(&form);
        let mode = access.mode.get();
        let (title, subtitle, submit) = match mode {
            Mode::Login => (
                "Bienvenido de vuelta",
                "Inicia sesión para seguir escuchando.",
                "Entrar",
            ),
            Mode::Register => (
                "Crear una cuenta",
                "Únete a Ritmiq y comparte tu música.",
                "Crear cuenta",
            ),
            Mode::Recover => (
                "Recupera tu contraseña",
                "Te enviaremos un enlace por correo.",
                "Enviar enlace",
            ),
        };
        let header = column(8);
        header.append(&heading(title, 2));
        header.append(&label(subtitle, "secondary"));
        header.set_margin_bottom(8);
        form.append(&header);
        let message = label(
            status,
            if access.success.get() || busy {
                "secondary"
            } else {
                "access-error"
            },
        );
        message.set_wrap(true);
        message.set_max_width_chars(32);
        message.set_visible(!status.is_empty());
        message.set_accessible_role(gtk::AccessibleRole::Status);
        form.append(&message);
        let email = field(&form, "Correo electrónico", Icon::Mail, "tu@correo.com");
        email.add_css_class("access-email");
        email.set_input_purpose(gtk::InputPurpose::Email);
        email.set_text(&access.email.borrow());
        email.set_sensitive(!busy);
        let weak = Rc::downgrade(self);
        email.connect_changed(move |entry| {
            if let Some(s) = weak.upgrade() {
                s.cloud.access.email.replace(entry.text().into());
            }
        });
        let registration = (mode == Mode::Register).then(|| {
            let name = field(&form, "Nombre", Icon::User, "Tu nombre");
            let handle = field(&form, "Nombre de usuario", Icon::AtSign, "tunombre");
            name.set_max_length(60);
            handle.set_max_length(24);
            (name, handle)
        });
        let pass = gtk::PasswordEntry::builder()
            .show_peek_icon(true)
            .hexpand(true)
            .build();
        pass.update_property(&[Property::Label("Contraseña")]);
        let remember = gtk::CheckButton::with_label("Recordarme");
        remember.set_active(access.remember.get());
        remember.set_tooltip_text(Some("Usar el llavero de Linux para recordar la sesión"));
        if mode != Mode::Recover {
            let group = column(6);
            group.append(&label("Contraseña", "access-label"));
            let overlay = gtk::Overlay::new();
            overlay.set_child(Some(&pass));
            let lock = Icon::Lock.image(16);
            lock.set_halign(Align::Start);
            lock.set_margin_start(12);
            lock.set_can_target(false);
            overlay.add_overlay(&lock);
            group.append(&overlay);
            group.set_sensitive(!busy);
            form.append(&group);
        }
        if mode == Mode::Login {
            let actions = row(6);
            actions.set_sensitive(!busy);
            actions.set_hexpand(true);
            remember.set_hexpand(true);
            actions.append(&remember);
            let forgot = link("¿Olvidaste tu contraseña?");
            forgot.add_css_class("access-forgot");
            self.click(&forgot, |s| s.access_mode(Mode::Recover));
            actions.append(&forgot);
            form.append(&actions);
        }
        let enter = ui::button(
            if busy { "Un momento…" } else { submit },
            None,
            ui::Variant::Primary,
            ui::Size::Large,
        );
        enter.add_css_class("access-submit");
        enter.set_sensitive(!busy && self.cloud.store.borrow().is_some());
        email.connect_activate(glib::clone!(
            #[weak]
            pass,
            #[weak]
            enter,
            move |_| {
                if mode == Mode::Recover {
                    enter.emit_clicked();
                } else {
                    pass.grab_focus();
                }
            }
        ));
        pass.connect_activate(glib::clone!(
            #[weak]
            enter,
            move |_| if enter.is_sensitive() {
                enter.emit_clicked()
            }
        ));
        let focus = email.downgrade();
        form.connect_map(move |_| {
            let focus = focus.clone();
            glib::idle_add_local_once(move || {
                if let Some(e) = focus.upgrade()
                    && e.is_mapped()
                    && e.is_sensitive()
                {
                    e.grab_focus();
                }
            });
        });
        self.click(
            &enter,
            glib::clone!(
                #[weak]
                form,
                move |s| {
                    let error = |msg: &str| {
                        message.set_label(msg);
                        message.add_css_class("access-error");
                        message.set_visible(true);
                        form.add_css_class("shake");
                        glib::timeout_add_local_once(
                            Duration::from_millis(400),
                            glib::clone!(
                                #[weak]
                                form,
                                move || form.remove_css_class("shake")
                            ),
                        );
                    };
                    let address = email.text().trim().to_owned();
                    if !valid_email(&address) {
                        error("El correo no tiene un formato válido.");
                        email.grab_focus();
                        return;
                    }
                    let password = pass.text().to_string();
                    if mode != Mode::Recover && password.is_empty() {
                        error("Ingresa tu contraseña.");
                        pass.grab_focus();
                        return;
                    }
                    let mut profile = None;
                    if let Some((name, handle)) = &registration {
                        let user = handle.text().trim().to_ascii_lowercase();
                        if !(3..=24).contains(&user.len())
                            || !user
                                .bytes()
                                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                        {
                            error("Usa de 3 a 24 letras, números o guiones bajos.");
                            handle.grab_focus();
                            return;
                        }
                        if password.chars().count() < 8 {
                            error("Usa una contraseña de al menos 8 caracteres.");
                            pass.grab_focus();
                            return;
                        }
                        profile = Some((name.text().trim().to_owned(), user));
                    }
                    pass.set_text("");
                    s.cloud.access.success.set(false);
                    if mode == Mode::Login {
                        s.cloud.access.remember.set(remember.is_active());
                        s.login(address, password, remember.is_active());
                        return;
                    }
                    if s.cloud.busy.replace(true) {
                        return;
                    }
                    s.cloud.status.take();
                    s.page(true);
                    let epoch = s.cloud.epoch.get();
                    let weak = Rc::downgrade(s);
                    glib::spawn_future_local(async move {
                        let response = gio::spawn_blocking(move || {
                            let api = Api::configured()?;
                            if let Some((name, user)) = profile {
                                api.register(&address, &password, &name, &user)
                            } else {
                                api.recovery(&address)
                            }
                        })
                        .await;
                        let Some(s) = weak.upgrade() else { return };
                        if epoch != s.cloud.epoch.get() {
                            return;
                        }
                        s.cloud.busy.set(false);
                        let result = response
                            .unwrap_or_else(|_| Err("No se pudo completar la solicitud.".into()));
                        if result.is_ok() {
                            s.cloud.access.mode.set(Mode::Login);
                            s.cloud.access.success.set(true);
                        }
                        let msg = result.err().unwrap_or_else(|| {
                            if mode == Mode::Register {
                                "Revisa tu correo para confirmar tu cuenta y luego inicia sesión."
                            } else {
                                "Si la cuenta existe, recibirás un enlace por correo."
                            }
                            .into()
                        });
                        s.cloud.status.replace(msg);
                        if *s.view.borrow() == View::Account {
                            s.page(true);
                        }
                    });
                }
            ),
        );
        form.append(&enter);
        let footer = row(4);
        footer.set_halign(Align::Center);
        footer.set_sensitive(!busy);
        if mode == Mode::Login {
            footer.append(&label("¿No tienes cuenta?", "access-label"));
            let create = link("Crear una");
            create.add_css_class("access-register");
            self.click(&create, |s| s.access_mode(Mode::Register));
            footer.append(&create);
        } else {
            let back = link("Volver a iniciar sesión");
            back.add_css_class("access-back");
            self.click(&back, |s| s.access_mode(Mode::Login));
            footer.append(&back);
        }
        form.append(&footer);
        let guest = link("Usar archivos locales");
        guest.add_css_class("local-link");
        guest.set_sensitive(!busy);
        self.link(&guest, View::Home);
        form.append(&guest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn email_and_waveform() {
        assert!(valid_email("ana@example.test"));
        for address in ["", "a@b", "@ejemplo.org", "a@x@b.org", "hola hola@x.com"] {
            assert!(!valid_email(address));
        }
        for i in 0..56 {
            let (h, a) = waveform_bar(i, None);
            assert!((0.18..0.96).contains(&h) && a == 0.75);
            assert_ne!(waveform_bar(i, Some(0.)), waveform_bar(i, Some(0.5)));
        }
    }
}
