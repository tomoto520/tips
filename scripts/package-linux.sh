#!/usr/bin/env bash
# Package a Linux release tarball (and .deb when cargo-deb is installed).
#
# Usage: scripts/package-linux.sh
# Env:   SKIP_BUILD=1 to reuse an existing target/release/tips-app.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -f "$HOME/.cargo/env" ]]; then
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64) DEB_ARCH="amd64" ;;
  aarch64 | arm64) DEB_ARCH="arm64" ;;
  *) DEB_ARCH="$ARCH" ;;
esac

if [[ "${SKIP_BUILD:-0}" != "1" ]]; then
  cargo build --release -p tips-app
fi

mkdir -p dist
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/tips-linux-x86_64"
install -m 755 target/release/tips-app "$STAGE/tips-linux-x86_64/tips-app"
install -m 644 README.md "$STAGE/tips-linux-x86_64/README.md"
install -m 644 assets/tips.desktop "$STAGE/tips-linux-x86_64/tips.desktop"
install -m 644 assets/icons/tips.png assets/icons/tips.svg "$STAGE/tips-linux-x86_64/"

tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
  -czf "dist/tips-linux-${ARCH}.tar.gz" -C "$STAGE" "tips-linux-${ARCH}"

if command -v cargo-deb >/dev/null 2>&1; then
  cargo deb -p tips-app --no-build --output "dist/tips-app_${VERSION}_${DEB_ARCH}.deb"
else
  echo "cargo-deb not found; skipped .deb (install with: cargo install cargo-deb --locked)" >&2
fi
