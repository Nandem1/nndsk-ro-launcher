#!/usr/bin/env bash
# Installs the pinned cargo-audit in the x86_64 Linux machines of GitHub Actions.
#
# It comes compiled from its upstream release: compiling it here took minutes and a cache of its own,
# and the digest fixes the download just as well. To update it, change both values together.
set -euo pipefail

version=0.22.2
sha256=ab28a1bdb54db4d5d8ad5981cf1f959410370b3d28250dbd35f6a44248620e39

name=cargo-audit-x86_64-unknown-linux-gnu-v$version
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl --fail --silent --show-error --location --proto '=https' --retry 3 --output "$work/$name.tgz" \
  "https://github.com/rustsec/rustsec/releases/download/cargo-audit/v$version/$name.tgz"
echo "$sha256  $work/$name.tgz" | sha256sum --check
bin="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$bin"
tar -xzf "$work/$name.tgz" -C "$bin" --strip-components=1 "$name/cargo-audit"
cargo audit --version
