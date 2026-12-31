use super::{social::eq, *};
use gtk::gio;
use serde_json::{Value, json};
use std::{io::Read, path::PathBuf};
use uuid::Uuid;
type ListTarget = (usize, Uuid);

impl Shell {
    pub(super) fn select_picture(self: &Rc<Self>, list: Option<ListTarget>) {
        let Some(window) = self.root.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let filter = gtk::FileFilter::new();
        for mime in ["image/jpeg", "image/png", "image/webp"] {
            filter.add_mime_type(mime);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let picker = gtk::FileDialog::builder()
            .title("Seleccionar imagen · hasta 2 MiB")
            .filters(&filters)
            .build();
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        picker.open(Some(&window), gio::Cancellable::NONE, move |res| {
            if let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch)
                && let Ok(file) = res
                && let Some(path) = file.path()
            {
                s.confirm_picture(list, Some(path));
            }
        });
    }
    pub(super) fn confirm_picture(
        self: &Rc<Self>,
        list: Option<ListTarget>,
        path: Option<PathBuf>,
    ) {
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        let message = if path.is_some() {
            "Se publicará una copia cuadrada de la imagen en el almacenamiento público de Ritmiq."
        } else {
            "Se quitará la imagen del perfil o la playlist. El archivo anterior puede permanecer en el almacenamiento."
        };
        ui::confirm(
            &self.root,
            "Cambiar imagen",
            message,
            "Confirmar",
            move || {
                let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                    return;
                };
                let path = path.clone();
                s.social_task(
                    move |api| {
                        let url = if let Some(path) = path {
                            let mut data = Vec::new();
                            let file = std::fs::File::open(path)
                                .map_err(|_| "No se pudo abrir la imagen.")?;
                            if !file.metadata().is_ok_and(|m| m.is_file()) {
                                return Err("Archivo de imagen no válido.".into());
                            }
                            file.take(2_097_153)
                                .read_to_end(&mut data)
                                .map_err(|_| "No se pudo leer la imagen.")?;
                            let images = art::prepare_upload(data)
                                .ok_or("Elige un JPG, PNG o WebP de hasta 2 MiB.")?;
                            Some(api.upload_image(list.is_some(), images)?)
                        } else {
                            None
                        };
                        let (table, mut params, change) = if let Some((_, key)) = list {
                            ("playlists", vec![("id", eq(key))], json!({"cover_url":url}))
                        } else {
                            ("profiles", vec![], json!({"avatar_url":url}))
                        };
                        params.push(("user_id", eq(api.owner)));
                        let _: Value =
                            api.mutate(reqwest::Method::PATCH, table, &params, change)?;
                        if list.is_none() {
                            api.profile().map(Some)
                        } else {
                            Ok(None)
                        }
                    },
                    move |s, person| {
                        if let Some(p) = person {
                            s.social.profile.replace(Some(p));
                            s.account();
                        }
                        if let Some((index, key)) = list {
                            let mut c = s.catalog.borrow_mut();
                            if c.remote_list(index) == Some(key)
                                && let Some(l) = c.lists.get_mut(&index)
                            {
                                l.art = None;
                            }
                            drop(c);
                            s.synchronize(None, false);
                        }
                        s.notify("Imagen actualizada.");
                    },
                );
            },
        );
    }
    pub(super) fn playlist_privacy(self: &Rc<Self>, index: usize, key: Uuid) {
        self.social_task(
            move |api| {
                api.get::<Vec<Value>>(
                    "rest/v1/playlists",
                    &[
                        ("select", "visibility,cover_url".into()),
                        ("user_id", eq(api.owner)),
                        ("id", eq(key)),
                    ],
                )
            },
            move |s, rows| {
                let Some(row) = rows.first() else { return };
                let Some((win, body)) = s.form_window("Portada y privacidad") else {
                    return;
                };
                for (caption, value) in [
                    ("Privada", "private"),
                    ("Solo amigos", "friends"),
                    ("Pública", "public"),
                ] {
                    let b = community::button(
                        caption,
                        if row["visibility"] == value {
                            Icon::Check
                        } else {
                            Icon::Users
                        },
                    );
                    b.set_sensitive(row["visibility"] != value);
                    let epoch = s.cloud.epoch.get();
                    s.click(
                        &b,
                        glib::clone!(
                            #[weak]
                            win,
                            move |s| {
                                let weak = Rc::downgrade(s);
                                ui::confirm(
                                    &win,
                                    "Visibilidad de la playlist",
                                    &format!("Cambiar la visibilidad en tu cuenta a «{caption}»."),
                                    "Cambiar",
                                    glib::clone!(
                                        #[weak]
                                        win,
                                        move || {
                                            let Some(s) = weak
                                                .upgrade()
                                                .filter(|s| s.cloud.epoch.get() == epoch)
                                            else {
                                                return;
                                            };
                                            let win = win.downgrade();
                                            s.social_task(
                                                move |api| {
                                                    api.mutate::<Value>(
                                                        reqwest::Method::PATCH,
                                                        "playlists",
                                                        &[
                                                            ("user_id", eq(api.owner)),
                                                            ("id", eq(key)),
                                                        ],
                                                        json!({"visibility":value}),
                                                    )
                                                },
                                                move |s, _| {
                                                    if let Some(w) = win.upgrade() {
                                                        w.close();
                                                    }
                                                    s.notify("Visibilidad actualizada.");
                                                },
                                            );
                                        }
                                    ),
                                );
                            }
                        ),
                    );
                    body.append(&b);
                }
                let upload = community::button("Subir portada", Icon::Pencil);
                s.click(
                    &upload,
                    glib::clone!(
                        #[weak]
                        win,
                        move |s| {
                            win.close();
                            s.select_picture(Some((index, key)));
                        }
                    ),
                );
                body.append(&upload);
                if row["cover_url"].is_string() {
                    let remove = community::button("Quitar portada", Icon::Trash2);
                    s.click(
                        &remove,
                        glib::clone!(
                            #[weak]
                            win,
                            move |s| {
                                win.close();
                                s.confirm_picture(Some((index, key)), None);
                            }
                        ),
                    );
                    body.append(&remove);
                }
                win.present();
            },
        );
    }
}
#[test]
fn uploads_are_square_reencoded_png_and_bounded() {
    let data = include_bytes!("../../../../packages/ui/src/assets/logotipo.png");
    let (large, small) = art::prepare_upload(data.to_vec()).unwrap();
    for (bytes, size) in [(large, 111), (small, 96)] {
        assert!(bytes.starts_with(b"\x89PNG"));
        let dim = |start: usize| u32::from_be_bytes(bytes[start..start + 4].try_into().unwrap());
        assert_eq!(dim(16), dim(20));
        assert_eq!(dim(16), size);
    }
    assert!(art::prepare_upload(vec![0; 2_097_153]).is_none());
}
