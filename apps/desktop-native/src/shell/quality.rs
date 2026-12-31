use super::{ranking::Evidence, social::Shared, *};
use serde_json::{Value, json};

const REASONS: [(&str, &str); 8] = [
    ("preferred", "Proponer como versión de estudio"),
    ("intro", "Introducción hablada"),
    ("outro", "Audio adicional al final"),
    ("different", "Es otra versión"),
    ("cover", "Es un cover"),
    ("incomplete", "Está incompleta"),
    ("poor", "Mala calidad de audio"),
    ("artist", "Artista incorrecto"),
];

impl Shell {
    pub(super) fn quality_dialog(self: &Rc<Self>, track: Shared, info: Evidence) {
        let Some((win, body)) = self.form_window("Detalles de la versión") else {
            return;
        };
        body.append(&text(&track.title, "section-title"));
        community::note(&body, &info.caption(&track));
        if !info.raw.is_empty() {
            community::note(
                &body,
                &format!("Publicación: {} · {}", info.raw, info.channel),
            );
        }
        let actual = quick_search::duration(track.duration_seconds);
        let duration = if let Some(sec) = info.reference {
            format!(
                "Duración: {actual} · Referencia: {} ({})",
                model::time(sec),
                info.source
            )
        } else {
            format!("Duración: {actual} · Sin duración de referencia fiable")
        };
        community::note(&body, &duration);
        if let Some(id) = self.catalog.borrow().by_video(&track.yt_id)
            && self.catalog.borrow().media[id].path.is_some()
        {
            let check = community::button("Analizar archivo local", Icon::Music);
            let reference = info.reference;
            self.click(
                &check,
                glib::clone!(
                    #[weak]
                    win,
                    move |s| {
                        win.close();
                        s.inspect_local(id, reference);
                    }
                ),
            );
            body.append(&check);
        }
        if let Some(isrc) = &info.isrc {
            community::note(&body, &format!("ISRC de referencia: {isrc}"));
        }
        let choices = gtk::DropDown::from_strings(&REASONS.map(|(_, label)| label));
        choices.update_property(&[gtk::accessible::Property::Label("Motivo de la propuesta")]);
        body.append(&choices);
        let send = community::button("Enviar a revisión", Icon::Check);
        let epoch = self.cloud.epoch.get();
        self.click(&send,glib::clone!(#[weak]win,move|s|{
            let Some(&(reason,caption))=REASONS.get(choices.selected() as usize)else{return};
            let weak=Rc::downgrade(s);
            let report=json!({"p_video":track.yt_id,"p_reason":reason,"p_metadata":{
                "title":track.title,"artist":track.artist,"album":info.album,"duration":track.duration_seconds,
                "reference":info.reference,"source":info.source,"isrc":info.isrc}});
            ui::confirm(&win,"Enviar a revisión",&format!("{caption}: {}. Administración revisará la propuesta antes de modificar la clasificación compartida.",track.title),"Enviar",glib::clone!(#[weak]win,move||{
                let Some(s)=weak.upgrade().filter(|s|s.cloud.epoch.get()==epoch)else{return};
                let payload=report.clone();
                win.close();
                s.social_task(move|api|api.rpc_void("audio_report",payload),|s,_|s.notify("Propuesta enviada a revisión."));
            }));
        }));
        body.append(&send);
        win.present();
    }
    pub(super) fn review_audio(self: &Rc<Self>) {
        self.social_task(
            |api| api.post::<Vec<Value>>("rest/v1/rpc/audio_inbox", json!({})),
            |s, rows| {
                let Some((win, body)) = s.form_window("Revisión de audio") else {
                    return;
                };
                let list = column(12);
                if rows.is_empty() {
                    community::note(&list, "No hay propuestas disponibles para tu cuenta.");
                }
                for row_data in rows {
                    let Some(id) = row_data["id"].as_str() else {
                        continue;
                    };
                    let meta = &row_data["metadata"];
                    let field = |k: &str| meta[k].as_str().unwrap_or_default();
                    let Some(&(_, reason)) = REASONS.iter().find(|(k, _)| row_data["reason"] == *k)
                    else {
                        continue;
                    };
                    let description = format!(
                        "{} · {} · {}\n{} · {} · Referencia {} ({})\n{}",
                        field("title"),
                        field("artist"),
                        field("album"),
                        row_data["video"].as_str().unwrap_or_default(),
                        quick_search::duration(meta["duration"].as_u64()),
                        quick_search::duration(meta["reference"].as_u64()),
                        field("source"),
                        reason
                    );
                    community::note(&list, &description);
                    let actions = row(8);
                    for (approve, title) in [(true, "Aprobar"), (false, "Rechazar")] {
                        let b = community::button(title, Icon::Check);
                        let epoch = s.cloud.epoch.get();
                        let id = id.to_owned();
                        let description = description.clone();
                        s.click(
                            &b,
                            glib::clone!(
                                #[weak]
                                win,
                                move |s| {
                                    let weak = Rc::downgrade(s);
                                    let id = id.clone();
                                    ui::confirm(
                                        &win,
                                        title,
                                        &description,
                                        "Confirmar",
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
                                                let data = json!({"p_id":id,"p_approve":approve});
                                                win.close();
                                                s.social_task(
                                                    move |api| api.rpc_void("audio_decide", data),
                                                    |s, _| {
                                                        s.clear_search_cache();
                                                        s.notify("Revisión guardada.");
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
                    list.append(&actions);
                }
                let frame = scroll("audio-review");
                frame.set_min_content_height(300);
                frame.set_child(Some(&list));
                body.append(&frame);
                win.present();
            },
        );
    }
}
