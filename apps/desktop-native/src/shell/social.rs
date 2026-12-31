//! Supabase social contracts. Keep personal data in the active window only.
use super::{remote::Session, store::Result, sync::valid_video, *};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub(super) fn now() -> String {
    glib::DateTime::now_utc()
        .unwrap()
        .format_iso8601()
        .unwrap()
        .into()
}

#[derive(Clone, Deserialize)]
pub(super) struct Person {
    #[serde(alias = "userId")]
    pub user_id: Uuid,
    pub username: Option<String>,
    #[serde(alias = "displayName")]
    pub display_name: Option<String>,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    pub show_activity: Option<bool>,
    #[serde(rename = "friendshipStatus")]
    pub status: Option<String>,
}
impl Person {
    pub fn handle(&self) -> String {
        self.username
            .as_deref()
            .map(|u| format!("@{u}"))
            .unwrap_or_default()
    }
    pub fn name(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(self.username.as_deref())
            .unwrap_or("Usuario de Ritmiq")
    }
}
#[derive(Clone, Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Shared {
    #[serde(alias = "yt_id")]
    pub yt_id: String,
    pub title: String,
    pub artist: Option<String>,
    #[serde(alias = "duration_seconds")]
    pub duration_seconds: Option<u64>,
}
impl Shared {
    pub fn valid(&self) -> bool {
        valid_video(&self.yt_id)
            && !self.title.trim().is_empty()
            && self.title.len() <= 1024
            && self.artist.as_ref().is_none_or(|a| a.len() <= 1024)
            && self.duration_seconds.unwrap_or_default() <= 86400
    }
}
impl Catalog {
    pub fn shared(&self, id: usize) -> Option<Shared> {
        let t = self.media.get(id)?;
        let track = Shared {
            yt_id: self.cloud.tracks.get(&id)?.yt.clone()?,
            title: t.title.clone(),
            artist: Some(t.artist.clone()),
            duration_seconds: Some(t.seconds),
        };
        track.valid().then_some(track)
    }
    pub fn by_video(&self, yt: &str) -> Option<usize> {
        self.cloud.tracks.iter().find_map(|(&i, t)| {
            (self.library.contains(&i) && t.yt.as_deref() == Some(yt)).then_some(i)
        })
    }
    pub fn share_body(&self, view: &View) -> Option<(String, Value)> {
        match *view {
            View::ShareTrack(i) => {
                let t = self.shared(i)?;
                let mut body = json!(t);
                body["kind"] = json!("track");
                Some((t.title, body))
            }
            View::ShareList(i) => {
                let l = self.lists.get(&i)?;
                let tracks = l
                    .tracks
                    .iter()
                    .filter_map(|&t| self.shared(t))
                    .collect::<Vec<_>>();
                if tracks.is_empty() {
                    return None;
                }
                Some((
                    format!(
                        "{} · {}/{} canciones",
                        l.title,
                        tracks.len(),
                        l.tracks.len()
                    ),
                    json!({"kind":"playlist","playlistName":l.title,"playlistSnapshot":{"tracks":tracks}}),
                ))
            }
            _ => None,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Request {
    pub id: Uuid,
    pub requester: Uuid,
    pub addressee: Uuid,
}
#[derive(Deserialize)]
pub(super) struct Invitation {
    pub id: Uuid,
    pub sender_id: Uuid,
    pub code: String,
}
#[derive(Deserialize)]
pub(super) struct Item {
    pub id: Uuid,
    pub sender_id: Uuid,
    pub kind: String,
    pub message: Option<String>,
    pub read_at: Option<String>,
    pub playlist_name: Option<String>,
    pub playlist_snapshot: Option<Value>,
    pub saved_at: Option<String>,
    #[serde(flatten)]
    fields: HashMap<String, Value>,
}
impl Item {
    pub fn tracks(&self) -> Vec<Shared> {
        let parse = |v: &Value| {
            serde_json::from_value::<Shared>(v.clone())
                .ok()
                .filter(Shared::valid)
        };
        match self.kind.as_str() {
            "track" => parse(&json!(self.fields)).into_iter().collect(),
            "playlist" => self
                .playlist_snapshot
                .as_ref()
                .and_then(|v| v.get("tracks")?.as_array())
                .into_iter()
                .flatten()
                .filter_map(parse)
                .collect(),
            _ => vec![],
        }
    }
}
#[derive(Deserialize)]
struct Presence {
    user_id: Uuid,
    title: Option<String>,
    artist: Option<String>,
}
#[derive(Deserialize)]
pub(super) struct Notice {
    pub id: Uuid,
    pub actor_id: Option<Uuid>,
    #[serde(rename = "type")]
    pub kind: String,
    pub data: Value,
    pub created_at: String,
    pub read_at: Option<String>,
}
#[derive(Default)]
pub(super) struct Community {
    pub friends: Vec<Person>,
    pub requests: Vec<Request>,
    pub people: HashMap<Uuid, Person>,
    pub listening: HashMap<Uuid, String>,
    pub items: Vec<Item>,
    pub invites: Vec<Invitation>,
    pub notices: Vec<Notice>,
}
impl Community {
    pub fn name(&self, id: &Uuid) -> &str {
        self.people
            .get(id)
            .map_or("Usuario de Ritmiq", Person::name)
    }
}
#[derive(Default)]
pub(super) struct Social {
    pub live: RefCell<Option<live::Link>>,
    pub watch: Cell<u64>,
    pub data: RefCell<Option<Community>>,
    pub profile: RefCell<Option<Person>>,
    pub results: RefCell<Vec<Person>>,
    pub query: RefCell<String>,
    pub tab: Cell<usize>,
    pub busy: Cell<bool>,
    pub error: RefCell<String>,
}

const PROFILE: &str = "user_id,username,display_name,bio,show_activity,avatar_url";
impl Social {
    pub fn reset(&self) {
        self.live.take();
        self.data.take();
        self.profile.take();
        self.query.take();
        self.results.take();
        self.error.take();
        self.tab.set(0);
        self.busy.set(false);
    }
}
const FAILED: &str = "No se pudo confirmar la operación. Actualiza Amigos.";
pub(super) fn eq(id: Uuid) -> String {
    format!("eq.{id}")
}
impl Session {
    pub fn profile(&self) -> Result<Person> {
        let rows: Vec<Person> = self.get(
            "rest/v1/profiles",
            &[("select", PROFILE.into()), ("user_id", eq(self.owner))],
        )?;
        rows.into_iter()
            .find(|p| p.user_id == self.owner)
            .ok_or("Perfil no disponible.".into())
    }
    pub fn update_profile(
        &self,
        handle: String,
        name: String,
        bio: String,
        visible: bool,
    ) -> Result<Person> {
        let handle = handle.trim().trim_start_matches('@').to_ascii_lowercase();
        if !(3..=24).contains(&handle.len())
            || !handle
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        {
            return Err("Usa de 3 a 24 letras, números o guiones bajos en el usuario.".into());
        }
        let p:Person=self.mutate(Method::PATCH,"profiles",&[("user_id",eq(self.owner)),("select",PROFILE.into())],
            json!({"username":handle,"display_name":name.trim(),"bio":bio.trim(),"show_activity":visible}))
            .map_err(|e|if e==remote::CONFLICT{"Ese nombre de usuario ya está ocupado.".to_string()}else{e})?;
        if p.user_id != self.owner {
            return Err(FAILED.into());
        }
        Ok(p)
    }
    pub fn people(&self, ids: HashSet<Uuid>) -> Result<HashMap<Uuid, Person>> {
        let mut people = HashMap::new();
        for batch in ids.into_iter().collect::<Vec<_>>().chunks(50) {
            let keys = batch
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let rows: Vec<Person> = self.get(
                "rest/v1/profiles",
                &[
                    ("select", "user_id,username,display_name".into()),
                    ("user_id", format!("in.({keys})")),
                ],
            )?;
            for p in rows {
                people.insert(p.user_id, p);
            }
        }
        Ok(people)
    }
    pub fn community(&self) -> Result<Community> {
        #[derive(Deserialize)]
        struct Delta {
            changed: Vec<Person>,
        }
        let mut friends = self
            .post::<Delta>("rest/v1/rpc/friend_changes", json!({"p_known":{}}))?
            .changed;
        friends.sort_by_cached_key(|p| model::fold(p.name()));
        let owner = self.owner;
        let mut requests: Vec<Request> = self.get(
            "rest/v1/friendships",
            &[
                ("select", "id,requester,addressee".into()),
                ("status", "eq.pending".into()),
                ("or", format!("(requester.eq.{owner},addressee.eq.{owner})")),
                ("order", "created_at.desc".into()),
            ],
        )?;
        requests.retain(|r| r.requester == owner || r.addressee == owner);
        let items:Vec<Item>=self.get("rest/v1/shared_items",&[("receiver_id",eq(owner)),("order","created_at.desc".into()),("limit","50".into()),
            ("select","id,sender_id,kind,yt_id,title,artist,duration_seconds,playlist_name,playlist_snapshot,message,read_at,saved_at".into())])?;
        let invites: Vec<Invitation> = self.get(
            "rest/v1/jam_invites",
            &[
                ("receiver_id", eq(owner)),
                ("status", "eq.pending".into()),
                ("select", "id,sender_id,code".into()),
            ],
        )?;
        let presence: Vec<Presence> = self.get(
            "rest/v1/presence",
            &[
                ("select", "user_id,title,artist".into()),
                ("expires_at", format!("gt.{}", now())),
            ],
        )?;
        let notices: Vec<Notice> = self.get(
            "rest/v1/notifications",
            &[
                ("select", "id,actor_id,type,data,created_at,read_at".into()),
                ("user_id", eq(owner)),
                ("order", "created_at.desc".into()),
                ("limit", "50".into()),
            ],
        )?;
        let mut people: HashMap<_, _> = friends.iter().map(|p| (p.user_id, p.clone())).collect();
        let listening = presence
            .into_iter()
            .filter(|p| people.contains_key(&p.user_id))
            .filter_map(|p| {
                Some((
                    p.user_id,
                    format!("{} · {}", p.title?, p.artist.unwrap_or_default()),
                ))
            })
            .collect();
        let needed = requests
            .iter()
            .map(|r| {
                if r.requester == owner {
                    r.addressee
                } else {
                    r.requester
                }
            })
            .chain(items.iter().map(|i| i.sender_id))
            .chain(invites.iter().map(|i| i.sender_id))
            .chain(notices.iter().filter_map(|n| n.actor_id))
            .filter(|id| !people.contains_key(id))
            .collect();
        people.extend(self.people(needed)?);
        Ok(Community {
            friends,
            requests,
            people,
            listening,
            items,
            invites,
            notices,
        })
    }
    pub fn find_people(&self, query: &str) -> Result<Vec<Person>> {
        #[derive(Deserialize)]
        struct Results {
            users: Vec<Person>,
        }
        let r: Results = self.get(
            "functions/v1/search-users",
            &[("q", query.trim().into()), ("limit", "20".into())],
        )?;
        Ok(r.users
            .into_iter()
            .filter(|p| p.user_id != self.owner && p.status.as_deref() != Some("blocked"))
            .collect())
    }
    pub fn send_action(&self, action: Action) -> Result<()> {
        let owner = self.owner;
        let valid=match action {
            Action::Send(id)=>self.post::<Value>("functions/v1/send-friend-request",json!({"addresseeId":id}))?["friendship"]["status"]=="pending",
            Action::Respond(id,yes)=>{
                let r:Value=self.post("functions/v1/respond-friend-request",json!({"friendshipId":id,"action":if yes{"accept"}else{"reject"}}))?;
                r["friendship"]["id"]==json!(id)&&r["friendship"]["status"]==if yes{"accepted"}else{"rejected"}
            }
            Action::Cancel(id)=>self.mutate::<Value>(Method::DELETE,"friendships",&[("id",eq(id)),("requester",eq(owner)),("status","eq.pending".into())],Value::Null)?["id"]==json!(id),
            Action::Remove(id)=>self.mutate::<Value>(Method::DELETE,"friendships",&[("status","eq.accepted".into()),("or",format!("(and(requester.eq.{owner},addressee.eq.{id}),and(requester.eq.{id},addressee.eq.{owner}))"))],Value::Null)?["id"].is_string(),
            Action::Read(id)=>self.mark_shared(id,false)?,
            Action::ReadNotice(id)=>self.mutate::<Value>(Method::PATCH,"notifications",&[
                ("id",eq(id)),("user_id",eq(owner)),("read_at","is.null".into()),("select","id".into())
            ],json!({"read_at":now()}))?["id"]==json!(id),
            Action::Share(mut body,id,message)=>{
                body["receiverId"]=json!(id);
                if !message.trim().is_empty(){body["message"]=json!(message.trim());}
                self.post::<Value>("functions/v1/send-share",body)?["item"]["id"].is_string()
            }
            Action::Invite(id,room)=>self.post::<Value>("functions/v1/send-jam-invite",json!({"receiverId":id,"sessionId":room}))?["invite"]["id"].is_string(),
            Action::Answer(id,accept)=>self.post::<Value>("functions/v1/respond-jam-invite",json!({"inviteId":id,"action":if accept{"accept"}else{"reject"}}))?["invite"]["id"]==json!(id),
        };
        if valid { Ok(()) } else { Err(FAILED.into()) }
    }
    pub fn mark_shared(&self, id: Uuid, saved: bool) -> Result<bool> {
        let mut body = json!({"read_at":now()});
        if saved {
            body["saved_at"] = json!(now());
        }
        Ok(self.mutate::<Value>(
            Method::PATCH,
            "shared_items",
            &[
                ("id", eq(id)),
                ("receiver_id", eq(self.owner)),
                ("select", "id".into()),
            ],
            body,
        )?["id"]
            == json!(id))
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Send(Uuid),
    Respond(Uuid, bool),
    Cancel(Uuid),
    Remove(Uuid),
    Read(Uuid),
    ReadNotice(Uuid),
    Share(Value, Uuid, String),
    Invite(Uuid, Uuid),
    Answer(Uuid, bool),
}

#[cfg(test)]
pub(super) fn mock(
    owner: Uuid,
    expected: Vec<(&'static str, Value)>,
) -> (Session, std::thread::JoinHandle<Vec<(String, Value)>>) {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = Session::fixture_on(owner, server.local_addr().unwrap().port());
    let task = std::thread::spawn(move || {
        let mut requests = vec![];
        for (prefix, reply) in expected {
            let (mut client, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&client);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            assert!(first.starts_with(prefix), "{first}");
            let mut auth = false;
            let mut length = 0;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                    break;
                }
                let header = header.to_lowercase();
                auth |= header.trim() == "authorization: bearer fixture";
                if let Some(size) = header.strip_prefix("content-length: ") {
                    length = size.trim().parse().unwrap();
                }
            }
            assert!(auth);
            let mut data = vec![0; length];
            reader.read_exact(&mut data).unwrap();
            requests.push((first, serde_json::from_slice(&data).unwrap_or_default()));
            let body = reply.to_string();
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
        requests
    });
    (api, task)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn friends_inbox_profile_and_search_are_scoped() {
        let (me, other, blocked, item, request) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (api, server) = mock(
            me,
            vec![
                (
                    "POST /rest/v1/rpc/friend_changes",
                    json!({"changed":[{"user_id":other,"username":"luna"}]}),
                ),
                (
                    "GET /rest/v1/friendships",
                    json!([{"id":request,"requester":other,"addressee":me}]),
                ),
                (
                    "GET /rest/v1/shared_items",
                    json!([{"id":item,"sender_id":other,"kind":"playlist","playlist_name":"Lista","playlist_snapshot":{"tracks":[{"ytId":"demo0000000","title":"Prueba"},{"ytId":"../","title":"Inválida"}]}}]),
                ),
                ("GET /rest/v1/jam_invites", json!([])),
                (
                    "GET /rest/v1/presence",
                    json!([{"user_id":blocked,"title":"Descartar"},{"user_id":other,"title":"Prueba"}]),
                ),
                (
                    "GET /rest/v1/notifications",
                    json!([{"id":request,"actor_id":other,"type":"playlist_pulled","data":{"playlistName":"Lista"},"created_at":"2026-12-30T00:00:00Z"}]),
                ),
                (
                    "GET /functions/v1/search-users",
                    json!({"users":[{"userId":me},{"userId":other,"displayName":"Luna","friendshipStatus":"accepted"},{"userId":blocked,"friendshipStatus":"blocked"}]}),
                ),
                (
                    "POST /functions/v1/respond-friend-request",
                    json!({"friendship":{"id":request,"status":"accepted"}}),
                ),
                ("PATCH /rest/v1/shared_items", json!([{"id":item}])),
                (
                    "PATCH /rest/v1/profiles",
                    json!([{"user_id":me,"username":"alex","show_activity":false}]),
                ),
                ("POST /functions/v1/send-share", json!({"item":{"id":item}})),
                ("PATCH /rest/v1/notifications", json!([{"id":request}])),
            ],
        );
        let d = api.community().unwrap();
        assert_eq!(d.listening.len(), 1);
        assert_eq!(d.items[0].tracks().len(), 1);
        assert_eq!(d.notices.len(), 1);
        assert_eq!(d.name(&other), "luna");
        let people = api.find_people("@luna").unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].name(), "Luna");
        api.send_action(Action::Respond(request, true)).unwrap();
        api.send_action(Action::Read(item)).unwrap();
        assert!(
            api.update_profile("a!".into(), "".into(), "".into(), false)
                .is_err()
        );
        api.update_profile("@Alex".into(), "Alex".into(), "".into(), false)
            .unwrap();
        api.send_action(Action::Share(
            json!({"kind":"track","ytId":"demo0000000"}),
            other,
            "Hola".into(),
        ))
        .unwrap();
        api.send_action(Action::ReadNotice(request)).unwrap();
        let calls = server.join().unwrap();
        assert!(calls[2].0.contains(&format!("receiver_id=eq.{me}")));
        assert!(calls[8].0.contains(&format!("receiver_id=eq.{me}")));
        assert_eq!(calls[9].1["username"], "alex");
        assert_eq!(calls[10].1["receiverId"], json!(other));
        assert!(calls[11].0.contains(&format!("user_id=eq.{me}")));
        assert!(calls[11].0.contains("read_at=is.null"));
    }
    #[test]
    fn local_paths_never_go_to_a_friend() {
        let mut c = Catalog::default();
        c.media[0].path = Some("/private/test.flac".into());
        assert!(c.share_body(&View::ShareTrack(0)).is_none());
        c.cloud.tracks.insert(
            1,
            super::super::sync::Identity {
                cover_url: None,
                metadata_edited: false,
                id: Uuid::new_v4(),
                yt: Some("demo0000000".into()),
            },
        );
        c.media[1].path = Some("/private/test2.opus".into());
        let i = c.edit(None, "Pruebas", None, &[0, 1]).unwrap();
        let (_, body) = c.share_body(&View::ShareList(i)).unwrap();
        assert_eq!(
            body["playlistSnapshot"]["tracks"].as_array().unwrap().len(),
            1
        );
        assert!(!body.to_string().contains("/private"));
    }
}
