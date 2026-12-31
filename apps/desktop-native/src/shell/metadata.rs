//! Metadata permissions and optimistic versions are issued and checked by Supabase.
use super::{remote::Session, store::Result, *};
use serde_json::{Value, json};
use uuid::Uuid;

fn val<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn edit_payload(id: Uuid, access: &Value, action: &str, fields: [String; 4]) -> Result<Value> {
    let [title, artist, album, cover] = fields.map(|s| s.trim().to_owned());
    if val(access, "version").is_empty() {
        return Err("Vuelve a abrir la canción para actualizar su versión.".into());
    }
    match action {
        "catalog" if access["can_edit"] == true => {}
        "suggest" | "personal" => {}
        "restore" if access["can_restore"] == true => {}
        _ => return Err("No tienes permiso para esta acción.".into()),
    }
    if action != "restore"
        && (title.is_empty() || (matches!(action, "catalog" | "suggest") && artist.is_empty()))
    {
        return Err("Escribe el título y el artista para enviar la corrección.".into());
    }
    if action != "restore" && !cover.is_empty() && val(access, "cover_url") != cover {
        let valid = reqwest::Url::parse(&cover).ok().is_some_and(|u| {
            u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && u.host_str().is_some_and(|h| {
                    ["mzstatic.com", "dzcdn.net", "ytimg.com", "deezer.com"]
                        .iter()
                        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
                })
        });
        if !valid {
            return Err("Usa una portada HTTPS de Apple, Deezer o YouTube.".into());
        }
    }
    Ok(
        json!({"p_track":id,"p_version":access["version"],"p_title":title,
        "p_artist":artist,"p_album":album,"p_cover":cover,"p_action":action}),
    )
}

fn apply_review(api: &Session, change: Value, approve: Option<bool>) -> Result<()> {
    if let Some(approve) = approve {
        api.rpc_void(
            "music_decide",
            json!({"p_id":change["id"],"p_approve":approve}),
        )
    } else {
        let count:i32=api.post("rest/v1/rpc/music_apply",json!({"p_items":[{
            "id":change["id"],"updated_at":change["updated_at"],"proposed":change["proposed"],"performer":change["performer"]
        }]}))?;
        if count != 1 {
            return Err("La propuesta cambió. Vuelve a revisarla.".into());
        }
        Ok(())
    }
}

