#!/usr/bin/env bash
# Rebuild the three upstream clients for the APK. Linux x86_64 host, Go 1.25.x.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_NDK_HOME:?Point ANDROID_NDK_HOME at NDK r27c}"
abi=${1:-arm64-v8a}
case "$abi" in
  armeabi-v7a) export GOARCH=arm GOARM=7; target=armv7a-linux-androideabi ;;
  arm64-v8a) export GOARCH=arm64; target=aarch64-linux-android ;;
  x86) export GOARCH=386; target=i686-linux-android ;;
  x86_64) export GOARCH=amd64; target=x86_64-linux-android ;;
  *) echo "Use armeabi-v7a, arm64-v8a, x86 or x86_64" >&2; exit 1 ;;
esac
export GOOS=android CGO_ENABLED=1
export CC="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/${target}24-clang"
out="$PWD/android/build/native/$abi"
work="$PWD/android/build/providers"
mkdir -p "$out" "$work"
fetch_source() {
  local name=$1 url=$2 hash=$3
  if [[ ! -f "$work/$name.tar.gz" ]]; then
    curl -fsSL --retry 3 "$url" -o "$work/$name.tar.gz"
  fi
  echo "$hash  $work/$name.tar.gz" | sha256sum -c -
  tar -xzf "$work/$name.tar.gz" -C "$work"
}
fetch_source frp https://codeload.github.com/fatedier/frp/tar.gz/refs/tags/v0.69.1 \
  79a62c1071ddb947e95146ad7b1cb8b25f182fed548a4a8a68d5fca06b37502c
fetch_source cloud https://codeload.github.com/cloudflare/cloudflared/tar.gz/refs/tags/2025.11.1 \
  1a52c1d09e844f947736bb4215c9cdb411954f53c5c31aa420a2435dbe336714
flags="-s -w -extldflags=-Wl,-z,max-page-size=16384"
# frp's Android interface enumeration dependency uses linkname with Go 1.25.
(cd "$work/frp-0.69.1" && go build -tags noweb -buildvcs=false -trimpath \
  -ldflags "$flags -checklinkname=0" -o "$out/libfrpc.so" ./cmd/frpc)
(cd "$work/cloudflared-2025.11.1" && go build -mod=vendor -buildvcs=false -trimpath \
  -ldflags "$flags -X main.Version=2025.11.1" -o "$out/libcloudflared.so" ./cmd/cloudflared)
(cd providers/ngrok && go build -mod=readonly -buildvcs=false -trimpath \
  -ldflags "$flags" -o "$out/libngrok.so" .)
