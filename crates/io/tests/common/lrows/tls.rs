//! The links table's rows under the test feature `tls-timing` (spec/SHELL.md
//! 2.11), on real loopback sockets with the fake kernel side of
//! `lrows.rs`. Their keys are made by `openssl` here, as
//! `perf/pins/run.sh tls` makes them.

use std::path::Path;
use std::process::Command;

use ::io::disk::RealDisk;
use ::io::sock::{ClientLink, Keys, Sock};

use super::super::Scratch;
use super::*;

/// The rows.
pub const TLS_ROWS: &[(&str, Row)] = &[
    ("two_members_link_up_and_frames_go_both_ways_under_tls", two_members_under_tls),
    ("a_clients_link_carries_frames_both_ways_under_tls", a_clients_link_under_tls),
    ("a_client_that_trusts_another_authority_is_refused", a_client_of_another_authority_is_refused),
    ("a_full_connection_refuses_a_write_as_would_block", a_full_connection_refuses_as_would_block),
    ("a_slow_clients_16_mib_of_frames_come_whole_under_tls", a_slow_clients_frames_come_whole),
];

/// A test authority named `name` and a certificate for 127.0.0.1 it
/// signs, made in `dir`: `ca.pem`, `server.pem` and `server.key`.
fn made(dir: &Path, name: &str) -> Result<(), String> {
    let run = |args: &[&str]| -> Result<(), String> {
        let out = Command::new("openssl")
            .args(args)
            .current_dir(dir)
            .output()
            .map_err(|e| format!("openssl, which these rows need, did not run: {e}"))?;
        check!(out.status.success(), "openssl {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr));
        Ok(())
    };
    std::fs::write(dir.join("ext.txt"), "subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n")
        .map_err(|e| e.to_string())?;
    let subject = format!("/CN={name}");
    run(&["ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", "ca.key"])?;
    run(&["req", "-x509", "-new", "-key", "ca.key", "-subj", &subject, "-days", "2", "-out", "ca.pem"])?;
    run(&["ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", "server.key"])?;
    run(&["req", "-new", "-key", "server.key", "-subj", "/CN=127.0.0.1", "-out", "server.csr"])?;
    run(&[
        "x509",
        "-req",
        "-in",
        "server.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-days",
        "2",
        "-extfile",
        "ext.txt",
        "-out",
        "server.pem",
    ])
}

/// An authority's keys, made in a folder of `dir`; a server's with its
/// own certificate and key.
fn keys(dir: &Scratch, name: &str, server: bool) -> Result<Keys, String> {
    let d = dir.join(&name.replace(' ', "-"));
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    made(&d, name)?;
    Keys::read(&RealDisk, &d, server)
}

fn two_members_under_tls() -> Result<(), String> {
    let dir = Scratch::new();
    two_members(Some(keys(&dir, "fero test authority", true)?))
}

fn a_clients_link_under_tls() -> Result<(), String> {
    let dir = Scratch::new();
    let k = keys(&dir, "fero test authority", true)?;
    let hosts = ports(1);
    let mut side = Side::start_with(&hosts, 0, DIALS, 64, Some(k.clone()), false)?;
    let addr = side.links().local_addr();
    let mut c = ClientLink::new(connect(addr), Some(&k), addr.ip()).map_err(|e| format!("the handshake: {e}"))?;
    c.write_all(&frame_of(&[client_hello(), an_ask(AskKind::Write, 9, 1)])).unwrap();
    check!(their_hello(&mut c)? == lower_than_none(&hosts), "the server's HELLO names another member");
    check!(side.until(WAIT_MS, |s| s.a.len() >= 2), "came: {:?}", side.a);
    let Arrived::Up { link, hello } = &side.a[0] else { return Err(format!("not an up first: {:?}", side.a)) };
    let link = *link;
    check!(hello[..] == client_hello()[6..], "the up's body is not the client's HELLO");
    let rest = frame_of(&[an_ask(AskKind::Write, 9, 1)]);
    check!(
        matches!(&side.a[1], Arrived::Frame { link: l, frame, .. } if *l == link && *frame == rest),
        "the ask did not follow: {:?}",
        side.a[1]
    );
    let f = frame_of(&[ping(7)]);
    side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    check!(read_frame(&mut c).ok() == Some(f.clone()), "the client did not read the frame");
    // `Sent` counts the frame's own bytes, not the records around them.
    let len = u64::try_from(f.len()).unwrap();
    check!(side.until(WAIT_MS, |s| s.sent.get(&link) == Some(&len)), "sent {:?}, not {len}", side.sent);
    drop(c);
    check!(side.until(WAIT_MS, |s| s.a.len() == 3), "no down: {:?}", side.a);
    check!(side.a[2] == Arrived::Down { link }, "not the down last: {:?}", side.a[2]);
    side.stop()
}

/// 16 MiB of frames to a client that reads a frame a millisecond: the
/// socket fills, then the connection's buffer, whose refusals the link
/// must read as `WouldBlock`, not as an end; every frame comes whole
/// and in order. (The push on a writable pass with nothing queued is
/// not held here: loopback frees too much room at each wake for its
/// case to come by itself.)
fn a_slow_clients_frames_come_whole() -> Result<(), String> {
    let dir = Scratch::new();
    let k = keys(&dir, "fero test authority", true)?;
    let hosts = ports(1);
    let mut side = Side::start_with(&hosts, 0, DIALS, 64, Some(k.clone()), false)?;
    let addr = side.links().local_addr();
    let mut c = ClientLink::new(connect(addr), Some(&k), addr.ip()).map_err(|e| format!("the handshake: {e}"))?;
    c.write_all(&frame_of(&[client_hello()])).unwrap();
    their_hello(&mut c)?;
    check!(side.until(WAIT_MS, |s| !s.a.is_empty()), "no up: {:?}", side.a);
    let Arrived::Up { link, .. } = side.a[0] else { return Err(format!("not an up: {:?}", side.a)) };
    let frames: Vec<Vec<u8>> = (0..256u32)
        .map(|n| {
            let mut f = vec![0; 64 << 10];
            let len = u32::try_from(f.len() - 12).unwrap();
            f[4..8].copy_from_slice(&len.to_le_bytes());
            f[12..16].copy_from_slice(&n.to_le_bytes());
            f
        })
        .collect();
    for f in &frames {
        side.send(Out::Frame { link, frame: Outgoing::whole(f.clone()) });
    }
    for (n, f) in frames.iter().enumerate() {
        let got = read_frame(&mut c).map_err(|e| format!("frame {n} of {} did not come: {e}", frames.len()))?;
        check!(got == *f, "frame {n} came changed");
        thread::sleep(Duration::from_millis(1));
    }
    side.stop()
}

fn a_client_of_another_authority_is_refused() -> Result<(), String> {
    let dir = Scratch::new();
    let k = keys(&dir, "fero test authority", true)?;
    let other = keys(&dir, "another authority", false)?;
    let hosts = ports(1);
    let mut side = Side::start_with(&hosts, 0, QUIET, 64, Some(k), false)?;
    let addr = side.links().local_addr();
    let made = ClientLink::new(connect(addr), Some(&other), addr.ip());
    check!(made.is_err(), "a client that trusts another authority ended its handshake");
    drop(made);
    let ended = side.until(WAIT_MS, |s| s.links().closes(Close::Ended) == 1);
    check!(ended, "the link did not end: {} ended", side.links().closes(Close::Ended));
    check!(side.a.is_empty() && side.m.is_empty(), "something came up: {:?} {:?}", side.a, side.m);
    side.stop()
}

/// A `Sock` pair on loopback, the server's taken and the client's
/// dialled, their sockets not blocking.
fn pair(k: &Keys) -> (Sock, Sock) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let c = TcpStream::connect(addr).unwrap();
    let (t, _) = l.accept().unwrap();
    c.set_nonblocking(true).unwrap();
    t.set_nonblocking(true).unwrap();
    let server = Sock::taken(mio::net::TcpStream::from_std(t), Some(k)).unwrap();
    let client = Sock::dialled(mio::net::TcpStream::from_std(c), Some(k), addr.ip()).unwrap();
    (server, client)
}

