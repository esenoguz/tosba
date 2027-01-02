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
    #[serde(default)]
    pub assistance: Option<bool>,
    #[serde(default)]
    pub presence: Presence,
    pub id: u8,
    pub session: u64,
    pub name: String,
    #[serde(default)]
    pub skin: Option<u8>,
    pub voice: bool,
    pub voice_channel: i64,
    #[serde(default)]
    pub voice_since: u64,
    pub muted: bool,
    #[serde(default)]
    pub server_muted: bool,
    #[serde(default)]
    pub voice_rights: VoiceRights,
    #[serde(default)]
    pub protected: bool,
    pub sharing: bool,
    pub watching: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Space {
    pub id: i64,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Channel {
    pub id: i64,
    pub name: String,
    pub voice: bool,
}

#[derive(Serialize, Deserialize)]
pub enum Request {
    Game(crate::game::Cmd),
    AssistanceReady,
    Control(u8, u64, u64, Control),
    SetPresence(Presence),
    SetVoiceRight(i64, Role, u8, bool),
    Moderate(u8, u64, VoiceAdmin),
    Admin,
    RenameSpace(String),
    SetRole {
        name: String,
        role: Role,
    },
    Delete(i64),
    Upload {
        peer: Option<String>,
        name: String,
        size: u64,
        space: i64,
        channel: i64,
    },
    Part {
        id: i64,
        offset: u64,
        data: String,
    },
    Cancel(i64),
    Download {
        id: i64,
        offset: u64,
    },
    CrewHello,
    Theatre(u8),
    GestureFx(u8),
    SharedCrew,
    Expression(u8),
    CheckUpdate,
    Browse(i64),
    CreateAndBrowse(String),
    Spaces,
    CreateSpace(String),
    AddMember(String),
    CreateChannel {
        name: String,
        voice: bool,
    },
    OpenText(i64),
    VoiceChannel(i64),
    Inbox,
    OpenDm(String),
    Direct {
        to: String,
        text: String,
    },
    SwitchSpace(i64),
    Photo(String),
    Skin(u8),
    Account {
        #[serde(default)]
        version:String,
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
    Profile(crate::game::Profile),
    Battle(crate::game::Battle),
    Control(u8, u64, u64, Control),
    Whisper {
        from: String,
        to: String,
        at: u64,
    },
    Admin {
        space: i64,
        members: Vec<(String, Role)>,
    },
    Role {
        space: i64,
        role: Role,
    },
    Deleted(i64),
    Ready {
        id: i64,
        offset: u64,
    },
    Data {
        id: i64,
        offset: u64,
        data: String,
    },
    FileError(String),
    Mention(i64),
    TextReady(i64),
    VoiceReady(i64),
    Membership(Vec<Space>),
    Channels {
        items: Vec<Channel>,
        active: i64,
    },
    Inbox(Vec<String>),
    DmHistory {
        peer: String,
        items: Vec<Post>,
    },
    Direct {
        peer: String,
        post: Post,
    },
    Expression {
        name: String,
        at: u64,
        level: u8,
    },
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
    Browsing {
        media_space: i64,
        media_role: Role,
        channel: String,
        media: Vec<User>,
        chat: Vec<User>,
    },
    Scene(Scene),
    Users(Vec<User>),
    Chat(Post),
    Past(Post),
    Signal(u8, u64, String),
    Notice(String),
}

#[test]
fn skin_is_optional_in_legacy_rosters_and_accepts_zero() {
    let mut user: User = serde_json::from_str(
        r#"{"id":0,"session":42,"name":"A","voice_channel":-1,"voice":false,"muted":false,"sharing":false,"watching":false}"#,
    )
    .unwrap();
    assert_eq!(user.skin, None);
    for id in 0..=9 {
        user.skin = Some(id);
        let json = serde_json::to_string(&user).unwrap();
        assert_eq!(serde_json::from_str::<User>(&json).unwrap().skin, Some(id));
    }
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

pub fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-')
}
pub fn mentions(body: &str, me: &str) -> bool {
    body.match_indices('@').any(|(i, _)| {
        !body[..i].chars().next_back().is_some_and(name_char)
            && body[i + 1..]
                .split(|c| !name_char(c))
                .next()
                .is_some_and(|n| n.to_lowercase() == me.to_lowercase())
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Presence {
    #[default]
    Online,
    Away,
    Busy,
    Gaming,
    Offline,
}
pub const CONTROL_BATCH: usize = 32;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Control {
    Offer,
    Accept,
    End,
    Alive,
    Input(Vec<Gesture>),
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Gesture {
    Pointer {
        x: u16,
        y: u16,
        buttons: u8,
        wheel: i16,
    },
    Key {
        vk: u8,
        down: bool,
    },
}
pub const FILE_LIMIT: u64 = 20 * 1024 * 1024;
pub const FILE_CHUNK: usize = 192 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub size: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Post {
    pub id: i64,
    pub name: String,
    pub text: String,
    pub file: Option<Attachment>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Owner,
    Admin,
    #[default]
    Member,
    ReadOnly,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum VoiceAdmin {
    Mute(bool),
    Disconnect,
    Move(i64),
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct VoiceRights(pub [u8; 3]);
impl Default for VoiceRights {
    fn default() -> Self {
        Self([7, 0, 0])
    }
}
impl VoiceRights {
    pub fn mask(self, role: Role) -> u8 {
        match role {
            Role::Owner => 7,
            Role::Admin => self.0[0],
            Role::Member => self.0[1],
            Role::ReadOnly => self.0[2],
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub visitor:Option<Box<crate::game::Fighter>>,
    pub id: u8,
    pub at: u64,
    pub cast: Vec<(String, u8)>,
    pub friends: bool,
}
