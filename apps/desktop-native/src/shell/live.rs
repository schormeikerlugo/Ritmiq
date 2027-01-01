//! Phoenix v1. A socket only lives while its Jam or social view is active.
use super::{remote::Session, store::Result};
use serde_json::{Value, json};
use std::{
    io::ErrorKind,
    net::{TcpStream, ToSocketAddrs},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, protocol::WebSocketConfig, stream::MaybeTlsStream};
use uuid::Uuid;

const OFFLINE: &str = "Se perdió la conexión con la Jam.";
pub(super) enum Event {
    Joined,
    Broadcast(String, Value),
    Refresh,
    End,
}
pub(super) struct Link {
    outgoing: SyncSender<(&'static str, Value)>,
    pub events: Receiver<Event>,
}
impl Link {
    #[cfg(test)]
    pub fn fixture() -> (Self, Receiver<(&'static str, Value)>) {
        let (outgoing, commands) = mpsc::sync_channel(32);
        let (_, events) = mpsc::sync_channel(1);
        (Self { outgoing, events }, commands)
    }
    pub fn open(api: Session, id: Option<Uuid>) -> Self {
        let (outgoing, commands) = mpsc::sync_channel(64);
        let (tx, events) = mpsc::sync_channel(128);
        std::thread::spawn(move || {
            let _ = run(api, id, commands, tx);
        });
        Self { outgoing, events }
    }
    pub fn send(&self, event: &'static str, fields: Value) -> bool {
        self.outgoing.try_send((event, fields)).is_ok()
    }
}
type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
fn connect(api: &Session) -> Result<Socket> {
    let url = api.realtime_url()?;
    let host = url.host_str().ok_or(OFFLINE)?;
    let socket = (host, 443)
        .to_socket_addrs()
        .map_err(|_| OFFLINE)?
        .find_map(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(5)).ok())
        .ok_or(OFFLINE)?;
    socket
        .set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|_| OFFLINE)?;
    socket
        .set_write_timeout(Some(Duration::from_secs(8)))
        .map_err(|_| OFFLINE)?;
    let timeout = socket.try_clone().map_err(|_| OFFLINE)?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(256 * 1024))
        .max_frame_size(Some(256 * 1024));
    let (ws, _) = tungstenite::client_tls_with_config(url.as_str(), socket, Some(config), None)
        .map_err(|_| OFFLINE)?;
    timeout
        .set_read_timeout(Some(Duration::from_millis(80)))
        .map_err(|_| OFFLINE)?;
    Ok(ws)
}
fn frame(topic: &str, event: &str, payload: Value, n: u64) -> Message {
    let mut m = json!({"topic":topic,"event":event,"payload":payload,"ref":n.to_string()});
    if topic != "phoenix" {
        m["join_ref"] = json!("1");
    }
    Message::text(m.to_string())
}
fn decode(topic: &str, value: &Value, joined: bool) -> Result<Option<Event>> {
    if value["topic"] != topic {
        return Ok(None);
    }
    let fields = &value["payload"];
    match value["event"].as_str() {
        Some("phx_close" | "phx_error") => Err(OFFLINE.into()),
        Some("phx_reply") if fields["status"] != "ok" => Err(OFFLINE.into()),
        Some("phx_reply") if value["ref"] == "1" && !joined => Ok(Some(Event::Joined)),
        Some("broadcast") if joined => {
            let Some(name) = fields["event"].as_str() else {
                return Ok(None);
            };
            Ok(Some(Event::Broadcast(
                name.into(),
                fields["payload"].clone(),
            )))
        }
        Some("postgres_changes") if joined => {
            let data = &fields["data"];
            if data["table"] == "jam_sessions"
                && data["type"] == "DELETE"
                && data["old_record"]["id"].as_str() == topic.strip_prefix("realtime:jam:")
            {
                Ok(Some(Event::End))
            } else if topic.starts_with("realtime:friends:")
                || matches!(
                    data["table"].as_str(),
                    Some("jam_queue" | "jam_participants")
                )
            {
                Ok(Some(Event::Refresh))
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
}
fn run(
    api: Session,
    id: Option<Uuid>,
    commands: Receiver<(&'static str, Value)>,
    events: SyncSender<Event>,
) -> Result<()> {
    let ws = connect(&api)?;
    exchange(api, id, commands, events, ws)
}
fn exchange(
    api: Session,
    id: Option<Uuid>,
    commands: Receiver<(&'static str, Value)>,
    events: SyncSender<Event>,
    mut ws: Socket,
) -> Result<()> {
    let mut token = api.token()?;
    let (topic, filters) = if let Some(id) = id {
        let filters = ["jam_sessions", "jam_queue", "jam_participants"].map(|table| {
            let key = if table == "jam_sessions" {
                "id"
            } else {
                "session_id"
            };
            json!({"event":"*","schema":"public","table":table,"filter":format!("{key}=eq.{id}")})
        });
        (format!("realtime:jam:{id}"), filters.to_vec())
    } else {
        let owner = api.owner;
        let filters = [
            "friendships",
            "presence",
            "jam_invites",
            "shared_items",
            "notifications",
        ]
        .map(|table| {
            let mut field = json!({"event":"*","schema":"public","table":table});
            if matches!(table, "shared_items" | "jam_invites") {
                field["filter"] = json!(format!("receiver_id=eq.{owner}"));
            } else if table == "notifications" {
                field["filter"] = json!(format!("user_id=eq.{owner}"));
            }
            field
        });
        (format!("realtime:friends:{owner}"), filters.to_vec())
    };
    let join = json!({"access_token":token,"config":{"broadcast":{"ack":false,"self":false},"presence":{"key":""},"postgres_changes":filters,"private":false}});
    ws.send(frame(&topic, "phx_join", join, 1))
        .map_err(|_| OFFLINE)?;
    let mut joined = false;
    let mut heartbeat = Instant::now();
    let mut last_reply = heartbeat;
    let mut n = 1;
    loop {
        if last_reply.elapsed() > Duration::from_secs(if joined { 55 } else { 10 }) {
            return Err(OFFLINE.into());
        }
        if heartbeat.elapsed() >= Duration::from_secs(20) {
            heartbeat = Instant::now();
            n += 1;
            ws.send(frame("phoenix", "heartbeat", json!({}), n))
                .map_err(|_| OFFLINE)?;
            let next = api.token()?;
            if next != token {
                token = next;
                n += 1;
                ws.send(frame(
                    &topic,
                    "access_token",
                    json!({"access_token":token}),
                    n,
                ))
                .map_err(|_| OFFLINE)?;
            }
        }
        loop {
            match commands.try_recv() {
                Ok((name, body)) if joined => {
                    n += 1;
                    ws.send(frame(
                        &topic,
                        "broadcast",
                        json!({"type":"broadcast","event":name,"payload":body}),
                        n,
                    ))
                    .map_err(|_| OFFLINE)?;
                }
                Ok(_) => continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    return Ok(());
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        match ws.read() {
            Ok(Message::Text(text)) => {
                let Ok(m) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if m["topic"] == "phoenix"
                    && m["event"] == "phx_reply"
                    && m["payload"]["status"] == "ok"
                {
                    last_reply = Instant::now();
                }
                if let Some(event) = decode(&topic, &m, joined)? {
                    if matches!(event, Event::Joined) {
                        joined = true;
                        last_reply = Instant::now();
                    }
                    events.try_send(event).map_err(|_| OFFLINE)?;
                }
            }
            Ok(Message::Close(_)) => return Err(OFFLINE.into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return Err(OFFLINE.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_socket_joins_receives_and_sends() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let id = Uuid::new_v4();
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut socket = tungstenite::accept(socket).unwrap();
            let join: Value =
                serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
            let topic = format!("realtime:jam:{id}");
            assert_eq!(join["topic"], topic);
            assert_eq!(join["payload"]["access_token"], "fixture");
            assert_eq!(
                join["payload"]["config"]["postgres_changes"][1]["filter"],
                format!("session_id=eq.{id}")
            );
            socket
                .send(frame(&topic, "phx_reply", json!({"status":"ok"}), 1))
                .unwrap();
            socket
                .send(frame(
                    &topic,
                    "broadcast",
                    json!({"event":"prepare","payload":{"playId":42}}),
                    2,
                ))
                .unwrap();
            let ready: Value =
                serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
            assert_eq!(ready["payload"]["event"], "ready");
            assert_eq!(ready["payload"]["payload"]["playId"], 42);
            socket.close(None).unwrap();
        });
        let tcp = TcpStream::connect(addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let (ws, _) =
            tungstenite::client(format!("ws://{addr}/"), MaybeTlsStream::Plain(tcp)).unwrap();
        if let MaybeTlsStream::Plain(tcp) = ws.get_ref() {
            tcp.set_read_timeout(Some(Duration::from_millis(80)))
                .unwrap();
        }
        let (send, commands) = mpsc::sync_channel(4);
        let (events, recv) = mpsc::sync_channel(4);
        let join = std::thread::spawn(move || {
            exchange(
                Session::fixture(Uuid::new_v4()),
                Some(id),
                commands,
                events,
                ws,
            )
        });
        let next = || recv.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(next(), Event::Joined));
        assert!(matches!(next(),Event::Broadcast(e,p) if e=="prepare"&&p["playId"]==42));
        send.send(("ready", json!({"playId":42}))).unwrap();
        server.join().unwrap();
        assert!(join.join().unwrap().is_err());
    }

    #[test]
    #[ignore = "Solo negocia TLS y WebSocket con la clave publicable, sin entrar en una sala"]
    fn public_realtime() {
        let mut session = Session::fixture(Uuid::new_v4());
        session.api = super::super::remote::Api::configured().unwrap();
        let mut ws = connect(&session).unwrap();
        assert!(ws.send(frame("phoenix", "heartbeat", json!({}), 1)).is_ok());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) {
            if let Ok(Message::Text(t)) = ws.read()
                && let Ok(v) = serde_json::from_str::<Value>(&t)
                && v["event"] == "phx_reply"
                && v["payload"]["status"] == "ok"
            {
                let _ = ws.close(None);
                return;
            }
        }
        panic!("No se recibió la respuesta al latido de Realtime.");
    }
    #[test]
    fn authenticated_room_filters_frames() {
        let topic = "realtime:jam:room";
        let msg = frame(
            topic,
            "broadcast",
            json!({"event":"control","payload":{"action":"pause"}}),
            2,
        );
        let v: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        assert_eq!(v["join_ref"], "1");
        assert!(decode(topic, &v, false).unwrap().is_none());
        assert!(decode("realtime:jam:other", &v, true).unwrap().is_none());
        assert!(
            matches!(decode(topic,&v,true).unwrap(),Some(Event::Broadcast(e,p)) if e=="control"&&p["action"]=="pause")
        );
        assert!(
            decode(
                topic,
                &json!({"topic":topic,"event":"phx_reply","payload":{"status":"error"}}),
                false
            )
            .is_err()
        );
    }
}
