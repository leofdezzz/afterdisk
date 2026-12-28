//! Rules that recognise well-known folders.
//!
//! Rules are data (`rules/*.toml`), so contributors can teach Afterdisk about an
//! application without touching the engine. See `docs/RULES.md`.

use crate::{Error, Result};
use afterdisk_scan::{NodeId, Tree, wildcard};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    AppData,
    Build,
    Cache,
    Containers,
    Dependencies,
    Games,
    Logs,
    Media,
    Models,
    Packages,
    Temporary,
    Toolchains,
    Trash,
    VirtualMachines,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub category: Category,
    /// `~/.cache/pip`, `/var/lib/docker`, `**/node_modules`. `*` matches within
    /// one path component.
    pub paths: Vec<String>,
    /// Require one of these entries next to the folder…
    #[serde(default)]
    pub beside: Vec<String>,
    /// …or inside it.
    #[serde(default)]
    pub containing: Vec<String>,
    /// The owner recreates it on demand, so its loss costs time, not data.
    #[serde(default)]
    pub regenerable: bool,
    /// The supported way of shrinking it. Shown, never executed.
    #[serde(default)]
    pub hint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    rule: Vec<Rule>,
}

const BUILTIN: [(&str, &str); 3] = [
    ("development.toml", include_str!("../../../rules/development.toml")),
    ("applications.toml", include_str!("../../../rules/applications.toml")),
    ("system.toml", include_str!("../../../rules/system.toml")),
];

pub fn parse(name: &str, text: &str) -> Result<Vec<Rule>> {
    let file: RuleFile =
        toml::from_str(text).map_err(|e| Error::Invalid(format!("{name}: {e}")))?;
    for r in &file.rule {
        let bad = |why: &str| Err(Error::Invalid(format!("{name}: rule \"{}\": {why}", r.id)));
        if r.paths.is_empty() {
            return bad("needs at least one path");
        }
        for p in &r.paths {
            let anchored = p.starts_with("~/") || p.starts_with("**/") || p.starts_with('/');
            let windows = p.as_bytes().get(1) == Some(&b':');
            if !(anchored || windows) || p.ends_with('/') || p.contains('\\') {
                return bad(&format!(
                    "path \"{p}\" must start with ~/, **/, / or a drive, use / and not end in /"
                ));
            }
            if p.rsplit('/').next().is_some_and(|c| c.bytes().all(|b| b == b'*')) {
                return bad(&format!("path \"{p}\" must end in a name"));
            }
        }
    }
    Ok(file.rule)
}

struct Pattern {
    rule: usize,
    /// Path components, last first.
    parts: Vec<Vec<u8>>,
    anchored: bool,
}

/// Rules compiled for one location.
pub struct Matcher {
    rules: Vec<Rule>,
    /// Patterns whose last component is literal, by that component.
    literal: HashMap<Vec<u8>, Vec<Pattern>>,
    globs: Vec<Pattern>,
    /// Components of the location's own path, last first.
    base: Vec<Vec<u8>>,
}

fn components(p: &str) -> Vec<Vec<u8>> {
    p.split(['/', '\\']).filter(|c| !c.is_empty()).map(|c| c.as_bytes().to_vec()).rev().collect()
}

impl Matcher {
    pub fn new(rules: Vec<Rule>, location: &str, home: Option<&str>) -> Self {
        let mut m =
            Self { literal: HashMap::new(), globs: Vec::new(), base: components(location), rules };
        for (i, r) in m.rules.iter().enumerate() {
            for p in &r.paths {
                let (parts, anchored) = if let Some(rest) = p.strip_prefix("**/") {
                    (components(rest), false)
                } else if let Some(rest) = p.strip_prefix("~/") {
                    let Some(home) = home else { continue };
                    let mut parts = components(rest);
                    parts.extend(components(home));
                    (parts, true)
                } else {
                    (components(p), true)
                };
                let pat = Pattern { rule: i, parts, anchored };
                match pat.parts.first() {
                    Some(last) if !last.contains(&b'*') => {
                        m.literal.entry(last.clone()).or_default().push(pat);
                    }
                    Some(_) => m.globs.push(pat),
                    None => {}
                }
            }
        }
        m
    }

