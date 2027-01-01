//! Supabase Auth and PostgREST. Calls are blocking and only run on workers.
use super::{
    store::{Result, electron_files},
    sync::{Change, List, Snapshot, Song},
};
use reqwest::{
    Method,
    blocking::{Client, RequestBuilder, Response},
    redirect,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) const CORTEX: &str = "https://ritmiq.org";
const PAGE: usize = 500;
const OFFLINE: &str = "No se pudo conectar con Supabase. Se conserva la biblioteca local.";
pub(super) const LOGIN: &str = "Vuelve a iniciar sesión para conectar con tu cuenta.";
const VAULT: &str = "No se pudo acceder al llavero de Linux.";
pub(super) const CONFLICT: &str =
    "Otra aplicación modificó una playlist. Revisa los cambios antes de publicar.";

#[derive(Deserialize)]
struct User {
    id: Uuid,
    email: Option<String>,
}
#[derive(Deserialize)]
struct Grant {
    user: User,
    access_token: String,
    refresh_token: String,
    expires_in: u64,
}
#[derive(Serialize, Deserialize)]
struct Remembered {
    owner: Uuid,
    email: String,
    refresh: String,
}
struct Credentials {
    saved: Remembered,
    access: String,
    expires: Instant,
    remember: bool,
}

// Only the new application's own keyring item is accessed. No token in
// arguments, logs, SQLite, files or the Electron profile.
fn secret(action: &str, owner: Uuid, data: Option<&[u8]>) -> Result<Vec<u8>> {
    keyring("org.ritmiq.Native", action, owner, data)
}

pub(super) fn keyring(
    application: &str,
    action: &str,
    owner: Uuid,
    data: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let mut command = Command::new("secret-tool");
    command.arg(action);
    if action == "store" {
        command.arg("--label=Ritmiq Native");
    }
    let mut child = command
        .args(["application", application, "profile", &owner.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| VAULT)?;
    if let Some(mut input) = child.stdin.take()
        && let Some(data) = data
    {
        input.write_all(data).map_err(|_| VAULT)?;
    }
    let result = child.wait_with_output().map_err(|_| VAULT)?;
    if !result.status.success() {
        return Err(VAULT.into());
    }
    Ok(result.stdout)
}

pub(super) fn client() -> Result<Client> {
    Client::builder()
        .user_agent("RitmiqNative/2.0")
        .redirect(redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| OFFLINE.into())
}

fn decode<T: DeserializeOwned>(response: Response) -> Result<T> {
    if !response.status().is_success() {
        return Err(format!(
            "Supabase respondió HTTP {}.",
            response.status().as_u16()
        ));
    }
    serde_json::from_reader(std::io::BufReader::new(response.take(16 * 1024 * 1024)))
        .map_err(|_| "Respuesta no válida de Supabase.".into())
}

#[derive(Clone)]
pub(super) struct Api {
    pub http: Client,
    base: String,
    key: String,
}

impl Api {
    pub fn configured() -> Result<Self> {
        let base = env!("VITE_SUPABASE_URL").trim_end_matches('/');
        let key = env!("VITE_SUPABASE_ANON_KEY");
        let url =
            reqwest::Url::parse(base).map_err(|_| "Falta la configuración pública de Supabase.")?;
        if url.scheme() != "https"
            || !url.host_str().is_some_and(|h| h.ends_with(".supabase.co"))
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
            || !key.starts_with("sb_publishable_")
        {
            return Err("Configuración pública de Supabase inválida.".into());
        }
        Ok(Self {
            http: client()?,
            base: base.to_owned(),
            key: key.to_owned(),
        })
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}/{path}", self.base))
            .header("apikey", &self.key)
    }
    fn grant(&self, kind: &str, body: Value) -> Result<Grant> {
        let response = self
            .request(Method::POST, "auth/v1/token")
            .query(&[("grant_type", kind)])
            .json(&body)
            .send()
            .map_err(|_| OFFLINE)?;
        if matches!(response.status().as_u16(), 400 | 401 | 403) {
            return Err(if kind == "password" {
                "Correo o contraseña incorrectos, o cuenta sin verificar.".into()
            } else {
                LOGIN.into()
            });
        }
        let grant: Grant = decode(response)?;
        if grant.access_token.is_empty() || grant.refresh_token.is_empty() {
            return Err(LOGIN.into());
        }
        Ok(grant)
    }
    pub fn recovery(&self, email: &str) -> Result<()> {
        let response = self
            .request(Method::POST, "auth/v1/recover")
            .json(&json!({"email":email}))
            .send()
            .map_err(|_| OFFLINE)?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err("No se pudo enviar el enlace. Inténtalo más tarde.".into())
        }
    }

    pub fn register(&self, email: &str, password: &str, name: &str, username: &str) -> Result<()> {
        let taken: Vec<Value> = decode(
            self.request(Method::GET, "rest/v1/profiles")
                .query(&[
                    ("select", "username"),
                    ("username", &format!("eq.{username}")),
                    ("limit", "1"),
                ])
                .send()
                .map_err(|_| OFFLINE)?,
        )?;
        if !taken.is_empty() {
            return Err("Ese nombre de usuario ya está en uso.".into());
        }
        let response=self.request(Method::POST,"auth/v1/signup").json(&json!({
            "email":email,"password":password,"data":{"username":username,"display_name":if name.is_empty(){username}else{name}}
        })).send().map_err(|_|OFFLINE)?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err("No se pudo crear la cuenta. Revisa los datos e inténtalo de nuevo.".into())
        }
    }
    pub fn login(self, email: &str, password: &str, remember: bool) -> Result<Session> {
        let grant = self.grant("password", json!({"email":email,"password":password}))?;
        let owner = grant.user.id;
        let mut credentials = Credentials {
            saved: Remembered {
                owner,
                email: grant.user.email.clone().unwrap_or_else(|| email.into()),
                refresh: String::new(),
            },
            access: String::new(),
            expires: Instant::now(),
            remember,
        };
        credentials.update(grant)?;
        Ok(Session {
            replica: Default::default(),
            api: self,
            route: Default::default(),
            owner,
            email: credentials.saved.email.clone(),
            auth: Arc::new(Mutex::new(credentials)),
        })
    }
    pub fn resume(self, owner: Uuid) -> Result<Session> {
        let saved: Remembered =
            serde_json::from_slice(&secret("lookup", owner, None)?).map_err(|_| VAULT)?;
        if saved.owner != owner || saved.refresh.is_empty() {
            return Err(LOGIN.into());
        }
        Ok(Session {
            replica: Default::default(),
            api: self,
            route: Default::default(),
            owner,
            email: saved.email.clone(),
            auth: Arc::new(Mutex::new(Credentials {
                saved,
                access: String::new(),
                expires: Instant::now(),
                remember: true,
            })),
        })
    }
}

