#!/bin/sh
# Builds the web version into a folder ready to serve: packaging/web.sh [folder], target/web by default.
# Needs wasm-bindgen (same version as in Cargo.lock) and wasm-opt, in the PATH or named by
# WASM_BINDGEN and WASM_OPT. Serve over HTTP, for example: python3 -m http.server -d target/web 8080
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
target=${CARGO_TARGET_DIR:-$root/target}
out=${1:-$target/web}

# Read from the crate, so that renaming it or its program does not break this script.
package=$(sed -n 's/^name = "\(.*\)"/\1/p' crates/writer/Cargo.toml | sed -n 1p)
program=$(sed -n '/^\[\[bin\]\]/,/^path/s/^name = "\(.*\)"/\1/p' crates/writer/Cargo.toml)
canvas=$(sed -n 's/.*get_element_by_id("\([^"]*\)").*/\1/p' crates/writer/src/main.rs)

# Size first: the whole program is downloaded before anything shows.
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_PANIC=abort \
  cargo build --locked --release --target wasm32-unknown-unknown -p "$package"
mkdir -p "$out"
"${WASM_BINDGEN:-wasm-bindgen}" --target web --no-typescript --out-dir "$out" \
  --out-name rustytext "$target/wasm32-unknown-unknown/release/$program.wasm"
"${WASM_OPT:-wasm-opt}" -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
  --enable-mutable-globals --enable-reference-types --enable-multivalue \
  -o "$out/rustytext_bg.wasm" "$out/rustytext_bg.wasm"

web=crates/writer/web
bytes=$(wc -c < "$out/rustytext_bg.wasm" | tr -d ' ')
sed -e "s/WASM_BYTES/$bytes/" -e "s/CANVAS_ID/$canvas/" "$web/index.html" > "$out/index.html"
cp "$web/loading.css" "$web/loading.js" "$web/manifest.webmanifest" "$out/"
cp packaging/icons/src/rustytext.svg "$out/icon.svg"
cp packaging/icons/png/rustytext/256.png "$out/icon-256.png"
cp packaging/icons/png/rustytext/512.png "$out/icon-512.png"
cp LICENSE "$out/LICENSE"
python3 packaging/licenses.py "$out/THIRD-PARTY-LICENSES.txt"
rm -f "$out/rust-licenses.txt"

# Compressed copies for servers that can send them as they are.
for file in rustytext_bg.wasm rustytext.js; do
  gzip -9 -c "$out/$file" > "$out/$file.gz"
  if command -v brotli > /dev/null; then brotli -f -q 11 "$out/$file"; fi
done
echo "Web build ready in $out"
wc -c "$out"/rustytext*
