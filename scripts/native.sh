#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_NDK_HOME:?Point ANDROID_NDK_HOME at NDK r27c}"
arch=${1:-arm64-v8a}
case "$arch" in
 armeabi-v7a) target=armv7-linux-androideabi ;;
 arm64-v8a) target=aarch64-linux-android ;;
 x86) target=i686-linux-android ;;
 x86_64) target=x86_64-linux-android ;;
 *) echo 'Use armeabi-v7a, arm64-v8a, x86 or x86_64' >&2; exit 1 ;;
esac
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
clang_target=${target/armv7-/armv7a-}
export CC="$bin/${clang_target}24-clang" AR="$bin/llvm-ar"
export "CARGO_TARGET_$(echo "$target" | tr a-z- A-Z_)_LINKER=$CC"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_RUSTFLAGS="$CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS"
export CARGO_TARGET_I686_LINUX_ANDROID_RUSTFLAGS="$CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS"
export CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="$CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS"
npm --prefix web ci
npm --prefix web run build
cargo build --locked --release --target "$target" -p netin --lib
mkdir -p "android/build/native/$arch"
cp "target/$target/release/libnetin.so" "android/build/native/$arch/"
