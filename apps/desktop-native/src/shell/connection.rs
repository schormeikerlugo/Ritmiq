use super::*;
use reqwest::blocking::Client;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

const PC: &str = "http://127.0.0.1:3939";
pub(super) struct Tunnel(std::process::Child);
impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn launch_tunnel() -> Result<Tunnel, &'static str> {
    use std::{
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };
    let token = glib::user_config_dir().join("ritmiq-native/cloudflared.token");
    if !token
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0 && m.permissions().mode() & 0o077 == 0)
    {
        return Err(
            "Configura el archivo privado ritmiq-native/cloudflared.token con permisos 600.",
        );
    }
    let http = remote::client().map_err(|_| "No se pudo comprobar el servidor.")?;
    if !cortex::health(&http, PC) {
        return Err("Primero inicia el servicio local de Ritmiq en el puerto 3939.");
    }
    Command::new("cloudflared")
        .args(["tunnel", "--no-autoupdate", "run", "--token-file"])
        .arg(token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Tunnel)
        .map_err(|_| "No se pudo iniciar cloudflared. Comprueba su instalación.")
}
const MODES: [&str; 4] = ["auto", "cortex", "pc", "https"];
#[derive(Default)]
struct State {
    mode: usize,
    cache: Option<(Instant, Option<&'static str>)>,
    unavailable: std::collections::HashMap<&'static str, Instant>,
    tickets: std::collections::HashMap<String, (Instant, reqwest::Url)>,
    fallback: std::collections::VecDeque<Instant>,
}
#[derive(Default)]
pub(super) struct Route(Mutex<State>);
impl Route {
    fn preferred(&self) -> &'static str {
        let Ok(state) = self.0.lock() else {
            return "…";
        };
        match state.cache.map(|(_, url)| url) {
            Some(Some(PC)) => "Mi PC",
            Some(Some(_)) => "LAN",
            Some(None) => "Túnel HTTPS",
            None if state.mode == 3 => "Túnel HTTPS",
            None => "…",
        }
    }
    pub fn allow_fallback(&self) -> bool {
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        state
            .fallback
            .retain(|t| t.elapsed() < Duration::from_secs(60));
        if state.fallback.len() >= 6 {
            return false;
        }
        state.fallback.push_back(Instant::now());
        true
    }
    pub fn can_query(&self, action: &'static str) -> bool {
        self.0.lock().is_ok_and(|s| {
            [action, "*"]
                .iter()
                .all(|key| s.unavailable.get(key).is_none_or(|t| Instant::now() >= *t))
        })
    }
    pub fn backoff(&self, action: &'static str) {
        if let Ok(mut state) = self.0.lock() {
            state.unavailable.insert(
                action,
                Instant::now() + Duration::from_secs(if action == "*" { 120 } else { 15 }),
            );
        }
    }
    pub fn cached_ticket(&self, key: &str) -> Option<reqwest::Url> {
        let state = self.0.lock().ok()?;
        state
            .tickets
            .get(key)
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(240))
            .map(|(_, url)| url.clone())
    }
    pub fn save_ticket(&self, key: String, url: reqwest::Url) {
        if let Ok(mut state) = self.0.lock() {
            if state.tickets.len() >= 64 {
                state.tickets.clear();
            }
            state.tickets.insert(key, (Instant::now(), url));
        }
    }
    pub fn https_only(&self) -> bool {
        self.0.lock().is_ok_and(|s| s.mode == 3)
    }
    pub fn set(&self, mode: &str) {
        if let Ok(mut state) = self.0.lock() {
            state.mode = MODES.iter().position(|m| *m == mode).unwrap_or_default();
            state.cache = None;
            state.tickets.clear();
            state.unavailable.clear();
        }
    }
    pub fn direct_failed(&self, base: &str) {
        if let Ok(mut state) = self.0.lock()
            && state
                .cache
                .is_some_and(|(_, selected)| selected == Some(base))
        {
            state.cache = Some((Instant::now(), None));
        }
    }
    pub fn direct(&self, http: &Client) -> Option<&'static str> {
        let mode = {
            let state = self.0.lock().ok()?;
            if let Some((at, url)) = state.cache
                && at.elapsed()
                    < Duration::from_secs(if url == Some(cortex::HOME) || state.mode == 3 {
                        45
                    } else {
                        8
                    })
            {
                return url;
            }
            state.mode
        };
        let selected = match mode {
            3 => None,
            2 => cortex::health(http, PC).then_some(PC),
            1 => cortex::available(http).then_some(cortex::HOME),
            _ => {
                let (send, recv) = std::sync::mpsc::channel();
                for base in [PC, cortex::HOME] {
                    let http = http.clone();
                    let send = send.clone();
                    std::thread::spawn(move || {
                        if cortex::health(&http, base) {
                            let _ = send.send(base);
                        }
                    });
                }
                drop(send);
                recv.recv_timeout(Duration::from_millis(1050)).ok()
            }
        };
        if let Ok(mut state) = self.0.lock()
            && state.mode == mode
        {
            state.cache = Some((Instant::now(), selected));
        }
        selected
    }
}

