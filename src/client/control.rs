use super::*;
use crate::control::{Host, Permit};

pub(super) struct Session {
    peer: u8,
    session: u64,
    nonce: u64,
    host: Option<Host>,
    active: bool,
    start: Instant,
    received: Instant,
    sent: Instant,
}
impl Session {
    fn new(peer: u8, session: u64, nonce: u64, host: Option<Host>) -> Self {
        let now = Instant::now();
        Self {
            peer,
            session,
            nonce,
            host,
            active: false,
            start: now,
            received: now,
            sent: now,
        }
    }
    fn outgoing(&self, event: Control) -> Request {
        Request::Control(self.peer, self.session, self.nonce, event)
    }
    fn expired(&self) -> bool {
        !self.active && self.start.elapsed() >= Duration::from_secs(30)
            || self.active && self.received.elapsed() > Duration::from_secs(3)
            || self.host.as_ref().is_some_and(|h| h.permit.stopped())
    }
    fn matches(&self, id: u8, session: u64, nonce: u64) -> bool {
        (self.peer, self.session, self.nonce) == (id, session, nonce)
    }
}

#[test]
fn grant_is_session_scoped_and_only_unanswered_offers_expire() {
    let mut link = Session::new(1, 45, 91, None);
    assert!(link.matches(1, 45, 91));
    assert!(!link.matches(2, 45, 91));
    assert!(!link.matches(1, 46, 91));
    assert!(!link.matches(1, 45, 90));
    link.start -= Duration::from_secs(86400);
    assert!(link.expired());
    link.active = true;
    assert!(!link.expired());
    link.received -= Duration::from_secs(4);
    assert!(link.expired());
}
impl Room {
    fn valid_peer(&self, id: u8, session: u64, host: bool) -> bool {
        let Some(me) = self.users.iter().find(|u| u.id == self.id) else {
            return false;
        };
        let Some(peer) = self
            .users
            .iter()
            .find(|u| u.id == id && u.session == session)
        else {
            return false;
        };
        id != self.id
            && self.voice_pending.is_empty()
            && me.voice
            && peer.voice
            && me.voice_channel == peer.voice_channel
            && me.assistance == Some(true)
            && peer.assistance == Some(true)
            && if host {
                me.sharing
                    && peer.watching
                    && self.capture.is_some()
                    && self.monitor.is_some()
                    && self.window.is_none()
            } else {
                me.watching && peer.sharing && self.viewer.is_some()
            }
    }
    pub(super) fn offer_control(&mut self, id: u8, session: u64, permit: Permit) -> Result<()> {
        if self.remote.is_some() || permit.stopped() || !self.valid_peer(id, session, true) {
            permit.stop();
            return Err(anyhow!(
                "Kontrol için bir ekran paylaş ve aynı ses kanalından izleyen birini seç."
            ));
        }
        let host = Host::new(permit, self.monitor.clone().unwrap());
        host.monitor.check()?;
        let link = Session::new(id, session, rand::random::<u64>().max(1), Some(host));
        self.command(link.outgoing(Control::Offer));
        self.remote = Some(link);
        Ok(())
    }
    pub(super) fn end_control(&mut self) {
        if let Some(link) = self.remote.take() {
            self.command(link.outgoing(Control::End));
            if let Some(v) = &self.viewer {
                let mut state = v.control.lock().unwrap();
                let last_frame = state.last_frame;
                *state = Default::default();
                state.last_frame = last_frame;
            }
        }
    }
    pub(super) fn control_message(&mut self, id: u8, session: u64, nonce: u64, event: Control) {
        if event == Control::Offer {
            if self.remote.is_some() || nonce == 0 || !self.valid_peer(id, session, false) {
                return;
            }
            let mut state = self.viewer.as_ref().unwrap().control.lock().unwrap();
            state.name = self.users.iter().find(|u| u.id == id).unwrap().name.clone();
            state.offered = true;
            self.remote = Some(Session::new(id, session, nonce, None));
            return;
        }
        let Some(link) = self.remote.as_ref() else {
            return;
        };
        if !link.matches(id, session, nonce) {
            return;
        }
        if link.expired() || !self.valid_peer(id, session, link.host.is_some()) {
            self.end_control();
            return;
        }
        let link = self.remote.as_mut().unwrap();
        let ok = match event {
            Control::Accept if !link.active => {
                link.active = link.host.as_ref().is_some_and(|h| h.permit.activate());
                link.active
            }
            Control::Alive => link.active,
            Control::Input(batch) if link.active => {
                link.host.as_mut().is_some_and(|h| h.apply(&batch))
            }
            _ => false,
        };
        if ok {
            link.received = Instant::now()
        } else {
            self.end_control()
        }
    }
    pub(super) fn control_tick(&mut self) {
        let Some(link) = self.remote.as_ref() else {
            return;
        };
        if link.expired() || !self.valid_peer(link.peer, link.session, link.host.is_some()) {
            self.end_control();
            return;
        }
        let link = self.remote.as_mut().unwrap();
        let mut send = None;
        if link.host.is_none() {
            let mut state = self.viewer.as_ref().unwrap().control.lock().unwrap();
            if state.stop || (state.accepted && !state.fresh()) {
                drop(state);
                self.end_control();
                return;
            }
            if state.accepted && !link.active {
                link.active = true;
                link.received = Instant::now();
                send = Some(Control::Accept);
            } else if link.active
                && !state.events.is_empty()
                && link.sent.elapsed() >= Duration::from_millis(20)
            {
                send = Some(Control::Input(std::mem::take(&mut state.events)));
            }
        }
        if link.active && link.sent.elapsed() >= Duration::from_millis(600) && send.is_none() {
            send = Some(Control::Alive)
        }
        if let Some(event) = send {
            link.sent = Instant::now();
            let request = link.outgoing(event);
            self.command(request);
        }
    }
}
