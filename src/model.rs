use std::sync::mpsc::{Receiver, Sender};

pub enum Action {
    CreateSpace(String),
    JoinSpace(String),
    SwitchSpace(i64),
    Photo(String),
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
    pub path: Option<VoicePath>,
    pub name: String,
    pub voice: bool,
    pub muted: bool,
    pub sharing: bool,
    pub speaking: bool,
}

pub enum Event {
    Spaces {
        active: i64,
        items: Vec<crate::wire::Space>,
    },
    Photos(Vec<(String, String)>),
    Connected(String),
    Disconnected(String),
    Status(String),
    Members(Vec<Member>),
    Message {
        name: String,
        text: String,
    },
    Watching(bool),
}

pub struct Bridge {
    pub actions: Sender<Action>,
    pub events: Receiver<Event>,
}
