#!/bin/sh
# Usage: scripts/build-icons.sh
#
# Rebuilds the app icons in app/src-tauri/icons from the SVGs there. `tauri icon` takes one
# source, so the pieces are made apart and put together here: sizes up to 32 px come from the
# pixel-aligned icon-small-*.svg, macOS takes icon-macos.svg, the rest icon.svg.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
icons="$root/app/src-tauri/icons"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

icon() { pnpm --dir "$root/app" exec tauri icon "$icons/$1" -o "$tmp/$2" ${3:+-p "$3"} >/dev/null 2>&1; }
icon icon.svg main
icon icon.svg big 48,64,256
icon icon-small-16.svg s16 16
icon icon-small-24.svg s24 24
icon icon-small-32.svg s32 32
icon icon-macos.svg macos

cp "$tmp/main/128x128.png" "$tmp/main/icon.png" "$icons/"
# Named for its size: a "@2x" file goes to a hicolor folder no icon theme reads.
cp "$tmp/main/128x128@2x.png" "$icons/256x256.png"
cp "$tmp/s32/32x32.png" "$icons/32x32.png"
cp "$tmp/macos/icon.icns" "$icons/icon.icns"

# An .ico may hold PNG images as they are, so nothing is encoded again. Then read it back.
python3 - "$icons/icon.ico" "$tmp/s16/16x16.png" "$tmp/s24/24x24.png" "$tmp/s32/32x32.png" \
  "$tmp/big/48x48.png" "$tmp/big/64x64.png" "$tmp/big/256x256.png" <<'PY'
import re, struct, sys
out, *paths = sys.argv[1:]
images = [open(path, "rb").read() for path in paths]
sizes = [int(re.search(r"(\d+)x\d+\.png$", path).group(1)) for path in paths]
offset = 6 + 16 * len(images)
head = struct.pack("<HHH", 0, 1, len(images))
for size, data in zip(sizes, images):
    side = 0 if size >= 256 else size
    head += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(data), offset)
    offset += len(data)
with open(out, "wb") as file:
    file.write(head + b"".join(images))

data = open(out, "rb").read()
_, kind, count = struct.unpack_from("<HHH", data)
found = []
for index in range(count):
    side, _, _, _, _, _, length, at = struct.unpack_from("<BBBBHHII", data, 6 + 16 * index)
    assert data[at : at + 8] == b"\x89PNG\r\n\x1a\n" and at + length <= len(data)
    found.append(side or 256)
assert kind == 1 and found == sizes, (kind, found)
print(f"icon.ico: {count} images, {found}")
PY
