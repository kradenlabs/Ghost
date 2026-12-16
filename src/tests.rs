use super::scan::*;
use serde_json::json;
use std::{
    fs,
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};
#[test]
fn scan_and_compare() {
    let root = std::env::current_dir()
        .unwrap()
        .join(format!("target/ghost-fixture-{}", std::process::id()));
    fs::create_dir_all(root.join("Cache/Empty")).unwrap();
    for (name, data) in [
        ("First.TxT", "abc"),
        ("Cache/Second.txt", "abc"),
        ("different.tmp", "xyz"),
        ("old.bak", "12345"),
    ] {
        fs::write(root.join(name), data).unwrap();
    }
    assert!(std::process::Command::new("attrib.exe")
        .args(["+h", "+s"])
        .arg(root.join("First.TxT"))
        .status()
        .unwrap()
        .success());
    let p = Progress::default();
    let mut idx = Index::scan(root.clone(), &p).unwrap();
    let s = idx.summary();
    assert_eq!(s["items"], 6);
    assert_eq!(s["size"], 14);
    for k in ["empty", "hidden", "left"] {
        assert_eq!(s["counts"][k], 1)
    }
    assert_eq!(s["counts"]["cache"], 3);
    assert!(s["counts"]["temp"].as_u64().unwrap() >= 1);
    let q = idx.query(&json!({"filter":{"term":"FIRST","ext":".txt","max":3,"since":1}}));
    assert_eq!(q["count"], 1);
    assert_eq!(q["rows"][0]["system"], true);
    assert_eq!(idx.query(&json!({"filter":{"until":1}}))["count"], 0);
    idx.duplicate_scan(&Progress::default());
    assert_eq!(idx.hashes.len(), 2);
    assert!(idx
        .hashes
        .values()
        .all(|h| h == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    assert_eq!(fs::read(root.join("First.TxT")).unwrap(), b"abc");
}
#[test]
fn pause_resume_cancel() {
    let p = Progress::default();
    p.mode.store(1, Relaxed);
    std::thread::scope(|s| {
        let h = s.spawn(|| p.gate());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!h.is_finished());
        p.mode.store(0, Relaxed);
        assert!(h.join().unwrap())
    });
    p.mode.store(2, Relaxed);
    assert!(!p.gate())
}
#[test]
#[ignore]
fn million_entries() {
    let mut idx = Index::default();
    for i in 0..=1000000 {
        idx.rows.push(Entry {
            name: std::ffi::OsString::from(format!("report-{i}.txt")).into_boxed_os_str(),
            parent: 0,
            size: (i * 7919) % 1000003,
            date: 0,
            flags: 0,
        })
    }
    let t = Instant::now();
    assert_eq!(
        idx.query(&json!({"filter":{"sort":"size","desc":true}}))["count"],
        1000000
    );
    println!("sort {:?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(
        idx.query(&json!({"filter":{"term":"report-9999"}}))["count"],
        111
    );
    println!("filter {:?}", t.elapsed());
}
