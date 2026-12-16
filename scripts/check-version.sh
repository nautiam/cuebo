#!/usr/bin/env bash
# Usage: scripts/check-version.sh <tag> [--notes <file>]
#
# Checks that the tag without its leading "v" equals the version in app/package.json,
# app/src-tauri/tauri.conf.json and every crate of the Cargo workspace. With --notes,
# also writes that version's section of CHANGELOG.md to <file>, and fails when there
# is none.
set -euo pipefail

usage() {
  echo "usage: $0 <tag> [--notes <file>]" >&2
  exit 2
}

[ $# -ge 1 ] || usage
tag=$1
shift
notes=""
while [ $# -gt 0 ]; do
  case $1 in
    --notes)
      [ $# -ge 2 ] || usage
      notes=$2
      shift 2
      ;;
    *) usage ;;
  esac
done

case $tag in
  v[0-9]*.[0-9]*.[0-9]*) version=${tag#v} ;;
  *)
    echo "error: tag '$tag' is not of the form v<major>.<minor>.<patch>" >&2
    exit 1
    ;;
esac

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

json_version() {
  sed -n 's/^  "version": *"\([^"]*\)".*/\1/p' "$1" | head -n 1
}

# Prints the value of `key = "..."` inside the [section] table of a TOML file.
toml_value() {
  awk -v section="[$2]" -v key="$3" '
    /^\[/ { inside = ($0 == section); next }
    inside && $1 == key && $2 == "=" {
      if (match($0, /"[^"]*"/)) { print substr($0, RSTART + 1, RLENGTH - 2); exit }
    }
  ' "$1"
}

crate_version() {
  local value
  value=$(toml_value "$1" package version)
  if [ -z "$value" ] && grep -Eq '^version(\.workspace *= *true| *= *\{ *workspace *= *true *\})' "$1"; then
    value=$(toml_value Cargo.toml workspace.package version)
  fi
  echo "$value"
}

workspace_manifests() {
  local members member
  members=$(awk '
    /^\[workspace\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && /^members/ { line = $0; while (line !~ /\]/ && (getline more) > 0) line = line more; print line; exit }
  ' Cargo.toml | sed 's/^members *= *\[//; s/\].*//; s/[",]/ /g')
  for member in $members; do
    # Members may be globs such as crates/*; expansion is intended here.
    for dir in $member; do
      [ -f "$dir/Cargo.toml" ] && echo "$dir/Cargo.toml"
    done
  done
}

mismatches=0
checked=0
check() {
  local file=$1 found=$2
  checked=$((checked + 1))
  if [ "$found" != "$version" ]; then
    echo "mismatch: $file has version '${found:-<none>}', the tag says '$version'" >&2
    mismatches=$((mismatches + 1))
  fi
}

check app/package.json "$(json_version app/package.json)"
check app/src-tauri/tauri.conf.json "$(json_version app/src-tauri/tauri.conf.json)"
manifests=$(workspace_manifests)
if [ -z "$manifests" ]; then
  echo "error: no crate found in the Cargo workspace" >&2
  exit 1
fi
for manifest in $manifests; do
  check "$manifest" "$(crate_version "$manifest")"
done

if [ "$mismatches" -gt 0 ]; then
  echo "error: $mismatches of $checked files do not match tag $tag" >&2
  exit 1
fi
echo "ok: $checked files are at version $version"

if [ -n "$notes" ]; then
  awk -v heading="## [$version]" '
    index($0, heading) == 1 { inside = 1; next }
    inside && (/^## / || /^\[[^]]+\]: /) { exit }
    inside { print }
  ' CHANGELOG.md | sed -e '/./,$!d' >"$notes"
  if ! grep -q '[^[:space:]]' "$notes"; then
    echo "error: CHANGELOG.md has no section '## [$version]', or it is empty" >&2
    exit 1
  fi
  echo "ok: release notes for $version written to $notes"
fi
