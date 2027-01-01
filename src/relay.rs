use std::any::Any;
use std::collections::HashMap;
use std::io::{Error as IoError, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::Context;
use async_trait::async_trait;
use tokio::net::UdpSocket;
use turn::Error;
use turn::auth::{AuthHandler, generate_auth_key};
use turn::relay::RelayAddressGenerator;
use turn::relay::relay_range::RelayAddressGeneratorRanges;
use turn::server::Server;
use turn::server::config::{ConnConfig, ServerConfig};
use webrtc_util::vnet::net::Net;
use webrtc_util::{Conn, Result as SocketResult};

const REALM: &str = "ses";
const PUBLIC: IpAddr = IpAddr::V4(Ipv4Addr::new(92, 6, 56, 131));
const FIRST: u16 = 49160;
const LAST: u16 = 49359;
type ActivePorts = Arc<[AtomicBool; (LAST - FIRST + 1) as usize]>;

struct Sessions(Arc<RwLock<HashMap<String, String>>>);

impl AuthHandler for Sessions {
    fn auth_handle(&self, user: &str, realm: &str, _: SocketAddr) -> Result<Vec<u8>, Error> {
        if realm != REALM || user.is_empty() {
            return Err(Error::ErrNoSuchUser);
        }
        let sessions = self.0.read().map_err(|_| Error::ErrNoSuchUser)?;
        let password = sessions
            .get(user)
            .filter(|p| !p.is_empty())
            .ok_or(Error::ErrNoSuchUser)?;
        Ok(generate_auth_key(user, REALM, password))
    }
}

pub async fn start(auth: Arc<RwLock<HashMap<String, String>>>) -> anyhow::Result<Server> {
    // UDP connect yalnızca çıkış rotasını seçer. Oracle'ın genel IP'si NAT arkasında.
    let local = {
        let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        route.connect(SocketAddr::new(PUBLIC, 3478)).await?;
        route.local_addr()?.ip()
    };
    let listener = UdpSocket::bind((local, 3478))
        .await
        .context("STUN/TURN UDP 3478 açılamadı")?;
    let generator = RestrictedPorts {
        range: RelayAddressGeneratorRanges {
            relay_address: PUBLIC,
            min_port: FIRST,
            max_port: LAST,
            max_retries: 32,
            address: local.to_string(),
            net: Arc::new(Net::new(None)),
        },
        active: Arc::new(std::array::from_fn(|_| AtomicBool::new(false))),
    };
    Ok(Server::new(ServerConfig {
        conn_configs: vec![ConnConfig {
            conn: Arc::new(listener),
            relay_addr_generator: Box::new(generator),
        }],
        realm: REALM.into(),
        auth_handler: Arc::new(Sessions(auth)),
        channel_bind_timeout: Duration::ZERO,
        alloc_close_notify: None,
    })
    .await?)
}

struct RestrictedPorts {
    range: RelayAddressGeneratorRanges,
    active: ActivePorts,
}

#[async_trait]
impl RelayAddressGenerator for RestrictedPorts {
    fn validate(&self) -> Result<(), Error> {
        self.range.validate()
    }

    async fn allocate_conn(
        &self,
        use_ipv4: bool,
        port: u16,
    ) -> Result<(Arc<dyn Conn + Send + Sync>, SocketAddr), Error> {
        if !use_ipv4 || (port != 0 && !(FIRST..=LAST).contains(&port)) {
            return Err(Error::ErrRelayAddressInvalid);
        }
        let (socket, advertised) = self.range.allocate_conn(true, port).await?;
        let local = socket.local_addr()?;
        self.active[usize::from(local.port() - FIRST)].store(true, Ordering::Release);
        let relay = RelaySocket {
            socket,
            local,
            active: self.active.clone(),
        };
        Ok((Arc::new(relay), advertised))
    }
}

struct RelaySocket {
    socket: Arc<dyn Conn + Send + Sync>,
    local: SocketAddr,
    active: ActivePorts,
}

impl Drop for RelaySocket {
    fn drop(&mut self) {
        self.active[usize::from(self.local.port() - FIRST)].store(false, Ordering::Release);
    }
}

fn public_peer(ip: IpAddr) -> bool {
    let IpAddr::V4(ip) = ip else { return false };
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && !matches!(
            ip.octets(),
            [0 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [192, 0, 0, _]
                | [192, 88, 99, _]
                | [198, 18..=19, ..]
        )
}

impl RelaySocket {
    fn active_peer(&self, port: u16) -> bool {
        (FIRST..=LAST).contains(&port)
            && port != self.local.port()
            && self.active[usize::from(port - FIRST)].load(Ordering::Acquire)
    }

    // İki kullanıcı da aynı TURN sunucusundaysa NAT'ın çıkışı kendisine
    // geri yönlendirmesine ihtiyaç duymadan yalnızca aktif relay'lere ulaş.
    fn destination(&self, mut peer: SocketAddr) -> SocketResult<SocketAddr> {
        if peer.ip() == PUBLIC && self.active_peer(peer.port()) {
            peer.set_ip(self.local.ip());
            return Ok(peer);
        }
        if peer.ip() == PUBLIC || peer.ip() == self.local.ip() || !public_peer(peer.ip()) {
            return Err(IoError::new(ErrorKind::PermissionDenied, "TURN hedefi engellendi").into());
        }
        Ok(peer)
    }
}

#[async_trait]
impl Conn for RelaySocket {
    async fn connect(&self, addr: SocketAddr) -> SocketResult<()> {
        self.socket.connect(self.destination(addr)?).await
    }

    async fn recv(&self, buf: &mut [u8]) -> SocketResult<usize> {
        Ok(self.recv_from(buf).await?.0)
    }

    async fn recv_from(&self, buf: &mut [u8]) -> SocketResult<(usize, SocketAddr)> {
        loop {
            let (size, mut src) = self.socket.recv_from(buf).await?;
            if src.ip() == self.local.ip() && self.active_peer(src.port()) {
                src.set_ip(PUBLIC);
                return Ok((size, src));
            }
            if src.ip() != self.local.ip() && public_peer(src.ip()) {
                return Ok((size, src));
            }
        }
    }

    async fn send(&self, buf: &[u8]) -> SocketResult<usize> {
        self.socket.send(buf).await
    }

    async fn send_to(&self, buf: &[u8], target: SocketAddr) -> SocketResult<usize> {
        self.socket.send_to(buf, self.destination(target)?).await
    }

    fn local_addr(&self) -> SocketResult<SocketAddr> {
        Ok(self.local)
    }

    fn remote_addr(&self) -> Option<SocketAddr> {
        self.socket.remote_addr()
    }

    async fn close(&self) -> SocketResult<()> {
        self.socket.close().await
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}