/// One read of `s`: its bytes, none on `WouldBlock`.
fn read_some(s: &mut Sock, buf: &mut [u8]) -> Result<usize, String> {
    match s.read(buf) {
        Ok(0) => Err("the link ended".into()),
        Ok(n) => Ok(n),
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(0),
        Err(e) => Err(format!("a read: {e}")),
    }
}

fn a_full_connection_refuses_as_would_block() -> Result<(), String> {
    let dir = Scratch::new();
    let k = keys(&dir, "fero test authority", true)?;
    let (mut server, mut client) = pair(&k);
    let mut buf = vec![0; 64 << 10];
    // The handshake: a byte the client writes is held until it ends,
    // and the server reads it once both sides have driven it.
    check!(client.write(b"x").ok() == Some(1), "the client's first write was not taken whole");
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    loop {
        check!(Instant::now() < end, "the handshake did not end");
        if read_some(&mut server, &mut buf)? == 1 {
            break;
        }
        read_some(&mut client, &mut buf)?;
        client.push().map_err(|e| e.to_string())?;
        thread::sleep(Duration::from_millis(1));
    }
    // The server writes while the client reads nothing: the socket
    // fills, then the connection's buffer, and the write that it then
    // takes nothing of is refused as `WouldBlock`, as a full socket's.
    let chunk = vec![7; 16 << 10];
    let mut taken = 0;
    loop {
        match server.write(&chunk) {
            Ok(n) => {
                check!(n > 0, "a write took nothing and said so");
                taken += n;
                check!(taken < 256 << 20, "the connection never refused a write");
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => return Err(format!("a full connection's write failed as `{e}`, not `WouldBlock`")),
        }
    }
    check!(server.pending(), "refused, with no records held");
    // Every byte taken comes, the server pushing what it holds.
    let mut got = 0;
    let end = Instant::now() + Duration::from_millis(WAIT_MS);
    while got < taken {
        check!(Instant::now() < end, "{got} of {taken} bytes came");
        let n = read_some(&mut client, &mut buf)?;
        check!(buf[..n].iter().all(|&b| b == 7), "a byte that was not written came");
        got += n;
        if n == 0 {
            server.push().map_err(|e| e.to_string())?;
            thread::sleep(Duration::from_millis(1));
        }
    }
    check!(got == taken && !server.pending(), "{got} bytes came of {taken}");
    Ok(())
}
