#!/usr/bin/env bash
# Downloads the pinned 7zz engine for a target triple, verifies it against
# sidecar/7zz.toml and installs it as the Tauri sidecar:
#   src-tauri/binaries/7zz-<target-triple>
# On Linux also as src-tauri/binaries/furozip-7zz-<target-triple>: the packages
# install it in /usr/bin, where `7zz` belongs to the distribution's 7zip package
# (src-tauri/tauri.linux.conf.json).
#
# Usage: scripts/fetch-7zz.sh [target-triple]   (default: rustc host triple)
#        FUROZIP_PIN=1 scripts/fetch-7zz.sh ... (print digests, install nothing)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
lock="$root/sidecar/7zz.toml"
triple="${1:-$(rustc -vV | awk '/^host:/ { print $2 }')}"
dest="$root/src-tauri/binaries/7zz-$triple"
cache="$root/.cache/7zz"

die() { echo "fetch-7zz: $*" >&2; exit 1; }

# Reads `key = "value"` from the [triple] table (or the top level with "").
field() {
  awk -v section="$1" -v key="$2" '
    /^\[/ { current = $0; gsub(/[\[\]]/, "", current); next }
    current == section && $1 == key { sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit }
  ' "$lock"
}

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | awk '{ print $1 }'
  else shasum -a 256 "$1" | awk '{ print $1 }'; fi
}

version="$(field "" version)"
url="$(field "$triple" url)"
[ -n "$url" ] || die "no entry for target '$triple' in sidecar/7zz.toml"
want_archive="$(field "$triple" archive_sha256)"
want_binary="$(field "$triple" binary_sha256)"

# the Linux packages' name for it, next to the one the tests use
linux_copy() {
  case "$triple" in
    *-linux-*) install -m 0755 "$dest" "$root/src-tauri/binaries/furozip-7zz-$triple" ;;
  esac
}

if [ -z "${FUROZIP_PIN:-}" ] && [ -f "$dest" ] && [ "$(sha256 "$dest")" = "$want_binary" ]; then
  linux_copy
  echo "7zz $version for $triple already installed and verified: $dest"
  exit 0
fi

mkdir -p "$cache"
archive="$cache/$(basename "$url")"
if [ ! -f "$archive" ] || [ "$(sha256 "$archive")" != "$want_archive" ]; then
  echo "Downloading $url"
  curl --fail --location --silent --show-error --proto '=https' --tlsv1.2 -o "$archive.part" "$url"
  mv "$archive.part" "$archive"
fi

got_archive="$(sha256 "$archive")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
tar -xf "$archive" -C "$work" 7zz
got_binary="$(sha256 "$work/7zz")"

if [ -n "${FUROZIP_PIN:-}" ]; then
  echo "archive_sha256 = \"$got_archive\""
  echo "binary_sha256 = \"$got_binary\""
  exit 0
fi

[ "$got_archive" = "$want_archive" ] || die "archive digest mismatch: got $got_archive, want $want_archive"
[ "$got_binary" = "$want_binary" ] || die "binary digest mismatch: got $got_binary, want $want_binary"

mkdir -p "$(dirname "$dest")"
install -m 0755 "$work/7zz" "$dest"
linux_copy
echo "Installed 7zz $version for $triple: $dest"
