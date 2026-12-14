#!/bin/bash
# The merge gate: format, clippy on the host and on each cross target, then
# the workspace tests. Runs every step even after one fails, prints each
# step's wall time, and exits non-zero if any step failed.
# Usage: scripts/gate.sh [STEP...]   (steps: fmt clippy windows ios android test)
# JOBS sets cargo's -j (default 8). Logs go to $GATE_LOGS (default
# target/gate).
set -u
cd "$(dirname "$0")/.."
jobs=${JOBS:-8}
logs=${GATE_LOGS:-target/gate}
mkdir -p "$logs"

now() { perl -MTime::HiRes=time -e 'printf "%.1f\n", time'; }

clippy() { cargo clippy --locked --workspace -j "$jobs" "$@"; }

# CMake, which builds libopus for Android, finds the NDK only through
# ANDROID_NDK_HOME. The NDK ships x86_64 host tools for macOS and Linux
# alike; its clang wrappers carry the API level (minSdk 26). Only this step
# sees them: scripts/package-test.sh, which a test runs, expects them unset.
android() (
    : "${ANDROID_NDK_HOME:=$(find "${ANDROID_HOME:-$HOME/android-tools/sdk}/ndk" -mindepth 1 -maxdepth 1 2>/dev/null | sort -V | tail -1)}"
    bin=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$(uname -s | tr A-Z a-z)-x86_64/bin
    export ANDROID_NDK_HOME
    export CC_aarch64_linux_android=$bin/aarch64-linux-android26-clang
    export CXX_aarch64_linux_android=$bin/aarch64-linux-android26-clang++
    export AR_aarch64_linux_android=$bin/llvm-ar
    clippy --target aarch64-linux-android
)

run_step() {
    case $1 in
        fmt) cargo fmt --all --check ;;
        clippy) clippy --all-targets ;;
        windows) clippy --all-targets --target x86_64-pc-windows-gnu ;;
        ios) clippy --target aarch64-apple-ios-sim ;;
        android) android ;;
        test) cargo test --workspace --locked --no-fail-fast -j "$jobs" ;;
        *) echo "unknown step $1" >&2; return 2 ;;
    esac
}

[ $# -gt 0 ] || set -- fmt clippy windows ios android test
failed=()
start=$(now)
for step; do
    t0=$(now)
    if run_step "$step" >"$logs/$step.log" 2>&1; then status=ok; else status=FAILED; failed+=("$step"); fi
    printf '%-8s %7.1f s  %s\n' "$step" "$(echo "$(now) - $t0" | bc)" "$status"
done
printf '%-8s %7.1f s\n' total "$(echo "$(now) - $start" | bc)"
if [ ${#failed[@]} -gt 0 ]; then
    echo "failed: ${failed[*]} (logs in $logs)" >&2
    exit 1
fi
