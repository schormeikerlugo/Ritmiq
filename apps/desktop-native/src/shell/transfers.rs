use super::*;
use super::{
    cortex::{Progress, destination},
    store::Result,
};
use gtk::gio;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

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
    warm: RefCell<Option<(Uuid, std::time::Instant, reqwest::Url)>>,
    scheduled: Cell<Option<(u64, usize)>>,
    queue: RefCell<Option<Arc<Progress>>>,
    fetch: RefCell<Option<Arc<Progress>>>,
    preview: RefCell<Option<(usize, NamedTempFile)>>,
    confirming: Cell<bool>,
}

impl Shell {
    pub(super) fn cancel_transfers(&self) {
        self.clear_preload();
        let t = &self.cloud.transfers;
        for p in [&t.queue, &t.fetch] {
            if let Some(task) = p.take() {
                task.cancelled.store(true, Ordering::Relaxed);
            }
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

    pub(super) fn transfer_selection(self: &Rc<Self>, ids: &[usize]) {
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
        let missing = targets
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
        let cancel = gtk::Button::builder()
            .halign(Align::Center)
            .valign(Align::End)
            .margin_bottom(98)
            .css_classes(["transfer"])
            .label("Preparando descarga · Cancelar")
            .build();
        let flag = progress.clone();
        cancel.connect_clicked(move |b| {
            flag.cancelled.store(true, Ordering::Relaxed);
            b.set_label("Cancelando…");
        });
        self.root.add_overlay(&cancel);
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let total = missing.len();
            let mut completed = 0;
            let mut failure = None;
            for (id, track, path) in missing {
                if progress.check().is_err() {
                    break;
                }
                progress.percent.store(0, Ordering::Relaxed);
                let p = progress.clone();
                let timer = glib::timeout_add_local(
                    Duration::from_millis(180),
                    glib::clone!(
                        #[weak]
                        cancel,
                        #[upgrade_or]
                        glib::ControlFlow::Break,
                        move || {
                            if p.check().is_ok() {
                                cancel.set_label(&format!(
                                    "Descarga {}/{} · {} % · Cancelar",
                                    completed + 1,
                                    total,
                                    p.percent.load(Ordering::Relaxed)
                                ));
                            }
                            glib::ControlFlow::Continue
                        }
                    ),
                );
                let (session, progress) = (session.clone(), progress.clone());
                let folder = path.parent().unwrap().to_path_buf();
                let remote = track.clone();
                let worker = progress.clone();
                let result =
                    gio::spawn_blocking(move || session.transfer(&remote, &folder, true, &worker))
                        .await;
                timer.remove();
                let Some(s) = weak.upgrade() else { return };
                if s.cloud.epoch.get() != epoch || progress.check().is_err() {
                    break;
                }
                let result = match result {
                    Ok(Ok(t)) => s.publish_download(id, track.id, path, t),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err("No se pudo completar la descarga.".into()),
                };
                match result {
                    Ok(()) => {
                        completed += 1;
                        s.retry_receipts();
                    }
                    Err(e) => {
                        failure = Some(e);
                        break;
                    }
                }
            }
            if let Some(s) = weak.upgrade() {
                s.root.remove_overlay(&cancel);
                if s.cloud.epoch.get() != epoch {
                    return;
                }
                s.cloud.transfers.queue.take();
                s.retry_receipts();
                if !matches!(
                    *s.view.borrow(),
                    View::EditList(..) | View::AddSongs(_) | View::Account
                ) {
                    s.page(false);
                }
                let info = failure.as_deref().unwrap_or(if completed == total {
                    "Completadas."
                } else {
                    "Canceladas."
                });
                s.notify(&format!("Descargas: {completed}/{total}. {info}"));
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
