//! System state that installers touch, beyond files: services, start-up entries,
//! packages, environment variables and, on Windows, the registry.
//!
//! Everything is read without elevation. The only file *contents* read are the
//! system's own lists of environment variables, and of those only the names are
//! kept, with a salted fingerprint to notice changes. `PATH` is the exception: its
//! folders are kept, because an added folder is exactly what one wants to see.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[cfg(windows)]
mod registry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Area {
    /// systemd units, launchd daemons, Windows services.
    Service,
    /// Units and services set to start by themselves.
    EnabledService,
    /// Programs started at login.
    Startup,
    Package,
    /// Entries in the application menu.
    Application,
    ScheduledTask,
    Environment,
    PathEntry,
    /// Files read by every new shell.
    ShellStartup,
    RegistryKey,
}

/// `area -> name -> detail`. A different detail means the item was changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub items: BTreeMap<Area, BTreeMap<String, String>>,
    /// Sources that exist but could not be read.
    pub unreadable: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemChange {
    pub area: Area,
    pub kind: Kind,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub before: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub after: String,
}

impl State {
    fn put(&mut self, area: Area, name: impl Into<String>, detail: impl Into<String>) {
        self.items.entry(area).or_default().insert(name.into(), detail.into());
    }

    fn list(&mut self, dir: &Path) -> Vec<std::fs::DirEntry> {
        match std::fs::read_dir(dir) {
            Ok(d) => d.flatten().collect(),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.unreadable.push(dir.display().to_string());
                }
                Vec::new()
            }
        }
    }

    pub fn len(&self) -> usize {
        self.items.values().map(BTreeMap::len).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn contains(&self, area: Area, name: &str) -> bool {
        self.items.get(&area).is_some_and(|m| m.contains_key(name))
    }
}

/// Details of environment variables are only comparable for the same `salt`.
pub fn probe(home: Option<&Path>, salt: u64) -> State {
    let mut s = State::default();
    platform(&mut s, Path::new("/"), home, salt);
    s
}

pub fn compare(a: &State, b: &State) -> Vec<SystemChange> {
    let mut out = Vec::new();
    let empty = BTreeMap::new();
    let areas: std::collections::BTreeSet<_> = a.items.keys().chain(b.items.keys()).collect();
    for &area in areas {
        let (x, y) = (a.items.get(&area).unwrap_or(&empty), b.items.get(&area).unwrap_or(&empty));
        let shown = |d: &String| if area == Area::Environment { String::new() } else { d.clone() };
        for (name, before) in x {
            let (kind, after) = match y.get(name) {
                None => (Kind::Removed, String::new()),
                Some(after) if after != before => (Kind::Changed, shown(after)),
                Some(_) => continue,
            };
            out.push(SystemChange { area, kind, name: name.clone(), before: shown(before), after });
        }
        for (name, after) in y.iter().filter(|(n, _)| !x.contains_key(*n)) {
            out.push(SystemChange {
                area,
                kind: Kind::Added,
                name: name.clone(),
                before: String::new(),
                after: shown(after),
            });
        }
    }
    out
}

/// FNV-1a over the salt and the value: enough to notice a change, and useless
/// without the salt, which is thrown away with the session.
#[cfg(any(unix, windows))]
fn fingerprint(salt: u64, value: &str) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in salt.to_le_bytes().iter().chain(value.as_bytes()) {
        h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(any(unix, windows))]
fn variable(s: &mut State, scope: &str, name: &str, value: &str, salt: u64) {
    if name.eq_ignore_ascii_case("PATH") {
        for p in value.split(if cfg!(windows) { ';' } else { ':' }).filter(|p| !p.is_empty()) {
            s.put(Area::PathEntry, p, scope);
        }
    } else {
        s.put(Area::Environment, format!("{name} ({scope})"), fingerprint(salt, value));
    }
}

#[cfg(unix)]
fn stamp(p: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    if let Ok(t) = std::fs::read_link(p) {
        return format!("link to {}", t.display());
    }
    std::fs::metadata(p).map_or(String::new(), |m| format!("{} bytes, {}", m.size(), m.mtime()))
}

#[cfg(unix)]
fn shell_files(s: &mut State, root: &Path, home: Option<&Path>) {
    let global = ["etc/profile", "etc/bash.bashrc", "etc/zsh/zshenv", "etc/zsh/zprofile"];
    let personal = [
        ".profile",
        ".bash_profile",
        ".bashrc",
        ".zshenv",
        ".zprofile",
        ".zshrc",
        ".config/fish/config.fish",
    ];
    let mut files: Vec<_> = global.iter().map(|f| root.join(f)).collect();
    files.extend(home.into_iter().flat_map(|h| personal.iter().map(|f| h.join(f))));
    for d in ["etc/profile.d"].map(|d| root.join(d)) {
        files.extend(s.list(&d).into_iter().map(|e| e.path()));
    }
    for f in files.into_iter().filter(|f| f.is_file()) {
        s.put(Area::ShellStartup, f.display().to_string(), stamp(&f));
    }
}

