# Building

You need Rust (stable), Node.js 22 or later and pnpm 12.

**Debian/Ubuntu**

```sh
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev \
  libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

**Arch**: `sudo pacman -S --needed webkit2gtk-4.1 base-devel`

**Windows**: Visual Studio Build Tools with the C++ workload; WebView2 ships with Windows 11.

**macOS**: `xcode-select --install`

```sh
cargo build --release -p afterdisk-cli      # target/release/afterdisk

cd apps/desktop
pnpm install --frozen-lockfile
pnpm tauri build                            # target/release/bundle/
pnpm tauri dev                              # development
```

## Tests

```sh
cargo test                                  # engine, service, CLI end to end
cd apps/desktop
pnpm test                                   # treemap layout
pnpm e2e                                    # interface + real engine, in Chrome
```

`pnpm e2e` starts everything it needs and uses a temporary history. Set
`SHOTS=/some/folder` to keep screenshots.

Set `AFTERDISK_DATA=/some/folder` to run any Afterdisk binary against a separate
history while developing.
