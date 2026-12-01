//! The app's version, alone in its module (its own piece of the build: a new version recompiles only this).

/// The app's version: native/app/VERSION (read as a source file: a new version recompiles only what uses it; a
/// version in Cargo.toml or in an environment variable recompiled the whole app, a minute).
/// (A function never inlined, not a const: a const's value is copied into every user, and a new version recompiled
/// all of them.)
#[inline(never)]
pub fn version() -> &'static str {
    const V: &str = trim_end(include_str!("../VERSION"));
    std::hint::black_box(V)
}

/// `s` without the line break (and spaces) at its end.
const fn trim_end(s: &str) -> &str {
    let b = s.as_bytes();
    let mut n = b.len();
    while n > 0 && matches!(b[n - 1], b'\n' | b'\r' | b' ') {
        n -= 1;
    }
    match std::str::from_utf8(b.split_at(n).0) {
        Ok(v) => v,
        Err(_) => panic!("native/app/VERSION is not text"),
    }
}