impl Shell {
    pub(super) fn update_route_label(&self) {
        let Some(widget) = self.cloud.transfers.route_label.upgrade() else {
            return;
        };
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let (prefix, route) = if let Some(route) = self.transfer_route() {
            ("Transferencia", route)
        } else if self.on_tv() {
            ("Salida de audio", "TV")
        } else if let Some(route) = self.sound.route.get() {
            ("Reproducción", route)
        } else {
            ("Ruta de audio prevista", api.route.preferred())
        };
        let title = match route {
            "Túnel HTTPS" => "Túnel",
            "Archivo local" | "Copia temporal" => "Local",
            s => s,
        };
        if widget.text() != title {
            widget.set_text(title);
            if route == "LAN" {
                widget.add_css_class("direct")
            } else {
                widget.remove_css_class("direct")
            }
        }
        widget.set_tooltip_text(Some(&format!("{prefix}: {route}")));
    }
    fn refresh_route(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        if api.realtime_url().is_err() {
            return;
        }
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        glib::spawn_future_local(async move {
            let _ = gtk::gio::spawn_blocking(move || api.route.direct(&api.api.http)).await;
            if let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) {
                s.update_route_label();
            }
        });
    }
    pub(super) fn route_indicator(self: &Rc<Self>) {
        let widget = label("…", "route-status");
        widget.set_valign(Align::Center);
        self.account_slot.append(&widget);
        self.cloud.transfers.route_label.set(Some(&widget));
        self.update_route_label();
        self.refresh_route();
        let weak = Rc::downgrade(self);
        let indicator = widget.downgrade();
        glib::timeout_add_seconds_local(15, move || {
            let (Some(s), Some(widget)) = (weak.upgrade(), indicator.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if widget.parent().is_none() {
                return glib::ControlFlow::Break;
            }
            if widget.is_mapped() {
                s.update_route_label();
                if s.transfer_route().is_none()
                    && widget
                        .root()
                        .and_downcast::<gtk::Window>()
                        .is_some_and(|w| w.is_active())
                {
                    s.refresh_route();
                }
            }
            glib::ControlFlow::Continue
        });
    }
    pub(super) fn connection_settings(self: &Rc<Self>, page: &gtk::Box) {
        page.append(&heading("Conexión", 2));
        let mode = self.option_value("audio-server").unwrap_or_default();
        let index = MODES.iter().position(|m| *m == mode).unwrap_or_default();
        let server =
            gtk::DropDown::from_strings(&["Más rápido", "Cortex 24/7", "Mi PC", "Solo HTTPS"]);
        server.set_selected(index as u32);
        server.update_property(&[gtk::accessible::Property::Label("Servidor de reproducción")]);
        let weak = Rc::downgrade(self);
        server.connect_selected_notify(move |input| {
            let Some(s) = weak.upgrade() else { return };
            let Some(&mode) = MODES.get(input.selected() as usize) else {
                return;
            };
            if let Some(api) = s.cloud.session.borrow().as_ref() {
                api.route.set(mode);
            }
            s.save_option("audio-server", mode);
            s.refresh_route();
            s.clear_preload();
            s.cloud.art.borrow().clear();
        });
        let line = row(12);
        line.append(&text("Servidor de reproducción", "track-title"));
        line.append(&server);
        page.append(&line);
        community::note(
            page,
            "Mi PC requiere el servicio local en el puerto 3939. Si no responde, se usa Cortex por HTTPS.",
        );
        let buttons = row(8);
        let devices = community::button("Dispositivos", Icon::Users);
        self.click(&devices, |s| s.paired_devices());
        buttons.append(&devices);
        let check = community::button("Diagnóstico", Icon::RefreshCw);
        self.click(&check, |s| {
            let last = s
                .sound
                .latency
                .lock()
                .ok()
                .and_then(|sample| *sample)
                .map(|(route, ms)| format!(" · Primer PCM ({route}): {ms} ms"))
                .unwrap_or_default();
            s.social_task(
                move |api| {
                    let name = match api.route.direct(&api.api.http) {
                        Some(PC) => "Mi PC",
                        Some(_) => "Cortex en red local",
                        None if cortex::health(&api.api.http, remote::CORTEX) => "Cortex HTTPS",
                        None => "Sin respuesta de Cortex",
                    };
                    Ok(format!(
                        "{name} · Audio progresivo: {}{last}",
                        if crate::audio::Engine::supports_http() {
                            "disponible"
                        } else {
                            "falta souphttpsrc"
                        }
                    ))
                },
                |s, result| s.notify(&result),
            );
        });
        buttons.append(&check);
        page.append(&buttons);
        let music = community::button("Cuenta de YouTube", Icon::User);
        music.set_halign(Align::Start);
        self.click(&music, |s| s.music_account());
        page.append(&music);
        let active = self.tunnel.borrow().is_some();
        let tunnel = community::button(
            if active {
                "Detener túnel de Cloudflare"
            } else {
                "Iniciar túnel de Cloudflare"
            },
            Icon::Radio,
        );
        tunnel.set_halign(Align::Start);
        self.click(&tunnel,move|s|{
            if active{s.tunnel.take();s.page(false);return;}
            let weak=Rc::downgrade(s);let epoch=s.cloud.epoch.get();
            ui::confirm(&s.root,"Acceso remoto","Se iniciará el túnel configurado en Cloudflare. Confirma que sus rutas públicas corresponden únicamente al servidor de Ritmiq que quieres compartir.","Iniciar",move||{
                let Some(s)=weak.upgrade().filter(|s|s.cloud.epoch.get()==epoch && s.tunnel.borrow().is_none())else{return};
                let weak=Rc::downgrade(&s);
                glib::spawn_future_local(async move{
                    let result=gtk::gio::spawn_blocking(launch_tunnel).await;
                    let Some(s)=weak.upgrade().filter(|s|s.cloud.epoch.get()==epoch)else{return};
                    match result{
                        Ok(Ok(tunnel))=>{
                            let pid=tunnel.0.id();
                            s.tunnel.replace(Some(tunnel));
                            if *s.view.borrow()==View::Settings{s.page(false);}
                            glib::timeout_add_seconds_local(3,move||{
                                let Some(s)=weak.upgrade()else{return glib::ControlFlow::Break};
                                {
                                    let mut current=s.tunnel.borrow_mut();
                                    let Some(t)=current.as_mut().filter(|t|t.0.id()==pid)else{return glib::ControlFlow::Break};
                                    if matches!(t.0.try_wait(),Ok(None)){return glib::ControlFlow::Continue;}
                                    current.take();
                                }
                                if *s.view.borrow()==View::Settings{s.page(false);}
                                s.notify("El túnel se cerró. Revisa la configuración de Cloudflare.");
                                glib::ControlFlow::Break
                            });
                        }
                        Ok(Err(e))=>s.notify(e),
                        Err(_)=>s.notify("No se pudo iniciar el túnel."),
                    }
                });
            });
        });
        page.append(&tunnel);
    }
    pub(super) fn artwork_settings(self: &Rc<Self>, page: &gtk::Box) {
        let summary = label("Calculando espacio…", "secondary");
        summary.set_wrap(true);
        summary.set_max_width_chars(58);
        page.append(&summary);
        self.manage_cache(&summary, false, false);
        let buttons = row(8);
        let optimize = community::button("Optimizar almacenamiento", Icon::RefreshCw);
        let status = summary.clone();
        self.click(&optimize, move |s| s.manage_cache(&status, false, true));
        buttons.append(&optimize);
        let clear = community::button("Limpiar caché", Icon::Trash2);
        self.click(&clear,move|s|{
            let weak=Rc::downgrade(s);let status=summary.clone();let epoch=s.cloud.epoch.get();
            ui::confirm(&s.root,"Limpiar caché","Se eliminarán el audio temporal, las portadas y las búsquedas de este perfil. Se conservarán las descargas personales y las playlists.","Limpiar",move||{
                if let Some(s)=weak.upgrade().filter(|s|s.cloud.epoch.get()==epoch){
                    s.suggestions.reset();s.clear_search_cache();
                    s.manage_cache(&status,true,false);
                }
            });
        });
        buttons.append(&clear);
        page.append(&buttons);
        if self.connected() {
            let prepare = community::button("Guardar portadas de mis descargas", Icon::Download);
            prepare.set_halign(Align::Start);
            self.click(&prepare, |s| s.warm_art());
            page.append(&prepare);
        }
    }

    fn manage_cache(self: &Rc<Self>, label: &gtk::Label, clear: bool, optimize: bool) {
        let art = self.cloud.art.borrow().clone();
        let owner = self.cloud.session.borrow().as_ref().map(|api| api.owner);
        let status = label.downgrade();
        let search = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .map_or(0, |db| db.search_bytes(&self.owner()));
        glib::spawn_future_local(async move {
            let info = art.storage(clear, optimize).await;
            let audio = gtk::gio::spawn_blocking(move || {
                owner.map_or(0, |id| audio_cache::manage(id, clear))
            })
            .await
            .unwrap_or_default();
            if let Some(status) = status.upgrade() {
                status.set_label(&format!(
                    "{} · Búsquedas: {:.1} MiB · Audio temporal: {:.1} MiB",
                    info.as_deref().unwrap_or("Caché de imágenes no disponible"),
                    search as f64 / 1048576.,
                    audio as f64 / 1048576.
                ));
            }
        });
    }
    fn paired_devices(self: &Rc<Self>) {
        self.social_task(|api|api.devices(None),|s,data|{
            let Some((win,body))=s.form_window("Dispositivos de mi cuenta")else{return};
            let list=column(8);
            for kind in ["pending","devices"]{
                for device in data[kind].as_array().into_iter().flatten(){
                    if device["supabase_user_id"]!=data["userId"]{continue;}
                    let Some(id)=device["device_id"].as_str()else{continue};
                    let title=device["display_name"].as_str().unwrap_or("Dispositivo");
                    let pending=kind=="pending";
                    let status=if pending{"Solicitud pendiente"}else{device["status"].as_str().unwrap_or("Vinculado")};
                    let line=community::detail(Icon::User,title,status);
                    for (action,caption) in if pending {vec![("approve","Aprobar"),("reject","Rechazar")]}else{vec![("revoke","Revocar")]}{
                        let button=community::button(caption,Icon::Check);
                        let id=id.to_owned();
                        let prompt=if pending{format!("{caption} «{title}». Comprueba que el PIN {} corresponde al equipo que intentas vincular.",device["pin"].as_str().unwrap_or("–"))}else{format!("¿Revocar el acceso de «{title}»?")};
                        let epoch=s.cloud.epoch.get();
                        s.click(&button,glib::clone!(#[weak]win,move|s|{
                            let weak=Rc::downgrade(s);let id=id.clone();
                            ui::confirm(&win,caption,&prompt,"Confirmar",glib::clone!(#[weak]win,move||{
                                let Some(s)=weak.upgrade().filter(|s|s.cloud.epoch.get()==epoch)else{return};
                                let id=id.clone();
                                win.close();
                                s.social_task(move|api|api.devices(Some((action,&id))),|s,_|s.paired_devices());
                            }));
                        }));
                        line.append(&button);
                    }
                    list.append(&line);
                }
            }
            if list.first_child().is_none(){community::note(&list,"No hay equipos vinculados ni solicitudes pendientes.");}
            let frame=scroll("devices");frame.set_min_content_height(260);frame.set_child(Some(&list));body.append(&frame);
            win.present();
        });
    }
}

