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

use atto_cluster_benchmarks::percentile;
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
    let relay = launch(dir, ["relay", &owner.1.to_string(), "localhost", "."]);
    let mut id = 0u64;
    for (label, addr) in [("direct", owner.1), ("broker", relay.1)] {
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
        let mut call = || {
            id += 1;
            assert_eq!(
                p.send(1, id, 1u64.to_be_bytes().to_vec()),
                Ok(Kind::Processed)
            );
        };
        for _ in 0..100 {
            call()
        }
        let mut samples = Vec::with_capacity(2000);
        let start = Instant::now();
        for _ in 0..2000 {
            let t = Instant::now();
            call();
            samples.push(t.elapsed().as_nanos() as u64);
        }
        let elapsed = start.elapsed().as_secs_f64();
        samples.sort_unstable();
        let q = |n| percentile(&samples, n).unwrap();
        println!(
            "{label} count=2000 ops/s={:.1} p50_ns={} p95_ns={} p99_ns={} p999_ns={}",
            2000.0 / elapsed,
            q(50),
            q(95),
            q(99),
            samples[1997]
        );
    }
    #[cfg(target_os = "linux")]
    for node in [&owner, &relay] {
        let status = fs::read_to_string(format!("/proc/{}/status", node.0.id())).unwrap();
        println!(
            "pid={} {}",
            node.0.id(),
            status.lines().find(|l| l.starts_with("VmHWM:")).unwrap()
        );
    }
    drop(relay);
    let t = Instant::now();
    drop(owner);
    let replacement = launch(dir, ["owner", "2", "12", "counter.db"]);
    let mut p = Proxy::new(
        3,
        2,
        Identity {
            ca,
            leaf: c,
            key: ck,
        },
    );
    assert!(p.install(2, 12, vec![(replacement.1, "localhost".into())]));
    assert_eq!(
        p.send(1, id + 1, 1u64.to_be_bytes().to_vec()),
        Ok(Kind::Processed)
    );
    println!("restart_to_next_commit_us={}", t.elapsed().as_micros());
}
