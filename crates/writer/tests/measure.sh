#!/bin/sh
# Measures the release build in a real window on a virtual display (software OpenGL).
# Extra libraries can be given with RT_EXTRA_LIBS.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
target=${CARGO_TARGET_DIR:-$root/target}
cargo build --release -p rt-writer
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
env -u WAYLAND_DISPLAY XDG_DATA_HOME="$home" LIBGL_ALWAYS_SOFTWARE=1 \
  LD_LIBRARY_PATH="${RT_EXTRA_LIBS:-}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  xvfb-run -a -s "-screen 0 1600x1000x24" "$target/release/rustytext" --measure
