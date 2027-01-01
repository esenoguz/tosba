//! A single pair's data path. SDP and trickled candidates travel over the
//! authenticated room connection. A failed pair can fall back independently.
use crate::model::VoicePath;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::mpsc::{self, Receiver, Sender},
    time::{sleep, timeout},
};
use webrtc::{
    api::APIBuilder,
    data_channel::{RTCDataChannel, data_channel_init::RTCDataChannelInit},
    ice_transport::{ice_candidate::RTCIceCandidateInit, ice_server::RTCIceServer},
    peer_connection::{
        RTCPeerConnection,
        configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState,
        sdp::{sdp_type::RTCSdpType, session_description::RTCSessionDescription},
    },
};

const MAX_PACKET: usize = 14 * 1024;

pub struct Peer {
    pub signals: Sender<String>,
    pub events: Receiver<PeerEvent>,
    pub outgoing: Sender<Vec<u8>>,
}

pub enum PeerEvent {
    Signal(String),
    Open(VoicePath),
    Data(Vec<u8>),
    Closed,
}

#[derive(Serialize, Deserialize)]
enum Signal {
    Description(RTCSessionDescription),
    Candidate(RTCIceCandidateInit),
}

pub fn start(
    offerer: bool,
    turn_host: String,
    username: String,
    password: String,
    sent: Arc<AtomicU64>,
) -> Peer {
    let config = endpoints(&turn_host, username, password);
    configured_peer(offerer, config, APIBuilder::new(), sent)
}

fn endpoints(turn_host: &str, username: String, password: String) -> RTCConfiguration {
    RTCConfiguration {
        ice_servers: vec![
            RTCIceServer {
                urls: vec![format!("stun:{turn_host}:3478")],
                ..Default::default()
            },
            RTCIceServer {
                urls: vec![format!("turn:{turn_host}:3478?transport=udp")],
                username,
                credential: password,
            },
        ],
        ..Default::default()
    }
}

