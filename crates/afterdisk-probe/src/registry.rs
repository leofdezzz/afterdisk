//! Registry reading. Read access only, no elevation.
//!
//! Keys carry a last-write time, so noticing changes in large branches does not
//! require reading any values.

use crate::{Area, State, variable};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, FILETIME};
use windows_sys::Win32::System::Registry::*;

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: opened by RegOpenKeyExW and closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn open(parent: HKEY, path: &str) -> Option<Key> {
    let mut out: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated path, valid out-pointer.
    let r = unsafe {
        RegOpenKeyExW(parent, wide(path).as_ptr(), 0, KEY_READ | KEY_WOW64_64KEY, &mut out)
    };
    (r == ERROR_SUCCESS).then_some(Key(out))
}

impl Key {
    /// `(name, last write)` of each subkey.
    fn subkeys(&self) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        let mut name = [0u16; 256]; // the documented maximum is 255
        for i in 0.. {
            let mut len = name.len() as u32;
            let mut t = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            // SAFETY: buffer and length agree; unused outputs may be null.
            let r = unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    name.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut t,
                )
            };
            if r != ERROR_SUCCESS {
                break;
            }
            let time = (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
            out.push((String::from_utf16_lossy(&name[..len as usize]), time));
        }
        out
    }

    fn value_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut name = vec![0u16; 16_384];
        for i in 0.. {
            let mut len = name.len() as u32;
            // SAFETY: buffer and length agree; unused outputs may be null.
            let r = unsafe {
                RegEnumValueW(
                    self.0,
                    i,
                    name.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        out
    }

    fn string(&self, name: &str) -> Option<String> {
        let name = wide(name);
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
        let mut size = 0u32;
        let null = std::ptr::null_mut();
        // SAFETY: the first call only asks for the size in bytes.
        let r = unsafe {
            RegGetValueW(
                self.0,
                std::ptr::null(),
                name.as_ptr(),
                flags,
                null,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if r != ERROR_SUCCESS {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        size = (buf.len() * 2) as u32;
        // SAFETY: `size` is the capacity of `buf` in bytes.
        let r = unsafe {
            RegGetValueW(
                self.0,
                std::ptr::null(),
                name.as_ptr(),
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..end]))
    }

    fn number(&self, name: &str) -> Option<u32> {
        let (mut v, mut size) = (0u32, 4u32);
        // SAFETY: a DWORD fits the four bytes provided.
        let r = unsafe {
            RegGetValueW(
                self.0,
                std::ptr::null(),
                wide(name).as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&raw mut v).cast(),
                &mut size,
            )
        };
        (r == ERROR_SUCCESS).then_some(v)
    }
}

pub fn collect(s: &mut State, salt: u64) {
    let hives = [(HKEY_LOCAL_MACHINE, "HKLM"), (HKEY_CURRENT_USER, "HKCU")];
    for (hive, tag) in hives {
        for run in [
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        ] {
            let Some(k) = open(hive, run) else { continue };
            for v in k.value_names() {
                let command = k.string(&v).unwrap_or_default();
                s.put(Area::Startup, format!(r"{v} ({tag})"), command);
            }
        }
        for list in [
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Some(k) = open(hive, list) else { continue };
            for (id, _) in k.subkeys() {
                let Some(app) = open(k.0, &id) else { continue };
                if let Some(name) = app.string("DisplayName") {
                    s.put(Area::Package, name, app.string("DisplayVersion").unwrap_or_default());
                }
            }
        }
        if let Some(k) = open(hive, "Software") {
            walk(s, &k, format!(r"{tag}\Software"), 8);
        }
    }
    if let Some(k) = open(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services") {
        for (name, _) in k.subkeys() {
            let Some(service) = open(k.0, &name) else { continue };
            // Drivers and services alike; those without an image are placeholders.
            let Some(image) = service.string("ImagePath") else { continue };
            if service.number("Start").is_some_and(|v| v <= 2) {
                s.put(Area::EnabledService, name.clone(), "automatic");
            }
            s.put(Area::Service, name, image);
        }
    }
    for (hive, path, scope) in [
        (HKEY_CURRENT_USER, "Environment", "personal"),
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            "system",
        ),
    ] {
        let Some(k) = open(hive, path) else { continue };
        for v in k.value_names() {
            let value = k.string(&v).unwrap_or_default();
            variable(s, scope, &v, &value, salt);
        }
    }
}

/// Follows `left` more levels. Two branches are cut short, or this would take many
/// seconds: `Classes`, with hundreds of thousands of keys, where the direct children
/// are enough to see new file types; and `Microsoft`, mostly Windows itself, where
/// three levels include the keys of its services and applications. What matters in
/// there, such as start-up entries and installed programs, is read separately.
fn walk(s: &mut State, key: &Key, path: String, left: usize) {
    for (name, time) in key.subkeys() {
        let left = match name.to_ascii_lowercase().as_str() {
            "classes" => 1.min(left),
            "microsoft" => 3.min(left),
            _ => left,
        };
        let full = format!(r"{path}\{name}");
        s.put(Area::RegistryKey, full.clone(), time.to_string());
        if left > 0
            && let Some(k) = open(key.0, &name)
        {
            walk(s, &k, full, left - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, compare};
    use std::process::Command;

    /// Against the real registry, with one key of our own that is removed again.
    #[test]
    fn sees_a_new_key_in_reasonable_time() {
        let take = || {
            let mut s = State::default();
            collect(&mut s, 1);
            s
        };
        let start = std::time::Instant::now();
        let before = take();
        let took = start.elapsed();
        assert!(before.items.contains_key(&Area::Service));
        assert!(before.items.contains_key(&Area::PathEntry));
        let name = format!("AfterdiskTest{}", std::process::id());
        let key = format!(r"HKCU\Software\{name}");
        let reg = |args: &[&str]| Command::new("reg").args(args).output().unwrap().status.success();
        assert!(reg(&["add", &key, "/v", "x", "/d", "secret-value", "/f"]));
        let after = take();
        assert!(reg(&["delete", &key, "/f"]));
        let new = compare(&before, &after);
        assert!(new.iter().any(|c| c.kind == Kind::Added && c.name == key), "{new:?}");
        assert!(took.as_secs() < 8, "{} items in {took:?}", before.len());
    }
}
