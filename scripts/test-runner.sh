#!/bin/bash
# Runs one test executable for cargo (.cargo/config.toml) and for gate.sh, so
# that no test run takes the Mac down. macOS 27.3 went down twice while a
# Screen Sharing session, which encodes the screen in hardware, ran beside
# Howl's video tests and UI tests. So on a Mac:
# 1. While someone shares its screen, the tests that open a hardware codec or
#    a capture do not run, which stderr says as "NOT RUN", and every other
#    executable runs alone.
# 2. Otherwise an executable with such tests runs alone, the rest together.
# "Alone" holds for the whole machine: each worktree and session takes one
# lock. A session that starts while a test runs is not seen.
# Usage: scripts/test-runner.sh EXECUTABLE [ARG...]
set -u
exe=$1
shift
name=${exe##*/}
# Only a test executable has cargo's hash in its name; `cargo run` comes here
# too, and a doc test.
if [ "$(uname -s)" != Darwin ] || ! [[ $name =~ ^(.+)-[0-9a-f]{16}$ ]]; then
    exec "$exe" "$@"
fi
test=$(basename "${CARGO_MANIFEST_DIR:-.}")/${BASH_REMATCH[1]}

# The tests that open a hardware codec or a capture: "all" of an executable,
# or those whose names hold a text.
case $test in
    howl-video/*) hardware=all ;;
    howl-client/cli) hardware=share:: ;;
    howl-client/howl_client) hardware=video::tests::a_device_ ;;
    *) hardware= ;;
esac
# A renamed test must not slip past the list above. The library and the
# command-line program of howl-client both build a howl_client; only the
# library has a video module.
tests=
if [ -n "$hardware" ] && [ "$hardware" != all ]; then
    tests=$("$exe" --list 2>/dev/null)
    [ "$test" != howl-client/howl_client ] || grep -q '^video::' <<<"$tests" || hardware=
fi
if [ -n "$hardware" ] && [ "$hardware" != all ] && ! grep -qF "$hardware" <<<"$tests"; then
    echo "test-runner: $test has no test named $hardware: update scripts/test-runner.sh" >&2
    exit 1
fi

# screensharingd holds a power assertion while a viewer is connected. Not
# netstat: under cargo macOS shows it an empty table and no error. An answer
# without its heading counts as a viewer.
shared() {
    local list
    list=$(pmset -g assertions 2>/dev/null)
    [[ $list != *"Assertion status system-wide"* || $list == *"(screensharingd)"* ]]
}

lock=shared
[ -z "$hardware" ] || lock=alone
if shared; then
    lock=alone
    if [ "$hardware" = all ]; then
        echo "test-runner: NOT RUN: $test: this Mac's screen is shared" >&2
        exit 0
    elif [ -n "$hardware" ]; then
        echo "test-runner: NOT RUN: $test $hardware*: this Mac's screen is shared" >&2
        set -- "$@" --skip "$hardware"
    fi
fi

# macOS drops DYLD_* from what its own bash and perl start, so perl sets the
# path again: a proc-macro crate's unit tests link libstd from it.
libs=$("${RUSTC:-rustc}" --print target-libdir) || exit 1
# The test and what it starts inherit the lock, which goes with the last of
# them, however they end.
exec perl -e '
    use Fcntl qw(:flock);
    my ($lock, $libs, @run) = @ARGV;
    $^F = 255;
    my $umask = umask 0;
    open(my $file, ">>", "/tmp/howl-tests.lock") or die "test-runner: /tmp/howl-tests.lock: $!\n";
    my $mode = $lock eq "alone" ? LOCK_EX : LOCK_SH;
    unless (flock($file, $mode | LOCK_NB)) {
        print STDERR "test-runner: waiting for other Howl tests on this Mac\n";
        flock($file, $mode) or die "test-runner: flock: $!\n";
    }
    umask $umask;
    $ENV{DYLD_FALLBACK_LIBRARY_PATH} = $libs;
    exec { $run[0] } @run or die "test-runner: $run[0]: $!\n";
' "$lock" "$libs:$HOME/lib:/usr/local/lib:/usr/lib" "$exe" "$@"
