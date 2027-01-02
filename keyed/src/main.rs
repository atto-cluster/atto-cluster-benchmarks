//! Committed end-to-end diagnostic for a dedicated three-group Fold cluster.
//! The std host owns clocks, networking, allocation and measurement.
use atto_consensus::{oaid::{Call,Domain,Op,Status},oaid_client::{Cluster,Proxy,Sessions,now}};
use std::{collections::BTreeSet,env,fs,net::IpAddr,path::Path,sync::{Arc,Barrier},
    thread,time::{Duration,Instant}};

const WARM:u64=8;
const BUDGET:Duration=Duration::from_secs(10);

fn eligible(field:bool,addresses:&[IpAddr])->bool {
    let ips:BTreeSet<_>=addresses.iter().map(IpAddr::to_canonical).collect();
    addresses.len()==15 && if field {
        ips.len()==15 && ips.iter().all(|i|!i.is_loopback() && !i.is_unspecified() && !i.is_multicast())
    } else {ips.iter().all(IpAddr::is_loopback)}
}

fn keys(d:&Domain,run:u64)->[Vec<u8>;3] {
    assert_eq!(d.groups,3);
    assert_eq!(d.namespace,"benchmark");
    assert_eq!(d.actor_type,"Fold");
    let mut prefix=b"OAID\x01".to_vec();
    for name in [&d.tenant,&d.namespace,&d.actor_type] {
        prefix.extend((name.len() as u16).to_be_bytes());
        prefix.extend(name.as_bytes());
    }
    prefix.extend([5,2,4]);
    prefix.extend(run.to_be_bytes());
    prefix.push(4);
    let mut result:[Vec<u8>;3]=Default::default();
    for salt in 0..1024u64 {
        let mut key=prefix.clone();
        key.extend(salt.to_be_bytes());
        let g=d.home(&key).unwrap() as usize;
        if result[g].is_empty() {result[g]=key;}
        if result.iter().all(|k|!k.is_empty()) {return result;}
    }
    panic!("could not select one OAID per group");
}

fn ensure_fresh(c:&Cluster,dir:&Path,keys:&[Vec<u8>]) {
    let mut s=Sessions::new(c.clone(),c.client.clone(),fs::read(dir.join("client.key.der")).unwrap());
    let end=Instant::now()+Duration::from_secs(30);
    for key in keys {
        for g in 0..3 {
            loop {
                assert!(Instant::now()<end,"no leader or group unavailable");
                let call=Call{op:Op::Locate,group:g,other:g,term:0,generation:0,
                    sequence:0,state:0,value:0,deadline_ms:now()+2000,key:key.clone()};
                if let Ok(r)=s.call(&call) {
                    assert_eq!(r.status,Status::Absent,"run ID already in use");
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn send(p:&mut Proxy,key:&[u8],seq:u64,value:u64) {
    let r=p.send(key,seq,value,BUDGET).expect("missing committed receipt");
    assert_eq!((r.status,r.generation,r.sequence,r.state),(Status::Processed,1,seq,value));
}

fn quantiles(latency:&mut [u128])->[u128;3] {
    latency.sort_unstable();
    [50usize,95,99].map(|q|latency[(q*latency.len()).div_ceil(100)-1])
}

fn main() {
    let argv:Vec<_>=env::args().collect();
    assert_eq!(argv.len(),5,"keyed_bench lab|field DIRECTORY RUN_ID SAMPLES_PER_GROUP");
    let mode=argv[1].as_str();
    assert!(matches!(mode,"lab"|"field"));
    let dir=Path::new(&argv[2]);
    let run=argv[3].parse::<u64>().unwrap();
    let count=argv[4].parse::<usize>().unwrap();
    assert!(run>0 && (32..=10_000).contains(&count));
    let c=Cluster::read(dir).unwrap();
    let mut addresses=vec![];
    for peer in c.peers.iter().flatten() {
        let list=peer.resolve().unwrap();
        assert_eq!(list.len(),1,"one address required per voter");
        addresses.push(list[0].ip());
    }
    assert!(eligible(mode=="field",&addresses),"unexpected deployment addresses");
    let keys=keys(&c.domain,run);
    ensure_fresh(&c,dir,&keys);
    let gate=Arc::new(Barrier::new(3));
    let mut clients=vec![];
    for key in keys {
        let mut p=Proxy::open(dir,false).unwrap();
        for seq in 1..=WARM {send(&mut p,&key,seq,0);}
        clients.push((p,key));
    }
    let workers:Vec<_>=clients.into_iter().map(|(mut p,key)| {
        let gate=gate.clone();
        thread::spawn(move || {
            let mut ns=Vec::with_capacity(count);
            let before=p.opened();
            gate.wait();
            let start=Instant::now();
            for i in 1..=count {
                let stamp=Instant::now();
                send(&mut p,&key,WARM+i as u64,0);
                ns.push(stamp.elapsed().as_nanos());
            }
            let finish=Instant::now();
            let sessions=p.opened()-before;
            // A nonzero final input and its retry check the saved answer.
            for _ in 0..2 {send(&mut p,&key,WARM+count as u64+1,1);}
            (start,finish,ns,sessions)
        })
    }).collect();
    let mut results:Vec<_>=workers.into_iter().map(|t|t.join().unwrap()).collect();
    let from=results.iter().map(|r|r.0).min().unwrap();
    let until=results.iter().map(|r|r.1).max().unwrap();
    let mut total=vec![];
    for (g,(start,finish,ns,opened)) in results.iter_mut().enumerate() {
        total.extend_from_slice(ns);
        let [p50,p95,p99]=quantiles(ns);
        println!("canonical group={g} n={count} p50_ns={p50} p95_ns={p95} p99_ns={p99} connections={opened} elapsed_ns={}",
            finish.duration_since(*start).as_nanos());
    }
    let [p50,p95,p99]=quantiles(&mut total);
    let rate=total.len() as f64/until.duration_since(from).as_secs_f64();
    let rss=fs::read_to_string("/proc/self/status").ok().and_then(|s|s.lines()
        .find_map(|l|l.strip_prefix("VmHWM:")?.split_whitespace().next()?.parse::<u64>().ok()));
    println!("canonical mode={mode} run={run} n={} committed_per_s={rate:.2} p50_ns={p50} p95_ns={p95} p99_ns={p99} client_peak_kib={rss:?}",total.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_quantiles_and_lab_isolation() {
        let mut data:Vec<_>=(1..=101).rev().collect();
        assert_eq!(quantiles(&mut data),[51,96,100]);
        let local=["127.0.0.1".parse().unwrap();15];
        assert!(eligible(false,&local));
        assert!(!eligible(true,&local));
        let mut ips:Vec<IpAddr>=(1..=15).map(|i|format!("192.0.2.{i}").parse().unwrap()).collect();
        assert!(eligible(true,&ips));
        ips[4]="::ffff:127.0.0.1".parse().unwrap();
        assert!(!eligible(true,&ips));
    }
}
