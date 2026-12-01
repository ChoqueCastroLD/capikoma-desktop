# capikoma-update

Capikoma's own updates, native. The app calls it; its UI reads `state()`.

```rust
// once, at start (desktop builds only: [target.'cfg(not(target_arch = "wasm32"))'.dependencies])
let ctx = cc.egui_ctx.clone();
let updates = capikoma_update::Updater::start(capikoma_update::Config::capikoma(env!("CARGO_PKG_VERSION"), move || ctx.request_repaint()));

match updates.state() {
    State::Ready { version, .. } => { /* "Actualizar a {version}" -> updates.install() */ }
    State::Failed { why } => { /* say why, "Reintentar" -> updates.install() or check_now() */ }
    _ => {}
}
```

- Looks 10 s after start, every 30 min, and on `check_now()` (only that one shows `Checking` and its failure).
- A newer version in `https://r2.capichan.com/capikoma/native/latest.json` (Tauri's static format) is downloaded and its
  minisign signature checked quietly (the key pair of Capikoma Desktop 2.0.x, `signature::PUBLIC_KEY`; the signed
  `version:` must be the announced one). `install()` runs the setup with `/P /UPDATE /R` and ends the process: the
  installer (`native/installer/capikoma.nsi`) moves the running exe aside, installs and starts the new one.
- Channels: `Config::channel` and `set_channel`. On Experimental it also reads `experimental.json` and takes the newer of the
  two (`manifest::pick`); nobody goes back, and `stable_version()` lets the app say it waits for Stable. Releases and the
  rule for the server: `docs/runbooks/canales.md`.
- Before `install()`, the app saves what it must: the process ends right after the installer starts.
- If the app ever puts itself in a Windows job object with `KILL_ON_JOB_CLOSE` (to close Capishot's sessions with it),
  the installer must leave the job first, or Windows kills it with the app (what happens to Desktop 2.0.2's updates).

Tests: `cargo test --features sign`; on Windows code, `cargo xwin test --no-run --target x86_64-pc-windows-msvc` and
the exes under wine. A real release: `CAPIKOMA_SETUP=<setup.exe> CAPIKOMA_VERSION=<v> cargo test --test real_key -- --ignored`.
Releases: `scripts/native-release.sh`.
