use serde::{Deserialize, Serialize};
use tokio_tungstenite::tungstenite::Message;

#[cfg(windows)]
pub const HOST: &str = "92.6.56.131";
pub const PORT: u16 = 443;
pub const VOICE: u8 = 1;
pub const SCREEN: u8 = 2;
pub const HEADER: usize = 11;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct User {
    pub id: u8,
    pub session: u64,
    pub name: String,
    pub voice: bool,
    pub muted: bool,
    pub sharing: bool,
    pub watching: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Space {
    pub id: i64,
    pub name: String,
    pub invite: String,
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    CheckUpdate,
    Spaces,
    CreateSpace(String),
    JoinSpace(String),
    SwitchSpace(i64),
    Photo(String),
    Account {
        name: String,
        password: String,
        register: bool,
        rename: Option<String>,
    },
    Chat(String),
    Voice(bool),
    Mute(bool),
    Share(bool),
    Watch(bool),
    Signal(u8, u64, String),
}

#[derive(Serialize, Deserialize)]
pub enum Reply {
    Update(String),
    Spaces {
        active: i64,
        items: Vec<Space>,
    },
    Photos(Vec<(String, String)>),
    Welcome {
        name: String,
        id: u8,
        turn_user: String,
        turn_pass: String,
    },
    Users(Vec<User>),
    Chat(String, String),
    Signal(u8, u64, String),
    Notice(String),
}

pub fn json(value: &impl Serialize) -> Message {
    Message::text(serde_json::to_string(value).expect("SES protocol uses only JSON values"))
}

// Client -> server: recipient mask. Server -> client: authenticated sender id.
pub fn media(kind: u8, address: u16, seq: u64, data: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(HEADER + data.len());
    buf.push(kind);
    buf.extend_from_slice(&address.to_be_bytes());
    buf.extend_from_slice(&seq.to_be_bytes());
    buf.extend_from_slice(data);
    buf
}

pub fn unpack(buf: &[u8]) -> Option<(u8, u16, u64, &[u8])> {
    if buf.len() <= HEADER {
        return None;
    }
    let body = &buf[HEADER..];
    match buf[0] {
        VOICE if body.len() <= 1500 => (),
        SCREEN if body.len() <= 400_000 => (),
        _ => return None,
    }
    Some((
        buf[0],
        u16::from_be_bytes(buf[1..3].try_into().ok()?),
        u64::from_be_bytes(buf[3..HEADER].try_into().ok()?),
        body,
    ))
}
