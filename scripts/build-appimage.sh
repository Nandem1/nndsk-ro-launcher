#!/usr/bin/env bash
# Builds the unsigned AppImage for this machine's architecture:
# target/release/bundle/appimage/RO-Launcher_<version>_<amd64|aarch64>.AppImage
#
# Every downloaded tool is pinned by version and SHA-256; none is taken from a moving release.
# linuxdeploy copies only the libraries a desktop may lack, and only the ones listed below may enter.
# Graphics drivers, Vulkan, Wayland, X11 and fontconfig stay out on purpose: they must be the ones of
# the player's system.
set -euo pipefail

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
target=$(realpath -m "${CARGO_TARGET_DIR:-$repo/target}")
export CARGO_TARGET_DIR=$target
tools=$target/appimage-tools/$(uname -m)

# Adding one means checking that an old copy cannot clash with the player's graphics stack.
allowed_libraries="
libXau.so.6 libXdmcp.so.6 libbrotlicommon.so.1 libbrotlidec.so.1 libbsd.so.0 libbz2.so.1.0
liblzma.so.5 libmd.so.0 libpng16.so.16 libxcb-xkb.so.1 libxkbcommon-x11.so.0 libxkbcommon.so.0
"
# The oldest system it opens on is the one it was built on. Raising this drops players.
newest_glibc=2.39

linuxdeploy_release=1-alpha-20251107-1
runtime_release=20251108
case "$(uname -m)" in
  x86_64)
    label=amd64
    linuxdeploy_sha=c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    ;;
  aarch64)
    label=aarch64
    linuxdeploy_sha=620095110d693282b8ebeb244a95b5e911cf8f65f76c88b4b47d16ae6346fcff
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
    ;;
  *)
    echo "build-appimage: unsupported architecture $(uname -m)" >&2
    exit 1
    ;;
esac

# fetch <url> <sha256> <file>: the file only gets its final name once its digest matches.
fetch() {
  if [[ -f $3 ]] && echo "$2  $3" | sha256sum --check --status; then
    return
  fi
  local part
  part=$(mktemp "$3.XXXXXX")
  curl --fail --silent --show-error --location --proto '=https' --retry 3 --output "$part" "$1"
  echo "$2  $part" | sha256sum --check --status || {
    rm -f "$part"
    echo "build-appimage: unexpected digest for $1" >&2
    exit 1
  }
  mv "$part" "$3"
}

for program in curl mksquashfs objdump patchelf; do
  command -v "$program" >/dev/null || {
    echo "build-appimage: missing $program" >&2
    exit 1
  }
done

mkdir -p "$tools"
linuxdeploy=$tools/linuxdeploy-$linuxdeploy_release.AppImage
runtime=$tools/runtime-$runtime_release
fetch "https://github.com/linuxdeploy/linuxdeploy/releases/download/$linuxdeploy_release/linuxdeploy-$(uname -m).AppImage" \
  "$linuxdeploy_sha" "$linuxdeploy"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$runtime_release/runtime-$(uname -m)" \
  "$runtime_sha" "$runtime"
chmod +x "$linuxdeploy"

cd "$repo"
cargo build --release --locked -p ro-launcher-desktop -p ro-inputd -p ro-sessiond

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/ro-launcher-desktop/Cargo.toml | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
appdir=$work/AppDir
bin=$appdir/usr/bin
install -Dm755 "$target/release/ro-launcher-desktop" "$bin/ro-launcher"
install -m755 "$target/release/ro-inputd" "$target/release/ro-sessiond" "$bin/"
install -d "$bin/resources/dgvoodoo"
install -m644 resources/dgvoodoo/* "$bin/resources/dgvoodoo/"
install -Dm644 -t "$appdir/usr/share/doc/ro-launcher" packaging/licenses/*

# Extract-and-run: build machines and containers rarely have FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1 "$linuxdeploy" --appdir "$appdir" \
  --executable "$bin/ro-launcher" \
  --desktop-file packaging/linux/ro-launcher.desktop \
  --icon-file packaging/linux/ro-launcher.png

for library in "$appdir"/usr/lib/*; do
  if [[ " $(echo $allowed_libraries) " != *" $(basename "$library") "* ]]; then
    echo "build-appimage: $(basename "$library") must not be bundled" >&2
    exit 1
  fi
done
glibc=$(objdump -T "$bin"/ro-* "$appdir"/usr/lib/* | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -n 1)
if [[ $(printf '%s\n' "$newest_glibc" "${glibc#GLIBC_}" | sort -V | tail -n 1) != "$newest_glibc" ]]; then
  echo "build-appimage: needs $glibc, newer than $newest_glibc" >&2
  exit 1
fi

# An AppImage is its runtime followed by the filesystem it mounts.
mksquashfs "$appdir" "$work/content" -root-owned -noappend -comp zstd -no-progress -quiet
output=$target/release/bundle/appimage
mkdir -p "$output"
image=$output/RO-Launcher_${version}_$label.AppImage
cat "$runtime" "$work/content" >"$work/image"
chmod 755 "$work/image"
mv "$work/image" "$image"
echo "build-appimage: $image"
