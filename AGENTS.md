# AGENTS.md

Guidance for AI coding agents working in **Blitz** (`h3ma209/Blitz`), a local-first API client built with Rust + Dioxus 0.7.10.

## Commands

- **Check/install OS deps**:
  - macOS / Linux: `./scripts/check-deps.sh --build` or `make check-deps` (`--install` / `make install-deps` to auto-install)
  - Windows: `powershell -File scripts/check-deps.ps1 -Mode build` (`-Install` to auto-install)
- **Lint & test** (run after every code change):
  - `cargo clippy --locked -- -D warnings`
  - `cargo test --locked`
- **Dev run / build**:
  - `make run` (`cargo run`)
  - `make release` (`cargo run --release`)
  - `make install` (builds release and installs desktop bundle/binary)
- **3-OS release build** (macOS native + Linux Docker + Windows `cargo-xwin`):
  - `./scripts/release-local.sh --build-only`

## Architecture

- `src/main.rs` — Desktop app entrypoint (`dioxus::launch`), CLI headless mode, MCP stdio server mode.
- `src/core/` — Pure domain logic: requests (`request.rs`), collections, environments, variables (`variables.rs`), OAuth2 (`oauth.rs`), vault (`vault.rs`), Postman/OpenAPI/cURL/HAR import-export (`impex.rs`, `import_formats.rs`), codegen (`codegen.rs`), JS sandbox (`sandbox.rs`, `scripts.rs`), mock server, MCP server/setup, release notes (`whats_new.rs`).
- `src/runtime/` — Request execution pipeline (`pipeline.rs`), collection runner (`runner.rs`), body decoding, protocol actions.
- `src/secrets/` — OS Keychain (`keychain.rs`, `macos` only via `keyring` crate) + fallback abstraction (`mod.rs`).
- `src/storage/` — Local JSON persistence (`json_store.rs`).
- `src/ui/` — Dioxus components: workbench (`src/ui/workbench/`), request builder, response viewer, variable hover/mirror overlay (`var_hover.rs`), sidebar, modals, settings.
- `assets/styles.css` — Single stylesheet baked into the binary; rebuild/reinstall required after edits.
- `patches/libxdo/` — Runtime `dlopen` shim for `libxdo` (`[patch.crates-io]` in `Cargo.toml`) so Linux binaries never link `DT_NEEDED libxdo` at build time.
- `scripts/` & `install.sh` / `install.ps1` — Cross-OS installers and preflight dependency checkers.

## Critical Invariants

1. **Cross-OS compilation**: `keyring` (`apple-native`) is `cfg(target_os = "macos")` only in `Cargo.toml`. Never call `OsKeychainSecrets` directly in shared UI/core code; use `crate::secrets::os_keychain_available()` or gated helpers.
2. **Linux `libxdo` shim**: Do NOT remove `[patch.crates-io] libxdo` or add `libxdo-dev` back to CI/scripts. `.github/workflows/build.yml` and `scripts/release-local.sh` fail if `readelf -d` finds `DT_NEEDED` for `libxdo`.
3. **URL query params & fragments**: `RequestBuilder` syncs URL query strings into `draft.params`; `pipeline::build_url` must deduplicate synced params and `request.rs` helpers must preserve `#fragment`.
4. **Variable highlight overlay**: `.var-highlight-mirror` and `.var-highlight-input` in `assets/styles.css` must keep identical font metrics, padding, border, line-height, and disabled ligatures/kerning (`var_hover.rs` unit test enforces CSS pairing).
5. **Release checklist**: When bumping version, update `Cargo.toml`, `Cargo.lock`, `src/core/whats_new.rs` (`RELEASE_NOTES`), and `packaging/homebrew/blitz.rb` (version + DMG SHA256).
