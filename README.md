# Capikoma Desktop

Capikoma is a studio for manga scanlation. A team cleans, translates and letters pages together, in real time, with
AI tools where they help and a person in charge of every step. This repository holds **the desktop app** and the
**GPU worker** that runs inside it. Both are written in Rust.

The app is a client. Works, pages, accounts and the AI services live on a Capikoma server (by default
`https://capichan.com/capikoma`). The server is not part of this repository.

> The app's interface is in Spanish: it is made for Spanish-speaking scanlation teams. Code, comments and documentation
> are in English.

## What the app does

Each page goes through a few steps. Every step can be checked, corrected and approved by a person:

- **Base**: the raw page, upscaled with AI when the team wants a bigger one.
- **Cleaning (Limpieza)**: the original lettering is removed. You can use Manga LaMa inpainting, an AI brush, content-aware
  fill, generative fill on a selection of any shape, or a whole-page redraw by an image model. Manual tools are there too:
  brush, eraser, clone stamp, restore and selections.
- **Texts (Textos)**: the translation is lettered in per-language layers. A script ("guion") holds the page's entries,
  tagged by role (dialogue, shout, narration, thought…), and each tag carries its own font and style. The text tools
  cover fonts (including a deterministic font finder), outlines, gradients, shadows, perspective, shapes and word-level
  bold and italic.
- **Raw script (Guion RAW)**: the raw's own text is read on your PC with a small local OCR (Japanese and Latin
  scripts). No paid AI is involved.
- **Review (Revisión)**: approve pages, leave comments and track what is pending.

Around the pages:

- **Real-time collaboration**: several people and agents can work on the same page at once. Changes travel as
  layer-level operations, so the page never reloads.
- **Following agents**: outside AI agents (Claude, GPT, DeepSeek…) can work through Capikoma's agent API. The app lists
  them, shows every call they make and can follow one live: it opens their page, their step and the zone they work on.
- **Jobs (Trabajos)**: upscales, cleanings, exports and translations run in the background, with their progress and
  their errors in one place.
- **Export**: chapters as PNG, WebP, JPEG or PSD, page by page or in a ZIP.
- **Updates**: signed with minisign, on two channels (Estable and Experimental). The app updates itself.

The canvas, the layers and the PSD engine come from [Capishot](https://github.com/ChoqueCastroLD/capishot), an image
editor engine in Rust. The UI is [egui](https://github.com/emilk/egui) on wgpu.

## The GPU worker

A PC with a GPU can lend it to its team. The worker in `worker/core` asks the server for tasks over HTTPS (nothing on the
PC listens on a port) and runs them with Capishot's command line:

- **Upscales**: MangaJaNai (grayscale) and IllustrationJaNai (colour), on DirectML on Windows, else on wgpu, else on the
  CPU. Results go up in parts, beside the next page's upscale.
- **Manga LaMa**: cleaning the fragments that wait for it.

The person chooses whose work the PC takes (nobody, their scans, everyone) and can pause it or run it only while the PC
is idle. The worker always gives way to the person's own AI tools in the editor.

## Repository layout

| Path | What it is |
| --- | --- |
| `native/app` | The app (`capikoma-app`): UI, editor, state, the server's API client. Also builds to wasm32 for the browser. |
| `native/update` | Self-updates: manifests, channels, minisign signatures, the installer handoff. |
| `native/ocr` | The local OCR behind Guion RAW: text layout into balloons and lines, a small CTC reader on ONNX Runtime. |
| `native/installer` | The Windows installer (NSIS). |
| `native/CHANGELOG.md` | What's new in each version, as the app shows it (in Spanish). |
| `worker/core` | The GPU worker, shared by the app and the headless build. |
| `worker/headless` | The worker without the app (`capikoma-cpu-worker`): a server can run it on its own processor for Manga LaMa while no PC with a GPU is connected. |

## Building

You need Rust 1.99 or newer (edition 2024). From `native/`:

| Target | Command |
| --- | --- |
| Linux (development) | `cargo run -p capikoma-app -- --url <server>` |
| Windows (from Linux) | `cargo xwin build --release -p capikoma-app --target x86_64-pc-windows-msvc` |
| Windows (on Windows) | `cargo build --release -p capikoma-app` |
| Browser | `cd app && trunk build --release --public-url /capikoma/app/` |

The app talks to `https://capichan.com/capikoma` unless `--url <server>` or the `CAPIKOMA_URL` variable says
otherwise. It keeps one session per server in the user's config folder (`Capikoma/sessions/`; `CAPIKOMA_CONFIG_DIR`
overrides it).

On Windows the worker uses ONNX Runtime with DirectML. The installer ships its DLLs; a development build fetches them
once from Microsoft's NuGet packages. The AI models (Manga LaMa, the upscalers, the OCR) are downloaded on first use and
checked against their SHA-256.

The headless worker, from `worker/`: `cargo build --release -p capikoma-cpu-worker`.

## Testing

From `native/`:

```sh
cargo test --workspace          # unit tests: state, API types, editor logic, the updater, the OCR layout
cargo clippy --workspace --all-targets -- -D warnings
```

Some tests are `#[ignore]`d because they need a GPU adapter or real model files. Their doc comments say what each one
needs. The full screen-test suite runs against a Capikoma server and is not part of this repository.

## Privacy

The app sends usage data so the team can see what is slow or failing: when the app opened, the PC's hardware, how long
tools take, and errors by category. It never sends page contents, texts, file paths, names or addresses. Events are
built from the app's own fixed words, and a crash's message is scrubbed first. Preferences › Datos de uso turns it off at
once.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this
work, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

Capishot is dual licensed MIT or Apache 2.0 by its authors. The AI models the app downloads keep their own licences.
