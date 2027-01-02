#![cfg(feature="lab")]
#[path="../../quorum/tests/support/keyed_lab.rs"]
mod lab;
use std::{fs,process::Command};

#[test]
fn canonical_three_groups_record_only_new_samples() {
    let root=tempfile::tempdir().unwrap();
    let mut cluster=lab::Lab::new(root.path());
    let proxy=root.path().join("proxy");
    for dir in (0..15).map(|i|root.path().join(i.to_string())).chain([proxy.clone()]) {
        fs::write(dir.join("domain"),b"3\nt\nbenchmark\nFold\n").unwrap();
    }
    for group in 0..3 {cluster.start(group);}
    let run=||Command::new(env!("CARGO_BIN_EXE_keyed_bench")).arg("lab")
        .arg(&proxy).args(["1","128"]).output().unwrap();
    let first=run();
    assert!(first.status.success(),"{}",String::from_utf8_lossy(&first.stderr));
    let report=String::from_utf8(first.stdout).unwrap();
    println!("{report}");
    assert_eq!(report.matches("canonical group=").count(),3);
    assert!(report.contains("canonical mode=lab run=1 n=384 "));
    let duplicate=run();
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("run ID already in use"));
}
