use super::*;
use super::{
    cortex::{Progress, destination},
    store::Result,
};
use futures_util::stream::{FuturesUnordered, StreamExt};
use gtk::gio;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Clone)]
struct Pending {
    track: Uuid,
    video: String,
    title: String,
    artist: String,
    reason: String,
}

#[derive(Default)]
struct Batch {
    completed: usize,
    failed: usize,
    stopped: Option<String>,
}

impl Batch {
    fn finish(&mut self, result: &Result<()>) {
        match result {
            Ok(()) => self.completed += 1,
            Err(message) => {
                self.failed += 1;
                if cortex::stops_batch(message) {
                    self.stopped = Some(message.clone());
                }
            }
        }
    }
    fn summary(&self, total: usize) -> String {
        let mut message = format!("Descargas: {}/{} completadas.", self.completed, total);
        if self.failed != 0 {
            message.push_str(&format!(" {} fallidas. Revisa Descargas.", self.failed));
        }
        if let Some(reason) = &self.stopped {
            message.push(' ');
            message.push_str(reason);
        } else if self.completed + self.failed < total {
            message.push_str(" Lote cancelado.");
        }
        message
    }
}

pub(super) enum Source {
    File(PathBuf),
    Stream(reqwest::Url),
}
enum Preview {
    Copy(cortex::Transfer),
    Stream(reqwest::Url),
}

#[derive(Default)]
pub(super) struct Transfers {
    pub(super) route_label: glib::WeakRef<gtk::Label>,
    warm: RefCell<Option<(Uuid, std::time::Instant, reqwest::Url)>>,
    scheduled: Cell<Option<(u64, usize)>>,
    queue: RefCell<Option<Arc<Progress>>>,
    fetch: RefCell<Option<Arc<Progress>>>,
    preview: RefCell<Option<(usize, NamedTempFile)>>,
    confirming: Cell<bool>,
}

