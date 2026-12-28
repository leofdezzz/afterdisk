//! The MVP loop, end to end, with real files and the real binary.

use std::{fs, path::Path, process::Command};

fn run(data: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_afterdisk"))
        .args(args)
        .env("AFTERDISK_DATA", data)
        .current_dir(data)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    (out.status.success(), text + &String::from_utf8_lossy(&out.stderr))
}

#[test]
fn capture_change_capture_compare_report() {
    let d = tempfile::tempdir().unwrap();
    let (data, disk) = (d.path().join("data"), d.path().join("disk"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(disk.join("photos")).unwrap();
    fs::write(disk.join("photos/a.jpg"), vec![1; 300_000]).unwrap();
    fs::write(disk.join("photos/b.jpg"), vec![2; 50_000]).unwrap();
    let p = disk.to_str().unwrap();

    assert!(run(&data, &["capture", p, "--note", "before"]).0);
    fs::create_dir(disk.join("app")).unwrap();
    fs::write(disk.join("app/blob.bin"), vec![3; 5_000_000]).unwrap();
    fs::remove_file(disk.join("photos/b.jpg")).unwrap();
    fs::rename(disk.join("photos/a.jpg"), disk.join("photos/cover.jpg")).unwrap();
    let (ok, text) = run(&data, &["capture", p]);
    assert!(ok, "{text}");

    let (ok, json) = run(&data, &["--json", "diff"]);
    assert!(ok, "{json}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let kinds: Vec<_> = v["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["kind"].as_str().unwrap(), c["path"].as_str().unwrap()))
        .collect();
    assert_eq!(
        kinds,
        [("created", "app"), ("removed", "photos/b.jpg"), ("moved", "photos/cover.jpg")]
    );

    let (ok, html) = run(&data, &["report", "--anonymize"]);
    assert!(ok && html.contains("<!doctype html>"));
    assert!(!html.contains("cover") && !html.contains("blob"));
    assert!(run(&data, &["history", "app"]).1.contains('—'));
    assert!(run(&data, &["insights"]).0);
    assert!(run(&data, &["forget", "1"]).0);
    assert!(run(&data, &["log"]).1.contains("#2"));
    assert!(!run(&data, &["diff"]).0);
}
