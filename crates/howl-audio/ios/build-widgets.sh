#!/bin/sh
# Builds the widget extension of the call's Live Activity into
# target/ios-widgets/<sim|device>/HowlWidgets.appex, where nsh.json's
# ios.extensions finds it. Its identifier is <app id>.widgets, as an
# extension's must start with its app's: the app id defaults to
# nsh.json's, and a package built with nsh's --id needs the same one here.
# Needs only Xcode.
# Usage: crates/howl-audio/ios/build-widgets.sh <sim|device> [app id]
set -eu
here=$(cd "$(dirname "$0")" && pwd -P)
root=$(cd "$here/../../.." && pwd -P)
kind=${1:-}
id=${2:-$(plutil -extract id raw "$root/apps/mobile/nsh.json")}
out=$root/target/ios-widgets
case $kind in
  sim) sdk=iphonesimulator ;;
  device) sdk=iphoneos ;;
  *) echo "usage: $0 <sim|device> [app id]" >&2; exit 2 ;;
esac
# Stripped, and with the checkout's paths mapped, so a package names no
# path of this machine.
xcodebuild -quiet -project "$here/HowlWidgets.xcodeproj" -target HowlWidgets \
  -sdk "$sdk" -configuration Release HOWL_APP_ID="$id" ARCHS=arm64 \
  DEPLOYMENT_POSTPROCESSING=YES STRIP_INSTALLED_PRODUCT=YES DEBUG_INFORMATION_FORMAT=dwarf \
  OTHER_SWIFT_FLAGS="-file-prefix-map $root=. -file-prefix-map $out=target" \
  CONFIGURATION_BUILD_DIR="$out/$kind" OBJROOT="$out/obj-$kind" SYMROOT="$out/sym" build
