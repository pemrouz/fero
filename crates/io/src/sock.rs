//! A link's socket, plain or under TLS (spec/SHELL.md 2.11, "`tls-timing`:
//! the picks"). TLS is only for the early number, BUILD 3.4's: PERF-08 and
//! PERF-11 read through it. Without the cargo feature `tls-timing`, or
//! with no keys given, a [`Sock`] is the socket itself and [`Keys`] cannot
//! be made; the default build and the packed install never hold TLS.
//!
//! Under the feature a [`Sock`] is the socket under a rustls connection
//! (TLS 1.3, `TLS13_AES_128_GCM_SHA256` alone, the `ring` provider). A read
//! drives the handshake and gives plaintext once the connection holds
//! some; it gives `WouldBlock` only when neither the connection nor the
//! socket has more. A write hands plaintext to the connection and pushes
//! its records to the socket until the socket takes no more. Until the
//! handshake ends the connection takes all it is given, which is only this
//! server's `HELLO`, since the kernel sends nothing before a link is up;
//! from then on it holds at most [`SEND_BUFFER`] bytes, so a write it takes
//! nothing of comes only after the socket refused a push, and gives
//! `WouldBlock` as a full socket would. A link's writer calls [`Sock::push`]
//! on each pass it is writable, so what the connection holds goes out with
//! nothing queued.

use std::io::{self, IoSlice, Read, Write};
use std::path::Path;

#[cfg(feature = "tls-timing")]
use std::sync::Arc;

use mio::net::TcpStream;

use crate::disk::Disk;

/// What the connection may hold to send once its handshake has ended.
pub const SEND_BUFFER: usize = 64 << 10;

/// The keys a server or a client dials and answers with: the test
/// authority's certificate, and a server's own certificate and key.
#[derive(Debug, Clone)]
pub struct Keys {
    #[cfg(feature = "tls-timing")]
    server: Option<Arc<rustls::ServerConfig>>,
    #[cfg(feature = "tls-timing")]
    client: Arc<rustls::ClientConfig>,
}

impl Keys {
    /// The keys from PEM bytes: the authority's certificate `ca`, and for
    /// a server its certificate chain and its key.
    ///
    /// # Errors
    /// Without the feature `tls-timing`, always; with it, bytes that do not
    /// read or a key that does not fit.
    #[cfg(not(feature = "tls-timing"))]
    pub fn from_pem(_ca: &[u8], _server: Option<(&[u8], &[u8])>) -> Result<Keys, String> {
        Err("tls: this build has no TLS (the cargo feature tls-timing)".into())
    }

    /// The keys from PEM bytes: the authority's certificate `ca`, and for
    /// a server its certificate chain and its key.
    ///
    /// # Errors
    /// Bytes that do not read, or a key that does not fit.
    #[cfg(feature = "tls-timing")]
    pub fn from_pem(ca: &[u8], server: Option<(&[u8], &[u8])>) -> Result<Keys, String> {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};
        let mut roots = rustls::RootCertStore::empty();
        for c in CertificateDer::pem_slice_iter(ca) {
            roots
                .add(c.map_err(|e| format!("tls: the authority: {e}"))?)
                .map_err(|e| format!("tls: the authority: {e}"))?;
        }
        let client = rustls::ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|e| format!("tls: {e}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let server = match server {
            None => None,
            Some((chain, key)) => {
                let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain)
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("tls: the server's certificate: {e}"))?;
                let key = PrivateKeyDer::from_pem_slice(key).map_err(|e| format!("tls: the server's key: {e}"))?;
                let c = rustls::ServerConfig::builder_with_provider(provider())
                    .with_protocol_versions(&[&rustls::version::TLS13])
                    .map_err(|e| format!("tls: {e}"))?
                    .with_no_client_auth()
                    .with_single_cert(chain, key)
                    .map_err(|e| format!("tls: the server's key: {e}"))?;
                Some(Arc::new(c))
            }
        };
        Ok(Keys { server, client: Arc::new(client) })
    }

    /// The keys in the folder `dir`, as the timing script makes it:
    /// `ca.pem`, the test authority's certificate, and for a server
    /// `server.pem` and `server.key`. Read through `disk`.
    ///
    /// # Errors
    /// A file that does not read, or the errors of [`Keys::from_pem`].
    pub fn read(disk: &dyn Disk, dir: &Path, server: bool) -> Result<Keys, String> {
        let file = |name: &str| {
            let p = dir.join(name);
            disk.read_small(&p).map_err(|e| format!("tls: {}: {e}", p.display()))
        };
        let ca = file("ca.pem")?;
        if server {
            let (chain, key) = (file("server.pem")?, file("server.key")?);
            Keys::from_pem(&ca, Some((&chain, &key)))
        } else {
            Keys::from_pem(&ca, None)
        }
    }

    /// Whether these keys can answer as a server.
    #[must_use]
    pub fn serves(&self) -> bool {
        #[cfg(feature = "tls-timing")]
        return self.server.is_some();
        #[cfg(not(feature = "tls-timing"))]
        false
    }
}

