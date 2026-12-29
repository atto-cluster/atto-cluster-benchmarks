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
use atto_transport::proxy::{Identity, Proxy};
use atto_wire::Kind;
use std::{fs, time::Instant};
fn main() {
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
    let owner = launch(dir, ["owner", "1", "11", "counter.db"]);

    let addr = owner.1;
    let gate = std::sync::Arc::new(std::sync::Barrier::new(32));
    let mut tasks = vec![];
    for client in 1..=32u64 {
        let mut p = Proxy::new(
            3,
            2,
            Identity {
                ca: ca.clone(),
                leaf: c.clone(),
                key: ck.clone(),
            },
        );
        assert!(p.install(1, 11, vec![(addr, "localhost".into())]));
        let barrier = gate.clone();
        tasks.push(std::thread::spawn(move || {
            barrier.wait();
            let start = Instant::now();
            let mut ok = 0;
            let mut full = 0;
            while start.elapsed().as_secs() < 20 {
                let id = (client << 48) + ok + 1;
                match p.send(1, id, 1u64.to_be_bytes().to_vec()).unwrap() {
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
        ok += a;
        full += b;
    }
    #[cfg(target_os="linux")]
    let info = fs::read_to_string(format!("/proc/{}/status", owner.0.id())).unwrap();
    #[cfg(not(target_os="linux"))]
    let peak = "peak RSS unavailable";
    #[cfg(target_os="linux")]
    let peak = info.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    println!("20s/32 clients: commits={ok} full={full} {peak}");
    assert!(ok > 0 && full > 0);
    drop(owner);
    let db = atto_streams::Log::activate(&dir.join("counter.db"), 2, 12).unwrap();
    assert_eq!(db.total().unwrap(), ok);
}