fn configured_peer(
    offerer: bool,
    config: RTCConfiguration,
    builder: APIBuilder,
    sent: Arc<AtomicU64>,
) -> Peer {
    let (signals, incoming) = mpsc::channel(64);
    let (outgoing, packets) = mpsc::channel(32);
    let (events, rx) = mpsc::channel(128);
    tokio::spawn(async move {
        let api = builder.build();
        if let Ok(pc) = api.new_peer_connection(config).await {
            // Dropping the receiver also cancels a pending handshake or send.
            tokio::select! {
                _ = events.closed() => {},
                _ = run(&pc, offerer, &events, incoming, packets, sent) => {},
            }
            let _ = events.send(PeerEvent::Closed).await;
            let _ = timeout(Duration::from_secs(3), pc.close()).await;
        } else {
            let _ = events.send(PeerEvent::Closed).await;
        }
    });
    Peer {
        signals,
        events: rx,
        outgoing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use webrtc::api::setting_engine::SettingEngine;

    fn local_peer(offerer: bool) -> Peer {
        let mut engine = SettingEngine::default();
        engine.set_include_loopback_candidate(true);
        engine.set_ip_filter(Box::new(|ip| ip.is_loopback() && ip.is_ipv4()));
        configured_peer(
            offerer,
            RTCConfiguration::default(),
            APIBuilder::new().with_setting_engine(engine),
            Default::default(),
        )
    }

    #[tokio::test]
    async fn exchanges_binary_data_over_loopback() {
        exchange(local_peer(true), local_peer(false), VoicePath::Direct).await;
    }

    #[tokio::test]
    #[ignore = "Registers two test accounts and requires UDP access to the deployed relay"]
    async fn oracle_turn_only() -> Result<()> {
        use webrtc::peer_connection::policy::ice_transport_policy::RTCIceTransportPolicy;
        let prefix = crate::client::test_prefix();
        let (_a, _, user_a, password_a) =
            crate::client::register_test(&format!("{prefix}A")).await?;
        let (_b, _, user_b, password_b) =
            crate::client::register_test(&format!("{prefix}B")).await?;
        let relay = |offerer, user, password| {
            let mut config = endpoints(crate::wire::HOST, user, password);
            config.ice_transport_policy = RTCIceTransportPolicy::Relay;
            configured_peer(offerer, config, APIBuilder::new(), Default::default())
        };
        exchange(
            relay(true, user_a, password_a),
            relay(false, user_b, password_b),
            VoicePath::Turn,
        )
        .await;
        Ok(())
    }

    async fn exchange(mut left: Peer, mut right: Peer, expected: VoicePath) {
        timeout(Duration::from_secs(12), async {
            let mut open = [false; 2];
            let mut sent = false;
            loop {
                let (index, event, remote) = tokio::select! {
                    e = left.events.recv() => (0, e, &right.signals),
                    e = right.events.recv() => (1, e, &left.signals),
                };
                match event {
                    Some(PeerEvent::Signal(signal)) => remote.send(signal).await.unwrap(),
                    Some(PeerEvent::Open(path)) => {
                        assert_eq!(path, expected);
                        open[index] = true;
                    }
                    Some(PeerEvent::Data(bytes)) => {
                        assert_eq!(index, 1);
                        assert_eq!(bytes, vec![17; MAX_PACKET]);
                        break;
                    }
                    _ => panic!("Peer disconnected during data transfer"),
                }
                if open == [true, true] && !sent {
                    left.outgoing.send(vec![17; MAX_PACKET]).await.unwrap();
                    sent = true;
                }
            }
        })
        .await
        .expect("Timed out waiting for WebRTC data");
    }
}

fn attach(
    channel: Arc<RTCDataChannel>,
    opened: Sender<Arc<RTCDataChannel>>,
    closed: Sender<()>,
    events: Sender<PeerEvent>,
) {
    // The channel owns the callbacks. Never retain a strong self-reference.
    let weak = Arc::downgrade(&channel);
    channel.on_open(Box::new(move || {
        if let Some(dc) = weak.upgrade() {
            let _ = opened.try_send(dc);
        }
        Box::pin(async {})
    }));
    let failed = closed.clone();
    channel.on_error(Box::new(move |_| {
        let _ = failed.try_send(());
        Box::pin(async {})
    }));
    channel.on_close(Box::new(move || {
        let _ = closed.try_send(());
        Box::pin(async {})
    }));
    channel.on_message(Box::new(move |msg| {
        if !msg.is_string && (1..=MAX_PACKET).contains(&msg.data.len()) {
            // Don't block the SCTP reader on late media.
            let _ = events.try_send(PeerEvent::Data(msg.data.to_vec()));
        }
        Box::pin(async {})
    }));
}

async fn send_description(
    pc: &RTCPeerConnection,
    events: &Sender<PeerEvent>,
    description: RTCSessionDescription,
) -> Result<()> {
    let json = serde_json::to_string(&Signal::Description(description.clone()))?;
    pc.set_local_description(description).await?;
    events.send(PeerEvent::Signal(json)).await?;
    Ok(())
}

async fn selected_path(pc: &RTCPeerConnection) -> VoicePath {
    let Some(pair) = pc
        .sctp()
        .transport()
        .ice_transport()
        .get_selected_candidate_pair()
        .await
    else {
        return VoicePath::Checking;
    };
    // webrtc 0.14 keeps both fields private. Read only the type tokens
    // from the selected pair's Display format and fail closed on changes.
    let description = pair.to_string();
    let Some((local, remote)) = description.split_once(" <-> ") else {
        return VoicePath::Checking;
    };
    match (
        local.split_whitespace().nth(2),
        remote.split_whitespace().nth(2),
    ) {
        (Some("relay"), _) | (_, Some("relay")) => VoicePath::Turn,
        (Some("host" | "srflx" | "prflx"), Some("host" | "srflx" | "prflx")) => VoicePath::Direct,
        _ => VoicePath::Checking,
    }
}

async fn run(
    pc: &RTCPeerConnection,
    offerer: bool,
    events: &Sender<PeerEvent>,
    mut incoming: Receiver<String>,
    mut packets: Receiver<Vec<u8>>,
    sent: Arc<AtomicU64>,
) -> Result<()> {
    let (opened, mut ready) = mpsc::channel(1);
    let (closed, mut failed) = mpsc::channel(1);
    let end = closed.clone();
    pc.on_peer_connection_state_change(Box::new(move |state| {
        use RTCPeerConnectionState::{Closed, Disconnected, Failed};
        if matches!(state, Closed | Disconnected | Failed) {
            let _ = end.try_send(());
        }
        Box::pin(async {})
    }));
    let notify = events.clone();
    let end = closed.clone();
    pc.on_ice_candidate(Box::new(move |candidate| {
        if let Some(ice) = candidate {
            let signal = ice
                .to_json()
                .ok()
                .and_then(|item| serde_json::to_string(&Signal::Candidate(item)).ok());
            if !signal.is_some_and(|s| notify.try_send(PeerEvent::Signal(s)).is_ok()) {
                let _ = end.try_send(());
            }
        }
        Box::pin(async {})
    }));

    if offerer {
        let params = RTCDataChannelInit {
            ordered: Some(false),
            max_retransmits: Some(0),
            ..Default::default()
        };
        let dc = pc.create_data_channel("ses", Some(params)).await?;
        attach(dc, opened, closed, events.clone());
        send_description(pc, events, pc.create_offer(None).await?).await?;
    } else {
        let notify = events.clone();
        pc.on_data_channel(Box::new(move |channel| {
            if channel.label() == "ses" {
                attach(channel, opened.clone(), closed.clone(), notify.clone());
            }
            Box::pin(async {})
        }));
    }

    let deadline = sleep(Duration::from_secs(20));
    tokio::pin!(deadline);
    let mut remote_set = false;
    let mut pending = Vec::new();
    let mut channel = None;
    let mut path = VoicePath::Checking;
    let mut refresh = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = &mut deadline, if channel.is_none() => break,
            _ = failed.recv() => break,
            dc = ready.recv(), if channel.is_none() => {
                let Some(dc) = dc else { break };
                channel = Some(dc);
                path = selected_path(pc).await;
                events.send(PeerEvent::Open(path)).await?;
            }
            _ = refresh.tick(), if channel.is_some() => {
                let next = selected_path(pc).await;
                if path != next {
                    path = next;
                    events.send(PeerEvent::Open(path)).await?;
                }
            }
            signal = incoming.recv() => {
                let Some(signal) = signal else { break };
                ensure!(signal.len() <= 64 * 1024, "Sinyal sınırı aşıldı");
                match serde_json::from_str(&signal)? {
                    Signal::Description(desc) => {
                        let expected = if offerer { RTCSdpType::Answer } else { RTCSdpType::Offer };
                        ensure!(!remote_set && desc.sdp_type == expected, "Beklenmeyen SDP");
                        pc.set_remote_description(desc).await?;
                        remote_set = true;
                        for ice in pending.drain(..) {
                            pc.add_ice_candidate(ice).await?;
                        }
                        if !offerer {
                            send_description(pc, events, pc.create_answer(None).await?).await?;
                        }
                    }
                    Signal::Candidate(ice) if remote_set => pc.add_ice_candidate(ice).await?,
                    Signal::Candidate(ice) => {
                        // ICE callbacks can race set_local_description on either end.
                        ensure!(pending.len() < 64, "ICE aday sınırı aşıldı");
                        pending.push(ice);
                    }
                }
            }
            packet = packets.recv() => {
                let Some(packet) = packet else { break };
                if let Some(dc) = &channel {
                    if (1..=MAX_PACKET).contains(&packet.len()) && dc.buffered_amount().await < 128 * 1024 {
                        let bytes=timeout(Duration::from_secs(1), dc.send(&packet.into())).await??;
                        sent.fetch_add(bytes as u64,Ordering::Relaxed);
                    }
                }
            }
        }
    }
    Ok(())
}
