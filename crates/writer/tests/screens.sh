#!/bin/sh
# Saves a picture of every screen into results/, on a virtual display with software rendering.
# Extra libraries can be given with RT_EXTRA_LIBS (for instance libxkbcommon-x11 extracted by hand).
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$root"
target=${CARGO_TARGET_DIR:-$root/target}
out=${1:-$root/results}
cargo build -p rt-writer
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
env -u WAYLAND_DISPLAY XDG_DATA_HOME="$home" LIBGL_ALWAYS_SOFTWARE=1 \
  LD_LIBRARY_PATH="${RT_EXTRA_LIBS:-}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  xvfb-run -a -s "-screen 0 1600x1000x24" "$target/debug/rustytext" --screenshots "$out"
