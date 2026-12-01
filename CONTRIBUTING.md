# Contributing to Capikoma Desktop

Thanks for helping. A few things make a change easy to take:

- **One change per pull request**, with what it fixes or adds and how you checked it.
- **Tests**: add or update a unit test next to the code you change, and run `cargo test --workspace` and
  `cargo clippy --workspace --all-targets -- -D warnings` from `native/` before you push.
- **Formatting**: `cargo fmt` (the settings are in `native/rustfmt.toml`).
- **Interface words are in Spanish**, written for the person using the app: plain sentences, no internal names, no error
  codes. Code, comments and commit messages are in English.
- **No secrets or personal data** in code, tests or screenshots: no keys, tokens, real accounts, paths of your machine,
  or pages of published works.

To report a security problem, open an issue that says only that you found one. A maintainer will contact you. Please
don't post the details in public.
