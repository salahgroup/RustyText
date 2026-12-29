# Building and testing

Rust 1.96 or later.

```
cargo run --release --bin rustytext     # the application
cargo run --release --bin rustytext-cli -- --help
```

Checks, as run by `.github/workflows/ci.yml`:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check --target wasm32-unknown-unknown --manifest-path crates/writer/Cargo.toml
cargo deny --all-features --config packaging/deny.toml check
```

The comparison tests need Poppler (`pdftotext`, `pdftoppm`) and LibreOffice: point `SOFFICE` at its `soffice`, or have it in the `PATH`. They are skipped without LibreOffice.

```
cargo run --release -p rt-fidelity                  # likeness of the rendering to LibreOffice's
cargo run --release -p rt-fidelity -- --roundtrip   # the same after opening and saving
cargo run --release -p rt-fidelity --bin speed      # time and memory against LibreOffice (Linux)
```

## Packages and web version

| Command | Result | Needs |
|---|---|---|
| `packaging/package.py --formats deb` | Linux package (`appimage` likewise) | cargo-packager, cargo-about |
| `packaging/package.py --formats nsis` | Windows installer | the same, and `llvm-rc` |
| `packaging/package.py --formats dmg` | macOS disk image (on macOS) | cargo-packager, cargo-about |
| `packaging/web.sh` | `target/web`, ready to serve | wasm-bindgen, wasm-opt, cargo-about |
| `packaging/icons/render.sh` | icons from `packaging/icons/src` | resvg |

Tool versions are those of `.github/workflows/release.yml` and `packaging/ci-tools.sh`.
Pushing a tag `v<version>`, equal to the version in `Cargo.toml`, builds and publishes the release.
