#!/bin/sh
# Installs prebuilt tools for the Linux x86-64 runners, each checked against its digest.
# Usage: packaging/ci-tools.sh deny|about|bindgen|binaryen|libreoffice...
set -eu
tools=${RUNNER_TEMP:?}/tools
mkdir -p "$tools/bin"

fetch() { # name url sha256
  mkdir -p "$tools/$1"
  curl -sSfL --retry 3 -o "$tools/$1.tar.gz" "$2"
  echo "$3  $tools/$1.tar.gz" | sha256sum -c --quiet
  tar -xzf "$tools/$1.tar.gz" -C "$tools/$1" --strip-components=1
  rm "$tools/$1.tar.gz"
}

github=https://github.com
for tool in "$@"; do
  case $tool in
    deny)
      fetch deny $github/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz \
        f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
      ln -s "$tools/deny/cargo-deny" "$tools/bin/" ;;
    about)
      fetch about $github/EmbarkStudios/cargo-about/releases/download/0.9.3/cargo-about-0.9.3-x86_64-unknown-linux-musl.tar.gz \
        3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4
      ln -s "$tools/about/cargo-about" "$tools/bin/" ;;
    bindgen) # Same version as wasm-bindgen in Cargo.lock.
      fetch bindgen $github/wasm-bindgen/wasm-bindgen/releases/download/0.2.131/wasm-bindgen-0.2.131-x86_64-unknown-linux-musl.tar.gz \
        98086fb6ceb07d67906c476c7d1ea86fa1a0c6b8ccf5d1023acdaf7088fec862
      ln -s "$tools/bindgen/wasm-bindgen" "$tools/bin/" ;;
    binaryen)
      fetch binaryen $github/WebAssembly/binaryen/releases/download/version_134.a/binaryen-version_134.a-x86_64-linux.tar.gz \
        1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd
      ln -s "$tools/binaryen/bin/wasm-opt" "$tools/bin/" ;;
    libreoffice) # The version the comparison tests were written against.
      fetch libreoffice https://downloadarchive.documentfoundation.org/libreoffice/old/26.8.4.1/deb/x86_64/LibreOffice_26.8.4.1_Linux_x86-64_deb.tar.gz \
        85f94dd96f82406b84270e3818666ef3a906a5963105fcf4c8e7724d3e6bff75
      reference=$tools/office
      for package in "$tools"/libreoffice/DEBS/*.deb; do dpkg-deb -x "$package" "$reference"; done
      echo "SOFFICE=$reference/opt/libreoffice26.8/program/soffice" >> "$GITHUB_ENV" ;;
    *)
      echo "unknown tool: $tool" >&2
      exit 1 ;;
  esac
done
echo "$tools/bin" >> "$GITHUB_PATH"