    /// Built-in rules plus `*.toml` in `dir`. A broken community file is reported,
    /// not fatal.
    pub fn load(dir: Option<&Path>, location: &str, home: Option<&str>) -> (Self, Vec<String>) {
        let mut rules = Vec::new();
        let mut problems = Vec::new();
        let mut files: Vec<_> = dir
            .and_then(|d| std::fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect();
        files.sort();
        // User rules come first and therefore win.
        for f in files {
            let name = f.display().to_string();
            match std::fs::read_to_string(&f).map_err(Error::from).and_then(|t| parse(&name, &t)) {
                Ok(r) => rules.extend(r),
                Err(e) => problems.push(e.to_string()),
            }
        }
        for (name, text) in BUILTIN {
            rules.extend(parse(name, text).expect("built-in rules are tested"));
        }
        (Self::new(rules, location, home), problems)
    }

    pub fn builtin() -> Self {
        Self::load(None, "/", None).0
    }

    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    pub fn identify(&self, tree: &Tree, id: NodeId) -> Option<&Rule> {
        if id == Tree::ROOT || !tree.node(id).is_dir() {
            return None;
        }
        self.literal
            .get(tree.name_bytes(id))
            .into_iter()
            .flatten()
            .chain(&self.globs)
            .find(|p| self.path_matches(p, tree, id) && self.context_matches(p, tree, id))
            .map(|p| &self.rules[p.rule])
    }

    fn path_matches(&self, p: &Pattern, tree: &Tree, id: NodeId) -> bool {
        let mut cur = Some(id);
        let mut base = self.base.iter();
        let mut next = || match cur {
            Some(i) if i != Tree::ROOT => {
                cur = Some(tree.node(i).parent);
                Some(tree.name_bytes(i))
            }
            _ => {
                cur = None;
                base.next().map(Vec::as_slice)
            }
        };
        let equal = |pat: &[u8], name: &[u8]| {
            if cfg!(windows) {
                wildcard(&pat.to_ascii_lowercase(), &name.to_ascii_lowercase())
            } else {
                wildcard(pat, name)
            }
        };
        p.parts.iter().all(|part| next().is_some_and(|name| equal(part, name)))
            && (!p.anchored || next().is_none())
    }

    fn context_matches(&self, p: &Pattern, tree: &Tree, id: NodeId) -> bool {
        let r = &self.rules[p.rule];
        let any = |dir: NodeId, names: &[String]| {
            names.iter().any(|n| {
                if n.contains('*') {
                    tree.children(dir).any(|c| wildcard(n.as_bytes(), tree.name_bytes(c)))
                } else {
                    tree.child(dir, n.as_bytes()).is_some()
                }
            })
        };
        (r.beside.is_empty() || any(tree.node(id).parent, &r.beside))
            && (r.containing.is_empty() || any(id, &r.containing))
    }

    /// Every recognised folder, outermost only.
    pub fn find_all<'m>(&'m self, tree: &Tree) -> Vec<(NodeId, &'m Rule)> {
        let mut out = Vec::new();
        let mut stack = vec![Tree::ROOT];
        while let Some(id) = stack.pop() {
            if let Some(rule) = self.identify(tree, id) {
                out.push((id, rule));
            } else {
                stack.extend(tree.children(id).filter(|&c| tree.node(c).is_dir()));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use afterdisk_scan::TreeBuilder;

    #[test]
    fn builtin_rules_parse_and_ids_are_unique() {
        let m = Matcher::builtin();
        let ids: std::collections::HashSet<_> = m.rules().iter().map(|r| &r.id).collect();
        assert_eq!(ids.len(), m.rules().len());
        assert!(m.rules().len() > 40);
    }

    #[test]
    fn anchored_floating_and_contextual_matches() {
        let mut b = TreeBuilder::new();
        b.file("ana/.cache/pip/x", 1, 1)
            .file("ana/web/package.json", 1, 1)
            .file("ana/web/node_modules/a/node_modules/b", 1, 1)
            .file("ana/art/target/painting.png", 1, 1)
            .file("ana/tool/Cargo.toml", 1, 1)
            .file("ana/tool/target/debug/x", 1, 1);
        let t = b.build();
        let (m, _) = Matcher::load(None, "/home", Some("/home/ana"));
        let mut found: Vec<_> =
            m.find_all(&t).into_iter().map(|(id, r)| (t.rel_path(id), r.id.clone())).collect();
        found.sort();
        let expect = [
            ("ana/.cache/pip", "pip-cache"),
            ("ana/tool/target", "cargo-target"),
            ("ana/web/node_modules", "node-modules"),
        ];
        assert_eq!(found, expect.map(|(a, b)| (a.to_owned(), b.to_owned())));
    }

    #[test]
    fn helpful_errors() {
        let e = parse("x.toml", "[[rule]]\nid='a'\nname='A'\ncategory='cache'\npaths=['cache']");
        assert!(e.unwrap_err().to_string().contains("must start with"));
        assert!(parse("x.toml", "[[rule]]\nid='a'\ntypo=1").is_err());
    }
}
