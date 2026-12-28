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

#[test]
#[cfg(unix)]
fn traces_a_command_and_finds_what_an_uninstaller_forgot() {
    let d = tempfile::tempdir().unwrap();
    let (data, disk) = (d.path().join("data"), d.path().join("disk"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&disk).unwrap();
    let p = disk.to_str().unwrap();
    let script = format!("mkdir -p {p}/agent/bin && head -c 200000 /dev/zero > {p}/agent/bin/run");
    let (ok, text) =
        run(&data, &["trace", "run", "--name", "Agent", "--root", p, "--", "sh", "-c", &script]);
    assert!(ok && text.contains("agent/") && text.contains("1 files created"), "{text}");
    assert!(run(&data, &["trace", "list"]).1.contains("Agent"));
    assert!(run(&data, &["trace", "residue"]).1.contains("still there"));
    fs::remove_dir_all(disk.join("agent")).unwrap();
    assert!(run(&data, &["trace", "residue"]).1.contains("Nothing is left"));
    let (ok, html) = run(&data, &["trace", "report", "--anonymize"]);
    assert!(ok && html.contains("<!doctype html>") && !html.contains("gent"));

    // A program that cannot start leaves no session behind.
    assert!(!run(&data, &["trace", "run", "--root", p, "--", "/does/not/exist"]).0);
    assert!(run(&data, &["trace", "start", "x", "--no-wait", "--root", p]).0);
    fs::write(disk.join("new"), "x").unwrap();
    let (ok, text) = run(&data, &["trace", "stop"]);
    assert!(ok && text.contains("/new"), "{text}");
    assert!(run(&data, &["trace", "delete", "1"]).0);
    assert!(!run(&data, &["trace", "show", "1"]).0);
}

#[test]
fn watch_prints_events_as_json_lines() {
    let d = tempfile::tempdir().unwrap();
    let disk = d.path().join("disk");
    fs::create_dir(&disk).unwrap();
    let target = disk.clone();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        fs::write(target.join("seen.txt"), "x").unwrap();
    });
    let (ok, text) = run(d.path(), &["--json", "watch", disk.to_str().unwrap(), "--seconds", "3"]);
    writer.join().unwrap();
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!((v["kind"].as_str(), v["path"].as_str()), (Some("created"), Some("seen.txt")));
}

/// The real binary, looking at the real system lists, with a private home folder.
#[test]
#[cfg(target_os = "linux")]
fn traces_system_changes() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    fs::create_dir_all(home.join(".config/autostart")).unwrap();
    let script = "mkdir -p ~/.config/environment.d ~/.config/systemd/user && \
        echo x > ~/.config/autostart/agent.desktop && \
        echo x > ~/.config/systemd/user/agent.service && \
        echo 'AGENT_KEY=hunter2' > ~/.config/environment.d/agent.conf";
    let out = Command::new(env!("CARGO_BIN_EXE_afterdisk"))
        .args(["--json", "trace", "run", "--root"])
        .arg(&home)
        .args(["--", "sh", "-c", script])
        .env("AFTERDISK_DATA", d.path().join("data"))
        .env("HOME", &home)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let has = |area: &str, name: &str| {
        v["system"].as_array().unwrap().iter().any(|c| {
            c["area"] == area && c["kind"] == "added" && c["name"].as_str().unwrap().contains(name)
        })
    };
    assert!(has("startup", "agent.desktop") && has("service", "agent.service"), "{text}");
    assert!(has("environment", "AGENT_KEY"));
    // Neither the variable's value nor the command's arguments are kept.
    assert!(!text.contains("hunter2"), "{text}");
}
