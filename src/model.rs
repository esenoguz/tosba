use crate::wire::{Post, Role};
use std::sync::mpsc::{Receiver, Sender};

pub enum UploadSource {
    File(std::path::PathBuf),
    Image(Vec<u8>),
}
pub enum Action {
    Game(crate::game::Cmd),
    Personality(u8),
    OfferControl(u8, u64, crate::control::Permit),
    SetPresence(crate::wire::Presence),
    SetVoiceRight(i64, Role, u8, bool),
    Moderate(u8, u64, crate::wire::VoiceAdmin),
    Deafen(bool),
    Admin,
    RenameSpace(String),
    SetRole {
        name: String,
        role: Role,
    },
    Delete(i64),
    Upload {
        source: UploadSource,
        peer: Option<String>,
        space: i64,
        channel: i64,
    },
    Download {
        id: i64,
        size: u64,
        path: std::path::PathBuf,
    },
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
    Reconnect(String),
    Login {
        name: String,
        password: String,
        register: bool,
    },
    Send(String),
    Voice(bool),
    Mute(bool),
    Share(bool),
    ShareWindow(isize),
    ShareMonitor(crate::screen::Monitor),
    Watch(bool),
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePath {
    Direct,
    Turn,
    Checking,
    Server,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub seat: (u8, u64),
    pub server_muted: bool,
    pub deafened: bool,
    pub protected: bool,
    pub voice_rights: crate::wire::VoiceRights,
    pub watcher: Option<(u8, u64)>,
    pub presence: crate::wire::Presence,
    pub path: Option<VoicePath>,
    pub name: String,
    pub skin: Option<u8>,
    pub voice_since: u64,
    pub voice: bool,
    pub voice_channel: i64,
    pub muted: bool,
    pub sharing: bool,
    pub speaking: bool,
}

pub enum Event {
    Profile(crate::game::Profile),
    Battle(crate::game::Battle),
    Scene(crate::wire::Scene),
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
    Mention(i64),
    TextReady(i64),
    Membership(Vec<crate::wire::Space>),
    Channels {
        items: Vec<crate::wire::Channel>,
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
    Clock(u64, std::time::Instant),
    Spaces {
        active: i64,
        items: Vec<crate::wire::Space>,
    },
    Photos(Vec<(String, String)>),
    Connected {
        name: String,
        created: bool,
    },
    Disconnected(String),
    Status(String),
    Browsing {
        space: i64,
        channel: String,
        chat: Vec<Member>,
        media: Vec<Member>,
    },
    Members(Vec<Member>),
    Message(Post),
    Past(Post),
    Watching(bool),
}

pub struct Bridge {
    pub actions: Sender<Action>,
    pub events: Receiver<Event>,
}