/// The one provider: `ring`'s, cut to `TLS13_AES_128_GCM_SHA256` (2.11).
/// `ring`'s provider is marked deprecated for its lack of post-quantum key
/// exchange, which a timing of the links' bytes does not need; the frame
/// names it.
#[cfg(feature = "tls-timing")]
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    use rustls::crypto::ring;
    Arc::new(rustls::crypto::CryptoProvider {
        cipher_suites: vec![ring::cipher_suite::TLS13_AES_128_GCM_SHA256],
        ..ring::default_provider()
    })
}

/// A link's socket: plain, or under a rustls connection.
#[derive(Debug)]
pub struct Sock {
    tcp: TcpStream,
    #[cfg(feature = "tls-timing")]
    tls: Option<Box<Tls>>,
}

#[cfg(feature = "tls-timing")]
#[derive(Debug)]
struct Tls {
    conn: rustls::Connection,
    /// The send buffer is held to [`SEND_BUFFER`]: the handshake ended.
    held: bool,
}

impl Sock {
    /// The socket itself.
    #[must_use]
    pub const fn plain(tcp: TcpStream) -> Sock {
        Sock {
            tcp,
            #[cfg(feature = "tls-timing")]
            tls: None,
        }
    }

    /// A link taken: under `keys`, the server's side of a connection;
    /// with none, the socket itself.
    ///
    /// # Errors
    /// Keys that cannot answer as a server.
    pub fn taken(tcp: TcpStream, keys: Option<&Keys>) -> io::Result<Sock> {
        let Some(k) = keys else { return Ok(Sock::plain(tcp)) };
        #[cfg(feature = "tls-timing")]
        {
            let Some(s) = &k.server else { return Err(io::Error::other("tls: no server key")) };
            let conn = rustls::ServerConnection::new(Arc::clone(s)).map_err(io::Error::other)?;
            Ok(Sock { tcp, tls: Some(Box::new(Tls { conn: conn.into(), held: false })) })
        }
        #[cfg(not(feature = "tls-timing"))]
        {
            let _ = (tcp, k);
            Err(io::Error::other("tls: this build has no TLS"))
        }
    }

    /// A member dialled: under `keys`, the client's side of a connection,
    /// the peer named by its IP; with none, the socket itself.
    ///
    /// # Errors
    /// A peer whose address has no IP.
    pub fn dialled(tcp: TcpStream, keys: Option<&Keys>, peer: std::net::IpAddr) -> io::Result<Sock> {
        let Some(k) = keys else { return Ok(Sock::plain(tcp)) };
        #[cfg(feature = "tls-timing")]
        {
            let name = rustls::pki_types::ServerName::from(peer);
            let conn = rustls::ClientConnection::new(Arc::clone(&k.client), name).map_err(io::Error::other)?;
            Ok(Sock { tcp, tls: Some(Box::new(Tls { conn: conn.into(), held: false })) })
        }
        #[cfg(not(feature = "tls-timing"))]
        {
            let _ = (tcp, k, peer);
            Err(io::Error::other("tls: this build has no TLS"))
        }
    }

    /// The socket beneath.
    #[must_use]
    pub const fn tcp(&self) -> &TcpStream {
        &self.tcp
    }

    /// The socket beneath, for its registration.
    pub fn tcp_mut(&mut self) -> &mut TcpStream {
        &mut self.tcp
    }

    /// Whether the connection holds records the socket has not taken.
    #[must_use]
    pub fn pending(&self) -> bool {
        #[cfg(feature = "tls-timing")]
        return self.tls.as_ref().is_some_and(|t| t.conn.wants_write());
        #[cfg(not(feature = "tls-timing"))]
        false
    }

