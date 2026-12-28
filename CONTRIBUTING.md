# Contributing

Thank you for considering it. The easiest useful contribution is a
[rule](docs/RULES.md) for an application you know well.

1. Build and test: [docs/BUILDING.md](docs/BUILDING.md).
2. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) before changing the engine.
3. For anything larger than a fix, open an issue first so nobody wastes work.
4. Before a pull request: `cargo fmt --all`, `cargo clippy --all-targets`,
   `cargo test`, and `pnpm build && pnpm test` in `apps/desktop`.

What we hold on to:

- **Read-only.** Nothing may modify, move or delete the files being analysed.
- **Local.** No network requests, telemetry or accounts.
- **No contents.** Names, sizes and dates only.
- **Honest numbers.** If something is unknown, the interface says so.
- **Colour means change.** New interface elements stay neutral.
- Code and documentation in English. Interface text goes in `apps/desktop/src/i18n.ts`;
  the compiler rejects a language with missing entries.

Contributions are licensed under MPL-2.0, like the project.
