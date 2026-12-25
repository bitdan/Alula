#!/bin/bash
# Takes a picture of the app after it started, in English and light and in Chinese and dark.
# Usage: screenshots.sh <simulator id> <Alula.app> <folder>. The simulator is left running.
set -euo pipefail
device="$1"
app="$2"
folder="$3"
bundle=io.github.bitdan.alula
mkdir -p "$folder"

xcrun simctl bootstatus "$device" -b
xcrun simctl install "$device" "$app"

shoot() {
  xcrun simctl ui "$device" appearance "$2"
  xcrun simctl launch --terminate-running-process "$device" "$bundle" -AppleLanguages "($1)"
  sleep 5
  # The app must still be running, or the picture shows the home screen. Without -q, which stops reading at the
  # first match: the command before it then fails on the closed pipe.
  xcrun simctl spawn "$device" launchctl list | grep "$bundle" > /dev/null
  xcrun simctl io "$device" screenshot "$folder/$1-$2.png"
}

shoot en light
shoot zh-Hans dark