    /// Pushes the connection's records to the socket until it holds none
    /// or the socket takes no more. Whether the socket refused one.
    ///
    /// # Errors
    /// The socket's error but `WouldBlock`.
    pub fn push(&mut self) -> io::Result<bool> {
        #[cfg(feature = "tls-timing")]
        if let Some(t) = &mut self.tls {
            return push(t, &mut self.tcp);
        }
        Ok(false)
    }
}

/// Pushes `t`'s records to `tcp`; whether `tcp` refused one.
#[cfg(feature = "tls-timing")]
fn push(t: &mut Tls, tcp: &mut TcpStream) -> io::Result<bool> {
    while t.conn.wants_write() {
        match t.conn.write_tls(tcp) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(true),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    if !t.held && !t.conn.is_handshaking() {
        t.conn.set_buffer_limit(Some(SEND_BUFFER));
        t.held = true;
    }
    Ok(false)
}

impl Read for Sock {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(feature = "tls-timing")]
        if let Some(t) = &mut self.tls {
            loop {
                match t.conn.reader().read(buf) {
                    Ok(n) => return Ok(n),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e),
                }
                if t.conn.read_tls(&mut self.tcp)? == 0 {
                    return Ok(0);
                }
                t.conn.process_new_packets().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                push(t, &mut self.tcp)?;
            }
        }
        self.tcp.read(buf)
    }
}

impl Write for Sock {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_vectored(&[IoSlice::new(buf)])
    }

    fn write_vectored(&mut self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        #[cfg(feature = "tls-timing")]
        if let Some(t) = &mut self.tls {
            let refused = push(t, &mut self.tcp)?;
            let n = t.conn.writer().write_vectored(bufs)?;
            if n == 0 && bufs.iter().any(|b| !b.is_empty()) {
                // Taken nothing: its buffer is full, which a push leaves
                // so only when the socket refused it.
                return Err(if refused {
                    io::ErrorKind::WouldBlock.into()
                } else {
                    io::Error::other("tls: the connection took nothing")
                });
            }
            push(t, &mut self.tcp)?;
            return Ok(n);
        }
        self.tcp.write_vectored(bufs)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.push().map(|_| ())
    }
}

/// A client's blocking link, as `load` and `load --watch` dial it: the
/// socket itself, or under TLS from the end of its handshake on.
#[derive(Debug)]
pub enum ClientLink {
    /// The socket itself.
    Plain(std::net::TcpStream),
    /// Under TLS, its handshake ended.
    #[cfg(feature = "tls-timing")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>>),
}

impl ClientLink {
    /// A link over `tcp` to the server at `peer`: with `keys`, under TLS,
    /// its handshake run to its end here (within the socket's read
    /// timeout, which the caller sets first); with none, the socket itself.
    ///
    /// # Errors
    /// The handshake's error: a server the keys do not trust among them.
    pub fn new(tcp: std::net::TcpStream, keys: Option<&Keys>, peer: std::net::IpAddr) -> io::Result<ClientLink> {
        let Some(k) = keys else { return Ok(ClientLink::Plain(tcp)) };
        #[cfg(feature = "tls-timing")]
        {
            let name = rustls::pki_types::ServerName::from(peer);
            let mut conn = rustls::ClientConnection::new(Arc::clone(&k.client), name).map_err(io::Error::other)?;
            let mut tcp = tcp;
            while conn.is_handshaking() {
                conn.complete_io(&mut tcp)?;
            }
            Ok(ClientLink::Tls(Box::new(rustls::StreamOwned::new(conn, tcp))))
        }
        #[cfg(not(feature = "tls-timing"))]
        {
            let _ = (tcp, k, peer);
            Err(io::Error::other("tls: this build has no TLS"))
        }
    }

    /// The socket beneath.
    #[must_use]
    pub fn tcp(&self) -> &std::net::TcpStream {
        match self {
            ClientLink::Plain(s) => s,
            #[cfg(feature = "tls-timing")]
            ClientLink::Tls(s) => s.get_ref(),
        }
    }
}

impl Read for ClientLink {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            ClientLink::Plain(s) => s.read(buf),
            #[cfg(feature = "tls-timing")]
            ClientLink::Tls(s) => s.read(buf),
        }
    }
}

impl Write for ClientLink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            ClientLink::Plain(s) => s.write(buf),
            #[cfg(feature = "tls-timing")]
            ClientLink::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            ClientLink::Plain(s) => s.flush(),
            #[cfg(feature = "tls-timing")]
            ClientLink::Tls(s) => s.flush(),
        }
    }
}
