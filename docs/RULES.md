# Writing rules

Rules teach Afterdisk to recognise folders: "this is Docker", "this can be recreated".
They are plain data. No Rust required.

```toml
[[rule]]
id = "cargo-target"              # unique, kebab-case
name = "Cargo build output"      # what people read
category = "build"
paths = ["**/target"]
beside = ["Cargo.toml"]          # optional: must sit next to the folder
regenerable = true               # optional: its owner recreates it on demand
hint = "cargo clean"             # optional: shown, never executed
```

**paths** start with `~/` (home), `**/` (anywhere), `/` or a drive such as `C:/`.
Always use `/`. `*` matches within one name. The last part must contain a real name.

**beside** and **containing** list entries of which at least one must exist next to or
inside the folder. Use them for generic names: a folder called `build` is
only Gradle's if `build.gradle` is there.

**regenerable** is a promise that deleting the folder loses time, not data. If in
doubt, leave it out.

**category** is one of `app-data`, `build`, `cache`, `containers`, `dependencies`,
`games`, `logs`, `media`, `models`, `packages`, `temporary`, `toolchains`, `trash`,
`virtual-machines`.

## Try it

Put a file in the `rules` folder next to your history (`~/.local/share/afterdisk/rules`
on Linux, `%LOCALAPPDATA%\Afterdisk\rules` on Windows). Your rules take precedence.

```sh
afterdisk rules my-rules.toml    # validate a file
afterdisk rules                  # list everything that is active
```

To share it, add the rule to a file in [`rules/`](../rules) and open a pull request.
Say where the path is documented or how you confirmed it.
