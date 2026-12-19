#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
# Run :windows:portableClasspath before this script.
root="$PWD/windows/build/portable"
cache="$PWD/windows/build/downloads"
mkdir -p "$cache"
test -s "$root/lib/windows.jar"
fetch() {
  if [[ ! -f "$cache/$1.zip" ]]; then curl -fsSL --retry 3 "$2" -o "$cache/$1.zip"; fi
  echo "$3  $cache/$1.zip" | sha256sum -c -
}
fetch runtime 'https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21.1%2B2/OpenJDK17U-jre_x64_windows_hotspot_17.0.21.1_2.zip' \
   739d8f2fd286dc2736d55cc8c9260980baefd275ad48cda242335bb0f08e0795
fetch engine https://github.com/SagerNet/sing-box/releases/download/v1.12.12/sing-box-1.12.12-windows-amd64.zip \
   352c69526b76cd199539c0e02b4042d1acc109cde3a0a671a40af4e24290faa4
unzip -qo "$cache/runtime.zip" -d "$cache"
mkdir -p "$root/runtime"
# The JRE includes read-only .jsa files. Replace them on repeat builds.
cp -af "$cache/jdk-17.0.21.1+2-jre/." "$root/runtime/"
unzip -p "$cache/engine.zip" '*/sing-box.exe' >"$root/sing-box.exe"
unzip -p "$cache/engine.zip" '*/LICENSE' >"$root/LICENSE-sing-box"
# Go links Windows resources from .syso files when building a package.
launcher="$PWD/windows/build/launcher"
mkdir -p "$launcher"
cp scripts/windows-launcher.go brand/netin.ico "$launcher/"
if [[ -n "${ANDROID_NDK_HOME:-}" ]]; then
  PATH="$PATH:$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
fi
windres=$(command -v llvm-windres || command -v x86_64-w64-mingw32-windres) || {
  echo "Install llvm-windres or MinGW x64 windres, or set ANDROID_NDK_HOME." >&2
  exit 1
}
(
  cd "$launcher"
  printf '1 ICON "netin.ico"\n' > netin.rc
  "$windres" -F pe-x86-64 -i netin.rc -O coff -o icon_windows_amd64.syso
  GO111MODULE=off GOOS=windows GOARCH=amd64 CGO_ENABLED=0 go build \
    -buildvcs=false -trimpath -ldflags="-s -w -H windowsgui" -o "$root/NetIn.exe" .
)
cp LICENSE THIRD_PARTY.md docs/Windows.md "$root/"
(cd "$root" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
(cd "$root" && zip -q -r -FS ../NetIn-Windows-x64.zip .)