impl Shell {
    pub(super) fn form_window(self: &Rc<Self>, title: &str) -> Option<(gtk::Window, gtk::Box)> {
        let parent = self.root.root().and_downcast::<gtk::Window>()?;
        let body = column(14);
        body.add_css_class("ritmiq");
        body.add_css_class("shell");
        body.add_css_class("dialog");
        if self.root.has_css_class("light") {
            body.add_css_class("light");
        }
        let window = gtk::Window::builder()
            .transient_for(&parent)
            .title(title)
            .destroy_with_parent(true)
            .modal(true)
            .default_width(510)
            .child(&body)
            .build();
        let top = row(12);
        top.append(&text(title, "section-title"));
        let close = ui::icon_button(Icon::X, "Cerrar");
        close.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| window.close()
        ));
        top.append(&close);
        body.append(&top);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            window,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, k, _, _| {
                if k == gtk::gdk::Key::Escape {
                    window.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        ));
        window.add_controller(keys);
        Some((window, body))
    }
    pub(super) fn edit_metadata(self: &Rc<Self>, index: usize) {
        let Some(id) = self.catalog.borrow().cloud.tracks.get(&index).map(|t| t.id) else {
            return;
        };
        self.social_task(move|api|api.post::<Value>("rest/v1/rpc/music_access",json!({"p_track":id})),move|s,access|{
            if val(&access,"version").is_empty(){s.notify("La canción ya no está en la cuenta.");return;}
            let Some((window,body))=s.form_window("Editar información musical")else{return};
            let fields=[("Título","title"),("Artista","artist"),("Álbum","album"),("Portada HTTPS","cover_url")].map(|(caption,key)|{
                body.append(&label(caption,"secondary"));
                community::field(&body,caption,val(&access,key),if key=="cover_url"{2048}else{500})
            });
            let status=label("","error");
            status.set_wrap(true);status.set_max_width_chars(45);
            body.append(&status);
            let mut actions=vec![("Guardar para mí","personal")];
            if access["can_edit"]==true{actions.push(("Publicar en el catálogo","catalog"));}else{actions.push(("Guardar y sugerir a administración","suggest"));}
            if access["can_restore"]==true{actions.push(("Restaurar original","restore"));}
            let epoch=s.cloud.epoch.get();
            for (caption,action) in actions{
                let b=community::button(caption,Icon::Check);
                let fields=fields.clone();
                let original=access.clone();
                let status=status.clone();
                s.click(&b,glib::clone!(#[weak]window,move|s|{
                    let values=fields.each_ref().map(|f|f.text().to_string());
                    let payload=match edit_payload(id,&original,action,values){
                        Ok(v)=>v,Err(e)=>{status.set_label(&e);return;}
                    };
                    let scope=match action{
                        "catalog"=>"Actualizarás tu biblioteca y el catálogo global.",
                        "suggest"=>"Se guardará para ti y se enviará una propuesta para revisión.",
                        _=>"El cambio afectará solo a tu biblioteca.",
                    };
                    let preview=if action=="restore"{"Se recuperarán los metadatos anteriores a tu primera edición.".to_owned()}else{
                        format!("{} · {}\n→ {} · {}\nÁlbum: {}\nPortada: {}\n\n{scope}",
                            val(&original,"title"),val(&original,"artist"),val(&payload,"p_title"),val(&payload,"p_artist"),
                            val(&payload,"p_album"),if original["cover_url"]==payload["p_cover"]{"sin cambios"}else if val(&payload,"p_cover").is_empty(){"sin portada"}else{"nueva URL"})
                    };
                    let weak=Rc::downgrade(s);
                    ui::confirm(&window,caption,&preview,"Confirmar",glib::clone!(#[weak]window,move||{
                        let Some(s)=weak.upgrade().filter(|s|s.cloud.epoch.get()==epoch)else{return};
                        let data=payload.clone();
                        let dialog=window.downgrade();
                        s.social_task(move|api|api.post::<Value>("rest/v1/rpc/music_edit",data),move|s,_|{
                            if let Some(dialog)=dialog.upgrade(){dialog.close();}
                            s.synchronize(None,false);
                        });
                    }));
                }));
                body.append(&b);
            }
            window.present();
        });
    }

    pub(super) fn review_music(self: &Rc<Self>) {
        self.social_task(
            |api| api.post::<Value>("rest/v1/rpc/music_review", json!({})),
            |s, data| {
                let Some((window, body)) = s.form_window("Revisar información musical") else {
                    return;
                };
                let changes = data["changes"].as_array().cloned().unwrap_or_default();
                let inbox = data["inbox"].as_array().cloned().unwrap_or_default();
                body.append(&label(
                    &format!(
                        "{} cambios posibles · {} sugerencias",
                        changes.len(),
                        inbox.len()
                    ),
                    "secondary",
                ));
                let rows = column(16);
                let epoch = s.cloud.epoch.get();
                for (admin, items) in [(true, inbox), (false, changes)] {
                    for change in items {
                        let (old, artist, new, performer) = if admin {
                            ("previous", "previous_artist", "title", "artist")
                        } else {
                            ("title", "artist", "proposed", "performer")
                        };
                        let preview = format!(
                            "{} · {}\n→ {} · {}",
                            val(&change, old),
                            val(&change, artist),
                            val(&change, new),
                            val(&change, performer)
                        );
                        let card = column(8);
                        community::note(&card, &preview);
                        let actions = row(8);
                        for (caption, approve) in if admin {
                            vec![
                                ("Aprobar para todos", Some(true)),
                                ("Rechazar", Some(false)),
                            ]
                        } else {
                            vec![("Aplicar a mi biblioteca", None)]
                        } {
                            let b = community::button(caption, Icon::Check);
                            let change = change.clone();
                            let preview = preview.clone();
                            s.click(
                                &b,
                                glib::clone!(
                                    #[weak]
                                    window,
                                    move |s| {
                                        let weak = Rc::downgrade(s);
                                        let item = change.clone();
                                        ui::confirm(
                                            &window,
                                            caption,
                                            &preview,
                                            "Confirmar",
                                            glib::clone!(
                                                #[weak]
                                                window,
                                                move || {
                                                    let Some(s) = weak
                                                        .upgrade()
                                                        .filter(|s| s.cloud.epoch.get() == epoch)
                                                    else {
                                                        return;
                                                    };
                                                    let item = item.clone();
                                                    let dialog = window.downgrade();
                                                    s.social_task(
                                                        move |api| {
                                                            apply_review(&api, item, approve)
                                                        },
                                                        move |s, _| {
                                                            if let Some(dialog) = dialog.upgrade() {
                                                                dialog.close();
                                                            }
                                                            s.synchronize(None, false);
                                                        },
                                                    );
                                                }
                                            ),
                                        );
                                    }
                                ),
                            );
                            actions.append(&b);
                        }
                        card.append(&actions);
                        rows.append(&card);
                    }
                }
                let scroller = scroll("review-list");
                scroller.set_min_content_height(300);
                scroller.set_child(Some(&rows));
                body.append(&scroller);
                window.present();
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_require_permission_and_snapshot() {
        let id = Uuid::new_v4();
        let fields = ["A".into(), "B".into(), "".into(), "".into()];
        let mut access = json!({"can_edit":false,"version":"v1"});
        assert!(edit_payload(id, &access, "catalog", fields.clone()).is_err());
        assert!(edit_payload(id, &access, "restore", fields.clone()).is_err());
        assert_eq!(
            edit_payload(id, &access, "suggest", fields.clone()).unwrap()["p_version"],
            "v1"
        );
        access["can_edit"] = json!(true);
        assert_eq!(
            edit_payload(id, &access, "catalog", fields).unwrap()["p_track"],
            json!(id)
        );
    }
    #[test]
    fn decisions_use_approved_version_and_distinct_rpc() {
        let (api, mock) = social::mock(
            Uuid::new_v4(),
            vec![
                ("POST /rest/v1/rpc/music_apply", json!(1)),
                ("POST /rest/v1/rpc/music_decide", Value::Null),
            ],
        );
        let item = json!({"id":Uuid::new_v4(),"proposed":"A","updated_at":"v1","performer":"B"});
        apply_review(&api, item.clone(), None).unwrap();
        apply_review(&api, item.clone(), Some(false)).unwrap();
        let calls = mock.join().unwrap();
        assert_eq!(calls[0].1["p_items"][0], item);
        assert_eq!(calls[1].1["p_approve"], false);
    }
}
