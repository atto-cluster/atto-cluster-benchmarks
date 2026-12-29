fn credentials() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    use rcgen::*;
    let mut p = CertificateParams::default();
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let root = KeyPair::generate().unwrap();
    let ca = p.self_signed(&root).unwrap();
    let leaf = |name: &str| {
        let k = KeyPair::generate().unwrap();
        let mut p = CertificateParams::new(vec![name.to_string()]).unwrap();
        p.distinguished_name.push(DnType::CommonName, name);
        let cert = p.signed_by(&k, &ca, &root).unwrap();
        (cert.der().to_vec(), k.serialize_der())
    };
    let (s, sk) = leaf("localhost");
    let (c, ck) = leaf("client.local");
    (ca.der().to_vec(), s, sk, c, ck)
}

use atto_deploy::launch;
use atto_wire_v2::{
    v2::{Offer, Request},
    Frame, Kind,
};
use std::io::{Read, Write};
fn send(peer: &mut (impl Read + Write), req: &Request) {
    let mut buf = Vec::with_capacity(80);
    req.write(1, &mut buf).unwrap();
    peer.write_all(&buf).unwrap();
    peer.flush().unwrap();
}
fn status(peer: &mut impl Read) -> u8 {
    let mut b = [0];
    peer.read_exact(&mut b).unwrap();
    b[0]
}
fn increment(peer: &mut (impl Read + Write), credit: u8, id: u64) -> Kind {
    let mut frame = Frame {
        kind: Kind::Send,
        schema: 1,
        actor: 3,
        sender: 2,
        correlation: id,
        epoch: 1,
        incarnation: 11,
        payload: vec![],
    };
    if credit != 0 {
        let mut req = Request {
            cancel: false,
            deadline_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64
                + 3000,
            frame,
        };
        if credit == 1 {
            send(peer, &req);
            match status(peer) {
                0 => {}
                1 => return Kind::Full,
                b => panic!("unexpected credit status {b}"),
            }
        }
        req.frame.payload = 1u64.to_be_bytes().to_vec();
        send(peer, &req);
        return match status(peer) {
            4 => Kind::Processed,
            1 => Kind::Full,
            b => panic!("unexpected processing status {b}"),
        };
    }
    frame.payload = 1u64.to_be_bytes().to_vec();
    let mut buf = Vec::with_capacity(80);
    frame.write(&mut buf).unwrap();
    peer.write_all(&buf).unwrap();
    peer.flush().unwrap();
    let reply = Frame::read(peer).unwrap();
    frame.payload.clear();
    frame.kind = reply.kind;
    assert_eq!(frame, reply);
    reply.kind
}
use std::{fs, time::Instant};
fn main() {
    run(0);
    run(1);
    run(2)
}
fn run(credit: u8) {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let (ca, s, sk, c, ck) = credentials();
    for (name, b) in [
        ("ca", &ca),
        ("server", &s),
        ("key", &sk),
        ("allowed", &c),
        ("client", &c),
        ("client-key", &ck),
    ] {
        fs::write(dir.join(format!("{name}.der")), b).unwrap();
    }
    let owner = launch(
        dir,
        [
            if credit != 0 { "owner-v2" } else { "owner" },
            "1",
            "11",
            "counter.db",
        ],
    );

    let addr = owner.1;
    let gate = std::sync::Arc::new(std::sync::Barrier::new(32));
    let mut tasks = vec![];
    for client in 1..=32u64 {
        let mut p =
            atto_transport::connect(addr, "localhost".into(), ca.clone(), c.clone(), ck.clone())
                .unwrap();
        if credit != 0 {
            let offer = Offer {
                min: 2,
                max: 2,
                schema: 1,
            };
            offer.write(&mut p).unwrap();
            assert_eq!(Offer::read(&mut p).unwrap(), offer);
        }
        let barrier = gate.clone();
        tasks.push(std::thread::spawn(move || {
            barrier.wait();
            let start = Instant::now();
            let mut ok = 0;
            let mut full = 0;
            while start.elapsed().as_secs() < 20 {
                let id = (client << 48) + ok + 1;
                match increment(&mut p, credit, id) {
                    Kind::Processed => ok += 1,
                    Kind::Full => full += 1,
                    other => panic!("{other:?}"),
                }
            }
            (ok, full)
        }));
    }
    let mut ok = 0;
    let mut full = 0;
    for t in tasks {
        let (a, b) = t.join().unwrap();
        assert!(a > 0, "client starved");
        ok += a;
        full += b;
    }
    #[cfg(target_os = "linux")]
    let info = fs::read_to_string(format!("/proc/{}/status", owner.0.id())).unwrap();
    #[cfg(not(target_os = "linux"))]
    let peak = "peak RSS unavailable";
    #[cfg(target_os = "linux")]
    let peak = info.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    println!("credit={credit} 20s/32 clients commits={ok} full={full} {peak}");
    assert!(ok > 0);
    drop(owner);
    let db = atto_streams::Log::activate(&dir.join("counter.db"), 2, 12).unwrap();
    assert_eq!(db.total().unwrap(), ok);
}