impl Shell {
    pub(super) fn transfer_route(&self) -> Option<&'static str> {
        let transfers = &self.cloud.transfers;
        for task in [&transfers.queue, &transfers.fetch] {
            if let Some(active) = task.borrow().as_ref()
                && let Some(route) = active.reading().route
            {
                return Some(route);
            }
        }
        None
    }
    pub(super) fn cancel_stream(&self) {
        self.clear_preload();
        if let Some(task) = self.cloud.transfers.fetch.take() {
            task.cancelled.store(true, Ordering::Relaxed);
        }
    }
    pub(super) fn cancel_transfers(&self) {
        self.cancel_stream();
        let t = &self.cloud.transfers;
        if let Some(task) = t.queue.take() {
            task.cancelled.store(true, Ordering::Relaxed);
        }
        t.preview.take();
        t.confirming.set(false);
    }

    pub(super) fn clear_preload(&self) {
        self.cloud.transfers.warm.take();
        self.cloud.transfers.scheduled.take();
    }

    // Obtain short-lived grants in one call. Never fetch audio speculatively.
    pub(super) fn preload_next(self: &Rc<Self>, ms: u64) {
        let p = self.player.borrow();
        if !p.playing
            || p.queue.shuffle != 0
            || p.queue.repeat_mode == 2
            || p.duration_ms.is_none_or(|d| d <= ms || d - ms > 15_000)
        {
            return;
        }
        let Some(&next) = p.tracks.get(p.queue.index as usize + 1) else {
            return;
        };
        let key = (p.revision, next);
        if self.cloud.transfers.scheduled.get() == Some(key) {
            return;
        }
        self.cloud.transfers.scheduled.set(Some(key));
        let c = self.catalog.borrow();
        if c.downloaded.contains(&next) {
            return;
        }
        let Some(track) = c.cloud.tracks.get(&next).cloned() else {
            return;
        };
        let upcoming: Vec<_> = p
            .tracks
            .iter()
            .skip(p.queue.index as usize + 1)
            .take(3)
            .filter(|id| !c.downloaded.contains(id))
            .filter_map(|id| c.cloud.tracks.get(id).cloned())
            .collect();
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let id = track.id;
            let url = gio::spawn_blocking(move || {
                let upcoming: Vec<_> = upcoming
                    .into_iter()
                    .filter(|t| {
                        !t.yt
                            .as_deref()
                            .and_then(|video| audio_cache::key(api.owner, t.id, video))
                            .is_some_and(|path| audio_cache::hit(&path))
                    })
                    .collect();
                if upcoming.first().is_none_or(|t| t.id != id) {
                    return None;
                }
                api.prime_tickets(&upcoming);
                crate::audio::Engine::supports_http()
                    .then(|| api.stream_url(&track).ok())
                    .flatten()
            })
            .await;
            if let Ok(Some(url)) = url
                && let Some(s) = weak.upgrade()
                && epoch == s.cloud.epoch.get()
                && s.cloud.transfers.scheduled.get() == Some(key)
                && s.player.borrow().revision == key.0
            {
                s.cloud
                    .transfers
                    .warm
                    .replace(Some((id, std::time::Instant::now(), url)));
            }
        });
    }

    pub(super) fn preview_path(&self, id: usize) -> Option<PathBuf> {
        let t = &self.cloud.transfers;
        let mut current = t.preview.borrow_mut();
        if current.as_ref().is_some_and(|(i, _)| *i != id) {
            current.take();
        }
        current.as_ref().map(|(_, file)| file.path().to_owned())
    }

    // A one-track, non-persistent copy. It never requests an ownership receipt.
    pub(super) fn preview(self: &Rc<Self>, id: usize, stream: bool) -> bool {
        let Some(session) = self.cloud.session.borrow().clone() else {
            return false;
        };
        let Some(track) = self.catalog.borrow().cloud.tracks.get(&id).cloned() else {
            return false;
        };
        let progress = Arc::new(Progress::default());
        if let Some(old) = self.cloud.transfers.fetch.replace(Some(progress.clone())) {
            old.cancelled.store(true, Ordering::Relaxed);
        }
        let revision = self.player.borrow().revision;
        let epoch = self.cloud.epoch.get();
        let dir = glib::user_cache_dir()
            .join("ritmiq-native")
            .join(session.owner.to_string());
        let weak = Rc::downgrade(self);
        let warm = self.cloud.transfers.warm.take();
        self.cloud.transfers.scheduled.take();
        if stream
            && let Some((id_key, at, url)) = warm
            && track.id == id_key
            && at.elapsed() < Duration::from_secs(90)
        {
            self.cloud.transfers.fetch.take();
            self.open_source(id, Source::Stream(url));
            return true;
        }
        self.notify("Preparando audio desde Cortex…");
        glib::spawn_future_local(async move {
            let flag = progress.clone();
            let result = gio::spawn_blocking(move || {
                if stream
                    && crate::audio::Engine::supports_http()
                    && let Ok(url) = session.stream_url(&track)
                {
                    return Ok(Preview::Stream(url));
                }
                session
                    .transfer(&track, &dir, false, &flag)
                    .map(Preview::Copy)
            })
            .await;
            let Some(s) = weak.upgrade() else { return };
            if !s
                .cloud
                .transfers
                .fetch
                .borrow()
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &progress))
            {
                return;
            }
            s.cloud.transfers.fetch.take();
            if s.cloud.epoch.get() != epoch
                || s.player.borrow().revision != revision
                || s.position().0 != Some(id)
            {
                return;
            }
            match result {
                Ok(Ok(Preview::Stream(url))) => {
                    if s.position().2 {
                        s.open_source(id, Source::Stream(url));
                        s.update_transport();
                    }
                }
                Ok(Ok(Preview::Copy(t))) => {
                    let path = t.file.path().to_owned();
                    s.cloud.transfers.preview.replace(Some((id, t.file)));
                    if s.position().2 {
                        s.open_source(id, Source::File(path));
                        s.update_transport();
                    }
                }
                Ok(Err(e)) => s.failed(&e),
                Err(_) => s.failed("Falló la comunicación con Cortex."),
            }
        });
        true
    }

    pub(super) fn retry_receipts(self: &Rc<Self>) {
        let Some(session) = self.cloud.session.borrow().clone() else {
            return;
        };
        let t = &self.cloud.transfers;
        if t.confirming.get() {
            return;
        }
        let owner = session.owner.to_string();
        let Some(receipts) = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .and_then(|db| db.receipts(&owner).ok())
        else {
            return;
        };
        if receipts.is_empty() {
            return;
        }
        let epoch = self.cloud.epoch.get();
        t.confirming.set(true);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            for (id, receipt) in receipts {
                let session = session.clone();
                let result =
                    gio::spawn_blocking(move || session.confirm_delivery(id, receipt)).await;
                let Some(s) = weak.upgrade() else { return };
                if s.cloud.epoch.get() != epoch {
                    return;
                }
                if matches!(result, Ok(true))
                    && let Some(db) = s.cloud.store.borrow().as_ref()
                {
                    db.confirmed(&owner, receipt);
                }
            }
            if let Some(s) = weak.upgrade()
                && s.cloud.epoch.get() == epoch
            {
                s.cloud.transfers.confirming.set(false);
            }
        });
    }

    fn pending_downloads(&self) -> Vec<Pending> {
        let Some(owner) = self.cloud.session.borrow().as_ref().map(|s| s.owner) else {
            return vec![];
        };
        let Some(issues) = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .and_then(|db| db.download_issues(owner).ok())
        else {
            return vec![];
        };
        if issues.is_empty() {
            return vec![];
        }
        let c = self.catalog.borrow();
        let lookup: std::collections::HashMap<_, _> =
            c.cloud.tracks.iter().map(|(i, t)| (t.id, *i)).collect();
        issues
            .into_iter()
            .filter_map(|(id, video, reason)| {
                let track = Uuid::parse_str(&id).ok()?;
                let index = *lookup.get(&track)?;
                let song = c.media.get(index)?;
                if !c.library.contains(&index)
                    || c.cloud.tracks.get(&index)?.yt.as_deref() != Some(&video)
                    || song.path.as_ref().is_some_and(|p| p.is_file())
                {
                    return None;
                }
                Some(Pending {
                    track,
                    video,
                    title: song.title.clone(),
                    artist: song.artist.clone(),
                    reason,
                })
            })
            .collect()
    }
    fn retry_downloads(self: &Rc<Self>, only: Option<Uuid>) {
        let failed = self
            .pending_downloads()
            .into_iter()
            .filter(|item| only.is_none_or(|id| id == item.track))
            .map(|p| p.track)
            .collect::<std::collections::HashSet<_>>();
        let ids = self
            .catalog
            .borrow()
            .cloud
            .tracks
            .iter()
            .filter_map(|(idx, t)| failed.contains(&t.id).then_some(*idx))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            self.notify("No quedan descargas pendientes.");
            return;
        }
        self.transfer_batch(&ids, false);
    }
    pub(super) fn download_issues(self: &Rc<Self>, page: &gtk::Box) {
        let failed = self.pending_downloads();
        if failed.is_empty() {
            return;
        }
        let bar = row(8);
        bar.set_margin_top(12);
        bar.append(&text(&format!("Fallidas: {}", failed.len()), "track-title"));
        let review = community::button("Revisar", Icon::Info);
        self.click(&review, |s| s.review_downloads());
        bar.append(&review);
        let retry = community::button("Reintentar", Icon::RefreshCw);
        retry.set_sensitive(self.cloud.transfers.queue.borrow().is_none());
        self.click(&retry, |s| s.retry_downloads(None));
        bar.append(&retry);
        page.append(&bar);
    }
    fn review_downloads(self: &Rc<Self>) {
        let Some((win, body)) = self.form_window("Descargas fallidas") else {
            return;
        };
        let pending = self.pending_downloads();
        let parent = win.downgrade();
        let list = virtual_rows(self, pending, move |s, item| {
            let line = row(8);
            let names = column(3);
            names.set_hexpand(true);
            names.append(&text(
                &format!("{} · {}", item.title, item.artist),
                "track-title",
            ));
            let reason = text(&item.reason, "secondary");
            reason.set_tooltip_text(Some(&item.reason));
            names.append(&reason);
            line.append(&names);
            for (action, icon, title) in [
                (0, Icon::RefreshCw, "Reintentar esta canción"),
                (1, Icon::Search, "Buscar otra versión"),
                (2, Icon::X, "Quitar de la lista de fallos"),
            ] {
                let button = ui::icon_button(icon, title);
                button.set_sensitive(action == 2 || s.cloud.transfers.queue.borrow().is_none());
                let parent = parent.clone();
                let item = item.clone();
                let epoch = s.cloud.epoch.get();
                s.click(&button, move |s| {
                    if let Some(win) = parent.upgrade() {
                        win.close();
                    }
                    if s.cloud.epoch.get() != epoch {
                        return;
                    }
                    match action {
                        0 => s.retry_downloads(Some(item.track)),
                        1 => s.find_alternative(&item.title, &item.artist, &item.video),
                        _ => {
                            if let Some(owner) = s.cloud.session.borrow().as_ref().map(|a| a.owner)
                                && let Some(db) = s.cloud.store.borrow().as_ref()
                                && let Err(e) =
                                    db.download_issue(owner, item.track, &item.video, None)
                            {
                                s.notify(&e);
                            }
                            s.page(false);
                        }
                    }
                });
                line.append(&button);
            }
            line.upcast()
        });
        community::note(
            &body,
            "Reintenta una canción o busca otra versión con la lupa. Quitar un aviso no elimina la canción.",
        );
        let viewport = scroll("devices");
        viewport.set_min_content_height(260);
        viewport.set_child(Some(&list));
        body.append(&viewport);
        win.present();
    }
    pub(super) fn transfer_selection(self: &Rc<Self>, ids: &[usize]) {
        self.transfer_batch(ids, true);
    }
    pub(super) fn transfer_batch(self: &Rc<Self>, ids: &[usize], allow_remove: bool) {
        let Some(session) = self.cloud.session.borrow().clone() else {
            return;
        };
        let Some(base) = self.cloud.store.borrow().as_ref().map(|db| db.dir.clone()) else {
            return;
        };
        let catalog = self.catalog.borrow();
        let targets = ids
            .iter()
            .filter_map(|&id| {
                let identity = catalog.cloud.tracks.get(&id)?.clone();
                let dest = destination(&base, session.owner, identity.yt.as_deref()?).ok()?;
                Some((id, identity, dest))
            })
            .collect::<Vec<_>>();
        if targets.is_empty() {
            self.notify("No hay pistas de Cortex en esta selección.");
            return;
        }
        let mut missing = targets
            .iter()
            .filter(|(id, _, _)| {
                !catalog.media[*id]
                    .path
                    .as_ref()
                    .is_some_and(|path| path.is_file())
            })
            .cloned()
            .collect::<Vec<_>>();
        if missing.is_empty() {
            if !allow_remove {
                self.notify("Las descargas ya están disponibles.");
                return;
            }
            let owned = targets
                .into_iter()
                .filter(|(id, _, path)| catalog.media[*id].path.as_ref() == Some(path))
                .collect::<Vec<_>>();
            if owned.is_empty() {
                self.notify("Disponibles desde Electron. Sus archivos están protegidos.");
                return;
            }
            let weak = Rc::downgrade(self);
            let epoch = self.cloud.epoch.get();
            ui::confirm(
                &self.root,
                "Quitar descargas",
                &format!(
                    "Se quitarán {} archivos de Ritmiq Native. Se conservarán la biblioteca y los archivos de Electron.",
                    owned.len()
                ),
                "Quitar",
                move || {
                    if let Some(s) = weak.upgrade()
                        && s.cloud.epoch.get() == epoch
                    {
                        let mut catalog = s.catalog.borrow_mut();
                        for (id, _, path) in &owned {
                            if catalog.media[*id].path.as_ref() == Some(path)
                                && std::fs::remove_file(path).is_ok()
                            {
                                catalog.media[*id].path = None;
                                catalog.downloaded.remove(id);
                            }
                        }
                        drop(catalog);
                        s.persist();
                        s.selection_mode(false);
                    }
                },
            );
            return;
        }
        drop(catalog);
        let progress = Arc::new(Progress::default());
        if self.cloud.transfers.queue.borrow().is_some() {
            self.notify("Ya hay descargas en curso.");
            return;
        }
        self.cloud.transfers.queue.replace(Some(progress.clone()));
        self.selection_mode(false);
        let panel = row(14);
        panel.set_halign(Align::Center);
        panel.set_valign(Align::End);
        panel.set_margin_bottom(98);
        panel.add_css_class("transfer");
        let details = column(5);
        details.set_width_request(392);
        let heading = text("Preparando descarga", "track-title");
        let info = label("Solicitando permisos…", "secondary");
        info.set_xalign(0.);
        let gauge = gtk::ProgressBar::new();
        details.append(&heading);
        details.append(&info);
        details.append(&gauge);
        panel.append(&details);
        let cancel = gtk::Button::builder()
            .valign(Align::Center)
            .css_classes(["subtle"])
            .label("Cancelar")
            .build();
        let flag = progress.clone();
        cancel.connect_clicked(move |b| {
            flag.cancelled.store(true, Ordering::Relaxed);
            b.set_sensitive(false);
            b.set_label("Cancelando…");
        });
        panel.append(&cancel);
        self.root.add_overlay(&panel);
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let total = missing.len();
            let mut batch = Batch::default();
            let owner = session.owner;
            let mut cached = std::collections::HashSet::new();
            if total > 1 {
                info.set_text("Consultando caché de Cortex…");
                let videos = missing
                    .iter()
                    .filter_map(|(_, t, _)| t.yt.clone())
                    .collect::<Vec<_>>();
                let api = session.clone();
                let flag = progress.clone();
                cached = gio::spawn_blocking(move || api.download_cache(&videos, &flag))
                    .await
                    .unwrap_or_default();
                missing.sort_by_key(|(_, t, _)| !t.yt.as_ref().is_some_and(|v| cached.contains(v)));
            }
            let active = Rc::new(RefCell::new(Vec::<(usize, String, Arc<Progress>)>::new()));
            let finished = Rc::new(Cell::new(0usize));
            let timer = glib::timeout_add_local(
                Duration::from_millis(180),
                glib::clone!(
                    #[strong]
                    active,
                    #[strong]
                    finished,
                    #[strong]
                    progress,
                    #[strong]
                    weak,
                    move || {
                        let jobs = active.borrow();
                        if let Some((_, title, p)) =
                            jobs.iter().max_by_key(|(_, _, p)| p.priority())
                        {
                            let sample = p.reading();
                            progress.display(sample);
                            let fraction = sample.fraction();
                            heading.set_text(&format!(
                                "{}/{total} · {} en curso · {:.0} % · {title}",
                                finished.get(),
                                jobs.len(),
                                fraction * 100.
                            ));
                            info.set_text(&sample.label());
                            gauge.set_fraction(fraction);
                            if let Some(s) = weak.upgrade() {
                                s.update_route_label();
                            }
                        }
                        glib::ControlFlow::Continue
                    }
                ),
            );
            let mut running = FuturesUnordered::new();
            let mut next = 0;
            // Only blocking network/file work runs concurrently. SQLite and the
            // catalog are published one completion at a time on the GTK context.
            'batch: while next < total || !running.is_empty() {
                while next < total && running.len() < 3 {
                    if progress.check().is_err() {
                        break 'batch;
                    }
                    if next % 3 == 0 && total - next > 1 {
                        let api = session.clone();
                        let group = missing[next..]
                            .iter()
                            .take(3)
                            .map(|(_, t, _)| t.clone())
                            .collect::<Vec<_>>();
                        let _ = gio::spawn_blocking(move || api.prime_tickets(&group)).await;
                    }
                    let Some(shell) = weak.upgrade() else {
                        break 'batch;
                    };
                    if shell.cloud.epoch.get() != epoch || progress.check().is_err() {
                        break 'batch;
                    }
                    let index = next;
                    let (id, track, path) = &missing[index];
                    let Some(title) = shell
                        .catalog
                        .borrow()
                        .media
                        .get(*id)
                        .map(|t| t.title.clone())
                    else {
                        batch.stopped = Some(
                            "La biblioteca cambió. Vuelve a seleccionar las canciones.".into(),
                        );
                        break 'batch;
                    };
                    let worker = Arc::new(
                        progress.child(track.yt.as_ref().is_some_and(|v| cached.contains(v))),
                    );
                    active.borrow_mut().push((index, title, worker.clone()));
                    let api = session.clone();
                    let folder = path.parent().unwrap().to_path_buf();
                    let remote = track.clone();
                    let job = gio::spawn_blocking(move || {
                        api.download_with_retry(&remote, &folder, &worker)
                    });
                    running.push(async move { (index, job.await) });
                    next += 1;
                }
                let Some((index, result)) = running.next().await else {
                    break;
                };
                active.borrow_mut().retain(|(i, _, _)| *i != index);
                let (id, track, path) = &missing[index];
                let Some(s) = weak.upgrade() else { break };
                if s.cloud.epoch.get() != epoch || progress.check().is_err() {
                    break;
                }
                let result = match result {
                    Ok(Ok(t))
                        if s.catalog
                            .borrow()
                            .cloud
                            .tracks
                            .get(id)
                            .is_some_and(|current| current.yt == track.yt) =>
                    {
                        s.publish_download(*id, track.id, path.clone(), t)
                    }
                    Ok(Ok(_)) => Err("La canción cambió durante la descarga.".into()),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err("No se pudo completar la descarga.".into()),
                };
                batch.finish(&result);
                finished.set(batch.completed + batch.failed);
                if let Some(db) = s.cloud.store.borrow().as_ref()
                    && let Some(video) = track.yt.as_deref()
                    && let Err(err) = db.download_issue(
                        owner,
                        track.id,
                        video,
                        result.as_ref().err().map(String::as_str),
                    )
                {
                    batch.stopped = Some(err);
                }
                if result.is_ok() {
                    s.retry_receipts();
                }
                if batch.stopped.is_some() {
                    break;
                }
            }
            timer.remove();
            progress.cancelled.store(true, Ordering::Relaxed);
            if let Some(s) = weak.upgrade() {
                s.root.remove_overlay(&panel);
                if s.cloud.epoch.get() != epoch {
                    return;
                }
                s.cloud.transfers.queue.take();
                s.update_route_label();
                s.retry_receipts();
                if !matches!(
                    *s.view.borrow(),
                    View::EditList(..) | View::AddSongs(_) | View::Account
                ) {
                    s.page(false);
                }
                s.notify(&batch.summary(total));
            }
        });
    }

    pub(super) fn publish_download(
        &self,
        index: usize,
        id: Uuid,
        path: PathBuf,
        t: cortex::Transfer,
    ) -> Result<()> {
        let mut c = self.catalog.borrow_mut();
        if !c.library.contains(&index) || !c.cloud.tracks.get(&index).is_some_and(|r| r.id == id) {
            return Err("La canción cambió durante la descarga.".into());
        }
        if c.media[index].path.as_ref().is_some_and(|p| p.is_file()) {
            return Ok(());
        }
        t.file
            .persist_noclobber(&path)
            .map_err(|_| "No se pudo publicar el archivo sin sobrescribir otro.")?;
        let old = c.media[index].path.replace(path.clone());
        c.downloaded.insert(index);
        drop(c);
        if let Err(e) = self.checkpoint(t.receipt.map(|r| (id, r))) {
            let mut c = self.catalog.borrow_mut();
            c.media[index].path = old;
            c.downloaded.remove(&index);
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Private GTK display, mock Cortex responses and disposable profile"]
    fn isolated_transfers() {
        use super::super::community::capture;
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Instant,
        };
        assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
        gtk::init().unwrap();
        let _fonts = assets::Fonts::load().unwrap();
        theme::install().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let owner = Uuid::new_v4();
        let s = Shell::local();
        let mut db = store::Store::open(temp.path().into()).unwrap();
        db.load(&owner.to_string()).unwrap();
        s.cloud.store.replace(Some(db));
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        s.cloud
            .session
            .replace(Some(remote::Session::fixture_on(owner, port)));
        let mut c = Catalog::default();
        c.media.resize(96, c.media[0].clone());
        for id in 0..96 {
            c.library.insert(id);
            c.downloaded.remove(&id);
            c.media[id].path = None;
            c.cloud.tracks.insert(
                id,
                sync::Identity {
                    id: Uuid::new_v4(),
                    yt: Some(format!("demo{id:07}")),
                    cover_url: None,
                    metadata_edited: false,
                },
            );
        }
        s.catalog.replace(c);
        s.account();
        s.view.replace(View::Downloads);
        s.show_page();
        s.root.set_size_request(940, 680);
        let win = gtk::Window::builder()
            .decorated(false)
            .child(&s.root)
            .build();
        win.present();
        capture::settle(&s.root);
        let save = |name: &str| {
            if let Some(folder) = std::env::var_os("RITMIQ_TRANSFER_CAPTURES") {
                let dir = PathBuf::from(folder);
                std::fs::create_dir_all(&dir).unwrap();
                capture::snapshot(&s.root, dir.join(name)).unwrap();
            }
        };
        let (ready, release) = std::sync::mpsc::channel();
        let task = std::thread::spawn(move || {
            // Hold the first three connections until all slots have started.
            let mut first_three: Vec<_> = (0..3).map(|_| server.accept().unwrap().0).collect();
            let mut attempts = [0; 96];
            let mut busy = None;
            for step in 0..98 {
                let mut client = first_three
                    .pop()
                    .unwrap_or_else(|| server.accept().unwrap().0);
                let mut buf = [0; 4096];
                let len = client.read(&mut buf).unwrap();
                let first = String::from_utf8_lossy(&buf[..len]);
                let id: usize = first
                    .split("yt=demo")
                    .nth(1)
                    .unwrap()
                    .split("&confirm=1")
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap();
                attempts[id] += 1;
                if id == 2 && attempts[id] == 1 {
                    busy = Some(Instant::now());
                    write!(client,"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 3\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else if id == 1 && attempts[id] == 1 {
                    let body = r#"{"error":"video_unavailable"}"#;
                    write!(client,"HTTP/1.1 502 Bad Gateway\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                } else {
                    write!(client,"HTTP/1.1 200 OK\r\nContent-Type: audio/mp4\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n").unwrap();
                    let mut data = vec![0; 524288];
                    data[..12].copy_from_slice(b"\0\0\0\x10ftypM4A ");
                    client.write_all(&data).unwrap();
                    if id == 2 {
                        assert!(busy.unwrap().elapsed() >= Duration::from_secs(3));
                    }
                    if id == 0 {
                        release.recv_timeout(Duration::from_secs(12)).unwrap();
                    }
                    client.write_all(&data).unwrap();
                }
                if step == 97 {
                    assert_eq!(id, 1);
                }
            }
            assert_eq!(attempts[2], 2);
            assert_eq!(attempts[1], 2);
            assert!(attempts[3..].iter().all(|n| *n == 1));
        });
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(25);
            while !ready() {
                assert!(Instant::now() < deadline, "Tiempo de espera agotado");
                glib::MainContext::default()
                    .block_on(glib::timeout_future(Duration::from_millis(12)));
            }
        };
        let started = Instant::now();
        s.transfer_batch(&(0..96).collect::<Vec<_>>(), false);
        until(&|| {
            s.cloud
                .transfers
                .queue
                .borrow()
                .as_ref()
                .is_some_and(|p| p.reading().fraction() >= 0.5)
        });
        glib::MainContext::default().block_on(glib::timeout_future(Duration::from_millis(450)));
        capture::settle(&s.root);
        capture::settle(&s.root);
        assert_eq!(s.transfer_route(), Some("Mi PC"));
        save("progress.png");
        ready.send(()).unwrap();
        until(&|| s.cloud.transfers.queue.borrow().is_none());
        println!(
            "96 pistas simuladas, incluida espera 503: {:?}",
            started.elapsed()
        );
        assert!(s.catalog.borrow().downloaded.contains(&2));
        assert_eq!(s.pending_downloads().len(), 1);
        assert_eq!(s.pending_downloads()[0].video, "demo0000001");
        capture::settle(&s.root);
        save("failed.png");
        s.review_downloads();
        capture::settle(&s.root);
        for w in gtk::Window::list_toplevels() {
            if let Some(dialog) = w.downcast_ref::<gtk::Window>()
                && dialog.title().as_deref() == Some("Descargas fallidas")
            {
                dialog.close();
            }
        }
        s.retry_downloads(None);
        until(&|| s.cloud.transfers.queue.borrow().is_none());
        assert!(s.pending_downloads().is_empty());
        assert!((0..96).all(|id| s.catalog.borrow().downloaded.contains(&id)));
        task.join().unwrap();
        win.close();
    }
    #[test]
    fn failure_does_not_consume_the_rest_of_a_batch() {
        let mut batch = Batch::default();
        for result in [Ok(()), Err("Indisponible".to_string()), Ok(())] {
            batch.finish(&result);
            assert!(batch.stopped.is_none());
        }
        assert_eq!((batch.completed, batch.failed), (2, 1));
        assert!(batch.summary(3).contains("2/3"));
        assert!(!batch.summary(3).contains("cancelado"));
        assert!(batch.summary(5).contains("cancelado"));
        batch.finish(&Err(remote::LOGIN.to_owned()));
        assert!(batch.stopped.is_some());
    }

    #[test]
    fn issues_survive_restart_and_belong_only_to_the_profile_and_video() {
        let root = tempfile::tempdir().unwrap();
        let owner = Uuid::new_v4();
        let track = Uuid::new_v4();
        let open = || store::Store::open(root.path().to_owned()).unwrap();
        let db = open();
        db.download_issue(owner, track, "demo0000000", Some("No disponible"))
            .unwrap();
        db.download_issue(owner, track, "demo0000000", Some("Reintento fallido"))
            .unwrap();
        drop(db);
        let db = open();
        assert!(db.download_issues(Uuid::new_v4()).unwrap().is_empty());
        db.download_issue(owner, track, "demo0000001", None)
            .unwrap();
        assert_eq!(
            db.download_issues(owner).unwrap(),
            vec![(
                track.to_string(),
                "demo0000000".into(),
                "Reintento fallido".into()
            )]
        );
        db.download_issue(owner, track, "demo0000000", None)
            .unwrap();
        assert!(db.download_issues(owner).unwrap().is_empty());
    }
}
