#!/bin/bash
# Takes a picture of the app after it started, in English and light and in Chinese and dark.
# Usage: screenshots.sh <Alula.app> <folder>
set -euo pipefail
app="$1"
folder="$2"
bundle=io.github.bitdan.alula
mkdir -p "$folder"

device="$(xcrun simctl list devices available --json |
  jq -r '[.devices | to_entries[] | select(.key | contains("iOS")) | .value[] | select(.name | startswith("iPhone"))][0].udid')"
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
xcrun simctl shutdown "$device"