impl Credentials {
    fn update(&mut self, grant: Grant) -> Result<()> {
        if self.saved.owner != grant.user.id {
            return Err(LOGIN.into());
        }
        self.access = grant.access_token;
        self.saved.refresh = grant.refresh_token;
        self.expires = Instant::now()
            + Duration::from_secs(grant.expires_in.clamp(1, 86400).saturating_sub(60));
        if self.remember {
            let bytes = serde_json::to_vec(&self.saved).map_err(|_| VAULT)?;
            if secret("store", self.saved.owner, Some(&bytes)).is_err() {
                self.remember = false;
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(super) struct Session {
    replica: Arc<Mutex<super::sync::Replica>>,
    pub api: Api,
    pub route: Arc<super::connection::Route>,
    pub owner: Uuid,
    pub email: String,
    auth: Arc<Mutex<Credentials>>,
}

#[derive(Deserialize)]
struct Membership {
    playlist_id: Uuid,
    track_id: Uuid,
}

impl Session {
    // Always use the fixed HTTPS origin. LAN HTTP is reserved for media with
    // a short-lived, track-specific ticket, never for a user's session.
    pub(super) fn cortex<T: DeserializeOwned>(
        &self,
        action: &'static str,
        body: Value,
    ) -> Result<T> {
        if !self.route.can_query(action) || self.realtime_url().is_err() {
            return Err(OFFLINE.into());
        }
        let mut req = self
            .api
            .http
            .post(format!("{CORTEX}/v2/{action}"))
            .bearer_auth(self.token()?);
        if matches!(action, "music" | "art" | "recommendations") {
            req = req.header("Accept-Encoding", "gzip");
        }
        let response = req
            .json(&body)
            .timeout(Duration::from_secs(match action {
                "music" => 7,
                "metadata" | "account" | "spotify" => 15,
                _ => 4,
            }))
            .send();
        match response {
            Ok(r)
                if r.status().is_success()
                    && r.headers()
                        .get("content-encoding")
                        .is_some_and(|v| v == "gzip") =>
            {
                let mut bytes = Vec::new();
                const LIMIT: u64 = 4 * 1024 * 1024;
                flate2::read::GzDecoder::new(std::io::BufReader::new(r.take(LIMIT)))
                    .take(LIMIT + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| OFFLINE)?;
                if bytes.len() > LIMIT as usize {
                    return Err(OFFLINE.into());
                }
                serde_json::from_slice(&bytes).map_err(|_| OFFLINE.into())
            }
            Ok(r) if r.status().is_success() => decode(r),
            Ok(r) if r.status().as_u16() == 400 => Err("Consulta no disponible.".into()),
            reply => {
                self.route.backoff(
                    if reply.is_ok_and(|r| {
                        matches!(r.status().as_u16(), 401 | 403)
                            || (action != "cache" && r.status().as_u16() == 404)
                    }) {
                        "*"
                    } else {
                        action
                    },
                );
                Err(OFFLINE.into())
            }
        }
    }
    #[cfg(test)]
    pub fn fixture_base(&self) -> Option<&str> {
        self.api
            .base
            .starts_with("http://127.0.0.1:")
            .then_some(&self.api.base)
    }
    #[cfg(test)]
    pub fn fixture(owner: Uuid) -> Self {
        Self::fixture_on(owner, 1)
    }
    #[cfg(test)]
    pub fn fixture_on(owner: Uuid, port: u16) -> Self {
        Self {
            replica: Default::default(),
            route: Default::default(),
            owner,
            email: "perfil@example.invalid".into(),
            api: Api {
                http: client().unwrap(),
                base: format!("http://127.0.0.1:{port}"),
                key: "test".into(),
            },
            auth: Arc::new(Mutex::new(Credentials {
                saved: Remembered {
                    owner,
                    email: String::new(),
                    refresh: "fixture".into(),
                },
                access: "fixture".into(),
                expires: Instant::now() + Duration::from_secs(60),
                remember: false,
            })),
        }
    }
    pub fn remembered(&self) -> bool {
        self.auth.lock().is_ok_and(|auth| auth.remember)
    }
    pub fn logout(&self) {
        if let Ok(mut auth) = self.auth.lock() {
            if auth.remember {
                let _ = secret("clear", self.owner, None);
            }
            auth.remember = false;
            auth.saved.refresh.clear();
            if !auth.access.is_empty() {
                let _ = self
                    .api
                    .request(Method::POST, "auth/v1/logout?scope=local")
                    .bearer_auth(&auth.access)
                    .send();
            }
            auth.access.clear();
        }
    }
    pub(super) fn token(&self) -> Result<String> {
        let mut auth = self.auth.lock().map_err(|_| LOGIN)?;
        if auth.saved.refresh.is_empty() {
            return Err(LOGIN.into());
        }
        if Instant::now() >= auth.expires {
            let grant = self
                .api
                .grant("refresh_token", json!({"refresh_token":auth.saved.refresh}))?;
            auth.update(grant)?;
        }
        Ok(auth.access.clone())
    }
    fn send(&self, request: RequestBuilder) -> Result<Response> {
        let token = self.token()?;
        let response = request.bearer_auth(token).send().map_err(|_| OFFLINE)?;
        match response.status().as_u16() {
            401 => Err(LOGIN.into()),
            409 => Err(CONFLICT.into()),
            429 => Err("Demasiadas solicitudes. Inténtalo más tarde.".into()),
            200..=299 => Ok(response),
            status => Err(format!("Supabase respondió HTTP {status}.")),
        }
    }
    pub(super) fn devices(&self, operation: Option<(&str, &str)>) -> Result<Value> {
        let request = if let Some((action, id)) = operation {
            if !matches!(action, "approve" | "reject" | "revoke") || id.is_empty() {
                return Err("Acción no válida.".into());
            }
            self.api
                .http
                .post(format!("{CORTEX}/devices/{action}"))
                .json(&json!({"device_id":id}))
        } else {
            self.api.http.get(format!("{CORTEX}/devices/mine"))
        };
        let response: Value = decode(self.send(request.timeout(Duration::from_secs(10)))?)?;
        if operation.is_some() {
            if response["ok"] != true {
                return Err("No se pudo confirmar la acción.".into());
            }
            return Ok(Value::Null);
        }
        if response["userId"] != json!(self.owner) {
            return Err("Los dispositivos no corresponden a esta sesión.".into());
        }
        Ok(response)
    }
    pub fn post<T: DeserializeOwned>(&self, path: &str, body: Value) -> Result<T> {
        decode(self.send(self.api.request(Method::POST, path).json(&body))?)
    }
    pub(super) fn rpc_void(&self, name: &'static str, body: Value) -> Result<()> {
        self.send(
            self.api
                .request(Method::POST, &format!("rest/v1/rpc/{name}"))
                .json(&body),
        )?;
        Ok(())
    }
    pub(super) fn upload_image(
        &self,
        playlist: bool,
        (picture, small): (Vec<u8>, Vec<u8>),
    ) -> Result<String> {
        let bucket = if playlist {
            "playlist-covers"
        } else {
            "avatars"
        };
        let name = format!(
            "{bucket}/{}/{}-{}",
            self.owner,
            if playlist { "cover" } else { "avatar" },
            Uuid::new_v4()
        );
        let put = |suffix: &str, bytes: Vec<u8>| {
            let path = format!("storage/v1/object/{name}{suffix}.png");
            self.send(
                self.api
                    .request(Method::POST, &path)
                    .header("content-type", "image/png")
                    .body(bytes),
            )
        };
        if !playlist {
            put("-sm", small)?;
        }
        put("", picture)?;
        Ok(format!(
            "{}/storage/v1/object/public/{name}.png",
            self.api.base
        ))
    }
    pub(super) fn send_plays(&self, rows: &[Value]) -> Result<()> {
        if rows.iter().any(|r| {
            r["user_id"] != self.owner.to_string()
                || r["id"]
                    .as_str()
                    .and_then(|v| Uuid::parse_str(v).ok())
                    .is_none()
        }) {
            return Err("Cuenta de escucha no válida.".into());
        }
        // Keep the existing authoritative streaks until all clients migrate.
        // In private mode never transmit an event to the cloud, even on failure.
        let private = Self::private_history();
        if self.realtime_url().is_ok() {
            let mut accepted = true;
            for batch in rows.chunks(16) {
                let result = self.cortex::<Value>("plays", json!({"rows":batch}));
                if !result.is_ok_and(|v| v["accepted"] == batch.len()) {
                    accepted = false;
                    break;
                }
            }
            if private {
                return if accepted {
                    Ok(())
                } else {
                    Err("Cortex no confirmó la escucha. Se reintentará.".into())
                };
            }
        } else if private {
            return Err(OFFLINE.into());
        }
        let send = |events: &[Value]| {
            self.send(
                self.api
                    .request(Method::POST, "rest/v1/play_history")
                    .query(&[("on_conflict", "id")])
                    .header("Prefer", "resolution=merge-duplicates,return=minimal")
                    .json(events),
            )
        };
        match send(rows) {
            Err(e) if e == CONFLICT => {
                // A track may have been removed while the device was offline.
                let mut snapshots = rows.to_vec();
                for row in &mut snapshots {
                    row["track_id"] = Value::Null;
                }
                send(&snapshots)?;
            }
            other => {
                other?;
            }
        }
        Ok(())
    }
    pub(super) fn private_history() -> bool {
        std::env::var("RITMIQ_HISTORY").as_deref() == Ok("cortex")
    }

    pub(super) fn write_presence(&self, row: &Value) -> Result<()> {
        if row["user_id"] != self.owner.to_string() {
            return Err(LOGIN.into());
        }
        self.send(
            self.api
                .request(Method::POST, "rest/v1/presence")
                .query(&[("on_conflict", "user_id")])
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .timeout(Duration::from_secs(5))
                .json(row),
        )?;
        Ok(())
    }
    pub(super) fn clear_presence(&self, started: &str) -> Result<()> {
        self.send(
            self.api
                .request(Method::DELETE, "rest/v1/presence")
                .query(&[
                    ("user_id", format!("eq.{}", self.owner)),
                    ("started_at", format!("eq.{started}")),
                ])
                .timeout(Duration::from_secs(5)),
        )?;
        Ok(())
    }

    pub(super) fn insert_tracks(&self, rows: &[Value]) -> Result<Vec<Song>> {
        decode(self.send(self.api.request(Method::POST, "rest/v1/tracks")
            .header("Prefer","return=representation")
            .query(&[("select","id,user_id,yt_id,title,artist,album,duration_seconds,cover_url,metadata_edited")])
            .json(rows))?)
    }
    pub(super) fn realtime_url(&self) -> Result<reqwest::Url> {
        let mut url = reqwest::Url::parse(&format!("{}/realtime/v1/websocket", self.api.base))
            .map_err(|_| OFFLINE)?;
        if url.scheme() != "https" {
            return Err(OFFLINE.into());
        }
        url.set_scheme("wss").map_err(|_| OFFLINE)?;
        url.query_pairs_mut()
            .append_pair("apikey", &self.api.key)
            .append_pair("vsn", "1.0.0");
        Ok(url)
    }

    pub(super) fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<T> {
        decode(self.send(self.api.request(Method::GET, path).query(params))?)
    }

    // Keep an unavailable index from blocking artwork that is already on LAN.
    pub(super) fn search_metadata(&self, params: &[(&str, String)]) -> Result<Value> {
        let request = self
            .api
            .request(Method::GET, "functions/v1/search-youtube")
            .query(params)
            .timeout(Duration::from_secs(4));
        decode(self.send(request)?)
    }
    pub(super) fn track_art<T: DeserializeOwned>(&self, filter: &str) -> Result<T> {
        let req = self.api.request(Method::GET, "rest/v1/track_art")
            .query(&[
                ("select","yt_id,status,cover_url,cover_small_url,artist_image_url,matched_title,matched_artist"),
                ("yt_id",filter),
            ])
            .timeout(Duration::from_secs(3));
        decode(self.send(req)?)
    }

    pub(super) fn mutate<T: DeserializeOwned>(
        &self,
        method: Method,
        table: &str,
        params: &[(&str, String)],
        body: Value,
    ) -> Result<T> {
        let mut request = self
            .api
            .request(method, &format!("rest/v1/{table}"))
            .query(params);
        let prefer = if params.iter().any(|(key, _)| *key == "on_conflict") {
            "resolution=merge-duplicates,return=representation"
        } else {
            "return=representation"
        };
        if !body.is_null() {
            request = request.json(&body);
        }
        let mut rows: Vec<T> = decode(self.send(request.header("Prefer", prefer))?)?;
        if rows.len() != 1 {
            return Err("El servidor no confirmó el cambio. Actualiza la vista.".into());
        }
        Ok(rows.remove(0))
    }
    fn rows<T: DeserializeOwned>(
        &self,
        table: &str,
        fields: &str,
        order: &str,
        filter: (&str, String),
    ) -> Result<Vec<T>> {
        let mut data = Vec::new();
        loop {
            let req = self
                .api
                .request(Method::GET, &format!("rest/v1/{table}"))
                .query(&[("select", fields), ("order", order), (filter.0, &filter.1)])
                .query(&[("limit", PAGE), ("offset", data.len())]);
            let page: Vec<T> = decode(self.send(req)?)?;
            let last = page.len() < PAGE;
            data.extend(page);
            if last {
                return Ok(data);
            }
            if data.len() > 250_000 {
                return Err("La biblioteca supera el límite local de seguridad.".into());
            }
        }
    }
    pub fn fetch(&self, electron: &Path) -> Result<Snapshot> {
        let owner = self.owner;
        if self.realtime_url().is_ok() {
            let mut replica = self.replica.lock().map_err(|_| OFFLINE)?;
            if !replica.legacy {
                let response = self
                    .api
                    .request(Method::POST, "rest/v1/rpc/library_delta")
                    .bearer_auth(self.token()?)
                    .json(&json!({"p_since":replica.cursor()}))
                    .send()
                    .map_err(|_| OFFLINE)?;
                if response.status().as_u16() == 404 {
                    replica.legacy = true;
                } else {
                    let delta = decode(response)?;
                    let mut snapshot = replica.apply(owner, delta)?;
                    snapshot.files = electron_files(electron, owner)?;
                    return Ok(snapshot);
                }
            }
        }
        let filter = ("user_id", format!("eq.{owner}"));
        let songs: Vec<Song> = self.rows(
            "tracks",
            "id,user_id,yt_id,title,artist,album,duration_seconds,cover_url,metadata_edited",
            "created_at.desc,id",
            filter.clone(),
        )?;
        let mut lists: Vec<List> = self.rows(
            "playlists",
            "id,user_id,name,sort_key,is_favorites,cover_url",
            "is_favorites.desc,sort_key.desc,created_at.asc,id",
            filter,
        )?;
        for batch in lists.chunks_mut(40) {
            let ids = batch
                .iter()
                .map(|l| l.id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let contents: Vec<Membership> = self.rows(
                "playlist_tracks",
                "playlist_id,track_id,position",
                "playlist_id,position,track_id",
                ("playlist_id", format!("in.({ids})")),
            )?;
            for entry in contents {
                if let Some(list) = batch.iter_mut().find(|l| l.id == entry.playlist_id) {
                    list.tracks.push(entry.track_id);
                }
            }
        }
        let files = electron_files(electron, owner)?;
        Ok(Snapshot {
            owner,
            songs,
            lists,
            files,
        })
    }

    /// Only publish explicitly reviewed playlist deltas. A fresh read must
    /// still match the baseline before issuing any mutation.
    pub fn publish(&self, changes: &[Change], fresh: &Snapshot) -> Result<()> {
        if fresh.owner != self.owner {
            return Err(CONFLICT.into());
        }
        for change in changes {
            let id = change
                .before
                .as_ref()
                .or(change.after.as_ref())
                .ok_or(CONFLICT)?
                .id;
            let current = fresh.lists.iter().find(|l| l.id == id);
            if current != change.before.as_ref() && current != change.after.as_ref() {
                return Err(CONFLICT.into());
            }
            if change
                .after
                .iter()
                .chain(change.before.iter())
                .any(|l| l.user_id != self.owner)
            {
                return Err(CONFLICT.into());
            }
            if change.after.as_ref().is_some_and(|a| a.is_favorites)
                && change.before.is_none()
                && fresh.lists.iter().any(|l| l.is_favorites && l.id != id)
            {
                return Err(CONFLICT.into());
            }
        }
        for change in changes {
            let old = change.before.as_ref();
            let id = old.or(change.after.as_ref()).ok_or(CONFLICT)?.id;
            let current = fresh.lists.iter().find(|l| l.id == id);
            if current == change.after.as_ref() {
                continue;
            }
            let target = |method| {
                self.api.request(method, "rest/v1/playlists").query(&[
                    ("id", format!("eq.{id}")),
                    ("user_id", format!("eq.{}", self.owner)),
                ])
            };
            let Some(list) = &change.after else {
                if old.is_some_and(|l| !l.is_favorites) {
                    self.send(target(Method::DELETE))?;
                }
                continue;
            };
            if old.is_none() {
                self.send(self.api.request(Method::POST,"rest/v1/playlists").json(&json!({
                    "id":id,"user_id":self.owner,"name":list.name,"sort_key":list.sort_key,"is_favorites":list.is_favorites,
                })))?;
            } else if old.is_some_and(|o| o.sort_key != list.sort_key || o.name != list.name) {
                self.send(
                    target(Method::PATCH).json(&json!({"name":list.name,"sort_key":list.sort_key})),
                )?;
            }
            if old.is_none_or(|o| o.tracks != list.tracks) {
                let rows = list
                    .tracks
                    .iter()
                    .enumerate()
                    .map(|(i, track)| json!({"playlist_id":id,"track_id":track,"position":i}))
                    .collect::<Vec<_>>();
                for chunk in rows.chunks(400) {
                    self.send(
                        self.api
                            .request(Method::POST, "rest/v1/playlist_tracks")
                            .query(&[("on_conflict", "playlist_id,track_id")])
                            .header("Prefer", "resolution=merge-duplicates")
                            .json(chunk),
                    )?;
                }
                if let Some(old) = old {
                    let removed = old
                        .tracks
                        .iter()
                        .filter(|t| !list.tracks.contains(t))
                        .map(Uuid::to_string)
                        .collect::<Vec<_>>();
                    for chunk in removed.chunks(40) {
                        self.send(
                            self.api
                                .request(Method::DELETE, "rest/v1/playlist_tracks")
                                .query(&[
                                    ("playlist_id", format!("eq.{id}")),
                                    ("track_id", format!("in.({})", chunk.join(","))),
                                ]),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{catalog::Catalog, store::Store};
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    #[test]
    #[ignore = "Solo se ejecuta en un llavero y un bus de pruebas aislados"]
    fn isolated_keyring() {
        assert_eq!(
            std::env::var("RITMIQ_TEST_KEYRING").as_deref(),
            Ok("isolated")
        );
        let id = Uuid::new_v4();
        let value = serde_json::to_vec(&Remembered {
            owner: id,
            email: "test@example.invalid".into(),
            refresh: "synthetic".into(),
        })
        .unwrap();
        secret("store", id, Some(&value)).unwrap();
        let music_key = "org.ritmiq.Native.YouTube";
        keyring(music_key, "store", id, Some(b"synthetic-only")).unwrap();
        assert_eq!(
            keyring(music_key, "lookup", id, None).unwrap(),
            b"synthetic-only"
        );
        assert!(keyring(music_key, "lookup", Uuid::new_v4(), None).is_err());
        keyring(music_key, "clear", id, None).unwrap();
        assert!(keyring(music_key, "lookup", id, None).is_err());
        let read: Remembered =
            serde_json::from_slice(&secret("lookup", id, None).unwrap()).unwrap();
        assert_eq!(read.owner, id);
        secret("clear", id, None).unwrap();
        assert!(secret("lookup", id, None).is_err());
    }
    #[test]
    #[ignore = "Comprueba solamente la configuración pública; no inicia sesión"]
    fn public_health() {
        let api = Api::configured().unwrap();
        let r = api
            .request(Method::GET, "auth/v1/health")
            .send()
            .expect("Servicio de autenticación inaccesible");
        assert!(r.status().is_success());
        let r = api.http.get(format!("{CORTEX}/health")).send().unwrap();
        let data: Value = decode(r).unwrap();
        assert_eq!(data["service"], "ritmiq");
    }

    #[test]
    fn account_forms_only_send_requested_fields() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api {
            base: format!("http://{}", listener.local_addr().unwrap()),
            key: "public-test".into(),
            http: client().unwrap(),
        };
        let server = std::thread::spawn(move || {
            for (method, reply) in [
                ("GET /rest/v1/profiles?", "[]"),
                ("POST /auth/v1/signup", "{}"),
                ("POST /auth/v1/recover", "{}"),
            ] {
                let (mut client, _) = listener.accept().unwrap();
                let mut input = BufReader::new(&client);
                let mut first = String::new();
                input.read_line(&mut first).unwrap();
                assert!(first.starts_with(method) && !first.contains("fixture-password"));
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    if input.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(len) = line.to_lowercase().strip_prefix("content-length: ") {
                        size = len.trim().parse().unwrap();
                    }
                }
                let mut bytes = vec![0; size];
                input.read_exact(&mut bytes).unwrap();
                if method.contains("signup") {
                    let data: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(data["data"]["username"], "fixture");
                    assert_eq!(data["password"], "fixture-password");
                } else if method.contains("recover") {
                    assert_eq!(
                        serde_json::from_slice::<Value>(&bytes).unwrap(),
                        json!({"email":"a@example.invalid"})
                    );
                } else {
                    assert!(first.contains("username=eq.fixture"));
                }
                write!(client,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{reply}").unwrap();
            }
        });
        api.register("a@example.invalid", "fixture-password", "Test", "fixture")
            .unwrap();
        api.recovery("a@example.invalid").unwrap();
        server.join().unwrap();
    }

    #[test]
    fn login_refresh_page_merge_publish_and_reopen() {
        let owner = Uuid::new_v4();
        let playlist = Uuid::new_v4();
        let ids = (0..501).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
        let first = ids[0];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = Api {
            base: format!("http://{}", listener.local_addr().unwrap()),
            key: "public-test".into(),
            http: client().unwrap(),
        };
        let server = std::thread::spawn(move || {
            for step in 0..9 {
                let (mut socket, _) = listener.accept().unwrap();
                let mut stream = BufReader::new(&socket);
                let mut line = String::new();
                stream.read_line(&mut line).unwrap();
                let mut headers = String::new();
                loop {
                    let mut row = String::new();
                    if stream.read_line(&mut row).unwrap() == 0 || row == "\r\n" {
                        break;
                    }
                    headers.push_str(&row.to_lowercase());
                }
                assert!(headers.contains("apikey: public-test"));
                if step > 1 {
                    assert!(headers.contains("authorization: bearer active-test"));
                }
                let length = headers
                    .lines()
                    .find_map(|h| h.strip_prefix("content-length: "))
                    .unwrap_or("0")
                    .parse()
                    .unwrap();
                let mut buf = vec![0; length];
                stream.read_exact(&mut buf).unwrap();
                let data = serde_json::from_slice::<Value>(&buf).unwrap_or_default();
                let reply = match step {
                    0 | 1 => {
                        assert!(line.starts_with("POST /auth/v1/token"));
                        if step == 0 {
                            assert_eq!(data["password"], "test-only");
                        } else {
                            assert_eq!(data["refresh_token"], "test-only-refresh");
                        }
                        json!({"user":{"id":owner,"email":"test@example.invalid"},"access_token":"active-test","refresh_token":"test-only-refresh","expires_in":if step==0{1}else{3600}})
                    }
                    2 | 3 => {
                        assert!(line.starts_with("GET /rest/v1/tracks"));
                        assert!(line.contains(&format!("user_id=eq.{owner}")));
                        let start = if step == 2 { 0 } else { 500 };
                        assert!(line.contains(&format!("offset={start}")));
                        json!(ids.iter().enumerate().skip(start).take(500).map(|(i,id)|json!({
                            "id":id,"user_id":owner,"yt_id":format!("demo{i:07}"),"title":format!("Prueba {i}"),"duration_seconds":4
                        })).collect::<Vec<_>>())
                    }
                    4 => {
                        json!([{"id":playlist,"user_id":owner,"name":"Mi lista","is_favorites":false,"sort_key":1}])
                    }
                    5 => {
                        assert!(line.contains(&playlist.to_string()));
                        json!([{"track_id":first,"playlist_id":playlist,"position":0}])
                    }
                    6 => {
                        assert!(line.starts_with("PATCH /rest/v1/playlists?"));
                        assert_eq!(data["name"], "Renombrada");
                        json!({})
                    }
                    7 => {
                        assert!(line.starts_with("POST /rest/v1/playlist_tracks?"));
                        assert_eq!(data[1]["track_id"], json!(ids[500]));
                        json!({})
                    }
                    _ => {
                        assert!(line.starts_with("POST /rest/v1/rpc/music_confirm"));
                        assert_eq!(data["p_track"], json!(first));
                        json!(true)
                    }
                };
                let body = reply.to_string();
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let session = api
            .login("test@example.invalid", "test-only", false)
            .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut data = session.fetch(tmp.path()).unwrap();
        let mut catalog = Catalog::local();
        let lists = data.lists.clone();
        catalog.merge(data, false).unwrap();
        assert_eq!(catalog.media.len(), 501);
        assert!(catalog.changes(owner).is_empty());
        catalog.edit(Some(1), "Renombrada", None, &[]).unwrap();
        catalog.add(1, &[500]);
        let changes = catalog.changes(owner);
        assert_eq!(changes.len(), 1);
        data = Snapshot {
            owner,
            lists,
            songs: vec![],
            files: Default::default(),
        };
        data.lists[0].name = "Cambio concurrente".into();
        assert!(session.publish(&changes, &data).is_err());
        data.lists[0].name = "Mi lista".into();
        session.publish(&changes, &data).unwrap();
        assert!(session.confirm_delivery(first, Uuid::new_v4()));
        server.join().unwrap();
        let mut store = Store::open(tmp.path().into()).unwrap();
        store.save(&owner.to_string(), &catalog, None).unwrap();
        assert_eq!(store.load(&owner.to_string()).unwrap().tracks(1), [0, 500]);
        let json = serde_json::to_string(&catalog).unwrap();
        assert!(!json.contains("test-only") && !json.contains("active-test"));
    }
}