#[cfg(target_os = "linux")]
fn platform(s: &mut State, root: &Path, home: Option<&Path>, salt: u64) {
    // systemd: unit files, and the links that enable them.
    let mut units = vec![
        ("etc/systemd/system", "system"),
        ("usr/lib/systemd/system", "system"),
        ("lib/systemd/system", "system"),
        ("etc/systemd/user", "user"),
        ("usr/lib/systemd/user", "user"),
    ]
    .into_iter()
    .map(|(d, scope)| (root.join(d), scope))
    .collect::<Vec<_>>();
    units.extend(home.map(|h| (h.join(".config/systemd/user"), "personal")));
    for (dir, scope) in units {
        for e in s.list(&dir) {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && (name.ends_with(".wants") || name.ends_with(".requires")) {
                for w in s.list(&e.path()) {
                    let unit = w.file_name().to_string_lossy().into_owned();
                    s.put(Area::EnabledService, format!("{unit} ({scope})"), name.clone());
                }
            } else if !is_dir {
                let area =
                    if name.ends_with(".timer") { Area::ScheduledTask } else { Area::Service };
                s.put(area, format!("{name} ({scope})"), stamp(&e.path()));
            }
        }
    }
    let mut startup = vec![root.join("etc/xdg/autostart")];
    startup.extend(home.map(|h| h.join(".config/autostart")));
    let mut apps = vec![
        root.join("usr/share/applications"),
        root.join("usr/local/share/applications"),
        root.join("var/lib/flatpak/exports/share/applications"),
    ];
    apps.extend(home.map(|h| h.join(".local/share/applications")));
    for (dirs, area) in [(startup, Area::Startup), (apps, Area::Application)] {
        for d in dirs {
            for e in s.list(&d) {
                if e.path().extension().is_some_and(|x| x == "desktop") {
                    s.put(area, e.path().display().to_string(), stamp(&e.path()));
                }
            }
        }
    }
    for d in
        ["etc/cron.d", "etc/cron.daily", "etc/cron.hourly", "etc/cron.weekly", "etc/cron.monthly"]
    {
        for e in s.list(&root.join(d)) {
            s.put(Area::ScheduledTask, e.path().display().to_string(), stamp(&e.path()));
        }
    }
    // Package databases, by the names of their entries.
    for e in s.list(&root.join("var/lib/pacman/local")) {
        let full = e.file_name().to_string_lossy().into_owned();
        // name-version-release
        let mut parts = full.rsplitn(3, '-');
        if let (Some(rel), Some(ver), Some(name)) = (parts.next(), parts.next(), parts.next()) {
            s.put(Area::Package, name, format!("{ver}-{rel}"));
        }
    }
    for e in s.list(&root.join("var/lib/dpkg/info")) {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(pkg) = name.strip_suffix(".list") {
            s.put(Area::Package, pkg, stamp(&e.path()));
        }
    }
    let mut flatpak = vec![root.join("var/lib/flatpak/app")];
    flatpak.extend(home.map(|h| h.join(".local/share/flatpak/app")));
    for d in flatpak {
        for e in s.list(&d) {
            s.put(Area::Package, format!("{} (flatpak)", e.file_name().to_string_lossy()), "");
        }
    }
    // Declared environment, not the environment of this process.
    let mut env = vec![(root.join("etc/environment"), "system")];
    for e in s.list(&root.join("etc/environment.d")) {
        env.push((e.path(), "system"));
    }
    if let Some(h) = home {
        env.extend(s.list(&h.join(".config/environment.d")).iter().map(|e| (e.path(), "personal")));
    }
    for (file, scope) in env {
        for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
            let line = line.trim().trim_start_matches("export ");
            if let Some((k, v)) = line.split_once('=').filter(|_| !line.starts_with('#')) {
                variable(s, scope, k.trim(), v.trim().trim_matches('"'), salt);
            }
        }
    }
    shell_files(s, root, home);
}