#[test]
fn cache_is_bounded_and_endpoint_failures_are_independent() {
    let route = Route::default();
    let url = reqwest::Url::parse("https://example.invalid/test").unwrap();
    route.backoff("music");
    assert!(route.can_query("ticket"));
    assert!(!route.can_query("music"));
    for i in 0..65 {
        route.save_ticket(i.to_string(), url.clone());
    }
    assert!(route.cached_ticket("0").is_none());
    assert_eq!(route.cached_ticket("64"), Some(url));
    route.set("https");
    assert!(route.cached_ticket("64").is_none());
    assert!(route.can_query("music"));
}

#[test]
fn https_mode_does_not_probe_lan() {
    let route = Route::default();
    route.set("https");
    assert!(route.direct(&remote::client().unwrap()).is_none());
    route.set("pc");
    assert!(route.0.lock().unwrap().cache.is_none());
}
#[test]
fn failed_lan_selection_expires_before_successful_routes() {
    let route = Route::default();
    route.0.lock().unwrap().cache = Some((Instant::now(), Some(cortex::HOME)));
    assert_eq!(route.preferred(), "LAN");
    route.direct_failed(PC);
    assert_eq!(route.preferred(), "LAN");
    route.direct_failed(cortex::HOME);
    assert_eq!(route.preferred(), "Túnel HTTPS");
    assert_eq!(route.direct(&remote::client().unwrap()), None);
    route.set("https");
    assert_eq!(route.preferred(), "Túnel HTTPS");
}