#[cfg(all(unix, not(target_os = "linux")))]
fn platform(s: &mut State, root: &Path, home: Option<&Path>, salt: u64) {
    let mut daemons = vec![(root.join("Library/LaunchDaemons"), Area::Service)];
    daemons.push((root.join("Library/LaunchAgents"), Area::Startup));
    daemons.extend(home.map(|h| (h.join("Library/LaunchAgents"), Area::Startup)));
    for (d, area) in daemons {
        for e in s.list(&d) {
            s.put(area, e.path().display().to_string(), stamp(&e.path()));
        }
    }
    let mut apps = vec![root.join("Applications")];
    apps.extend(home.map(|h| h.join("Applications")));
    for d in apps {
        for e in s.list(&d) {
            s.put(Area::Application, e.path().display().to_string(), "");
        }
    }
    for d in ["opt/homebrew/Cellar", "usr/local/Cellar", "opt/homebrew/Caskroom"] {
        for e in s.list(&root.join(d)) {
            let versions: Vec<_> = s
                .list(&e.path())
                .iter()
                .map(|v| v.file_name().to_string_lossy().into_owned())
                .collect();
            s.put(Area::Package, e.file_name().to_string_lossy(), versions.join(", "));
        }
    }
    for f in s.list(&root.join("etc/paths.d")) {
        let text = std::fs::read_to_string(f.path()).unwrap_or_default();
        variable(s, "system", "PATH", &text.lines().collect::<Vec<_>>().join(":"), salt);
    }
    shell_files(s, root, home);
}

#[cfg(windows)]
fn platform(s: &mut State, _: &Path, home: Option<&Path>, salt: u64) {
    registry::collect(s, salt);
    let program_data = std::env::var_os("ProgramData").map(std::path::PathBuf::from);
    let menu = "Microsoft/Windows/Start Menu/Programs";
    let mut dirs: Vec<_> = program_data.into_iter().map(|p| p.join(menu)).collect();
    dirs.extend(home.map(|h| h.join("AppData/Roaming").join(menu)));
    for d in dirs {
        for e in s.list(&d.join("Startup")) {
            s.put(Area::Startup, e.path().display().to_string(), "");
        }
        for e in s.list(&d) {
            s.put(Area::Application, e.path().display().to_string(), "");
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn notices_what_an_installer_does_and_hides_secrets() {
        let d = tempfile::tempdir().unwrap();
        let (root, home) = (d.path().join("root"), d.path().join("home"));
        let put = |p: &str, text: &str| {
            let p = d.path().join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        put("root/etc/environment", "API_TOKEN=hunter2\nPATH=/usr/bin\n# X=1\n");
        put("root/var/lib/pacman/local/foo-bar-1.0-1/desc", "");
        put("home/.bashrc", "");
        let take = || {
            let mut s = State::default();
            platform(&mut s, &root, Some(&home), 42);
            s
        };
        let before = take();
        assert!(compare(&before, &take()).is_empty());

        put("root/usr/lib/systemd/system/agent.service", "");
        fs::create_dir_all(root.join("etc/systemd/system/multi-user.target.wants")).unwrap();
        std::os::unix::fs::symlink(
            "/usr/lib/systemd/system/agent.service",
            root.join("etc/systemd/system/multi-user.target.wants/agent.service"),
        )
        .unwrap();
        put("home/.config/autostart/tray.desktop", "");
        put("home/.bashrc", "export X=1");
        put("root/etc/environment", "API_TOKEN=correct-horse\nPATH=/usr/bin:/opt/agent/bin\n");
        fs::rename(
            root.join("var/lib/pacman/local/foo-bar-1.0-1"),
            root.join("var/lib/pacman/local/foo-bar-2.0-1"),
        )
        .unwrap();
        let changes = compare(&before, &take());
        let has = |area, kind, name: &str| {
            changes.iter().any(|c| (c.area, c.kind) == (area, kind) && c.name.ends_with(name))
        };
        assert!(has(Area::Service, Kind::Added, "agent.service (system)"));
        assert!(has(Area::EnabledService, Kind::Added, "agent.service (system)"));
        assert!(has(Area::Startup, Kind::Added, "tray.desktop"));
        assert!(has(Area::ShellStartup, Kind::Changed, ".bashrc"));
        assert!(has(Area::PathEntry, Kind::Added, "/opt/agent/bin"));
        assert!(has(Area::Environment, Kind::Changed, "API_TOKEN (system)"));
        let pkg = changes.iter().find(|c| c.area == Area::Package).unwrap();
        assert_eq!(
            (pkg.name.as_str(), pkg.before.as_str(), pkg.after.as_str()),
            ("foo-bar", "1.0-1", "2.0-1")
        );
        assert_eq!(changes.len(), 7);
        let text = format!("{changes:?}{before:?}");
        assert!(!text.contains("hunter2") && !text.contains("correct-horse"));
    }
}
