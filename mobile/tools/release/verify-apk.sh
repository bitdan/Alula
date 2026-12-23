#!/usr/bin/env bash
# Checks that an APK is the one meant to be published.
# Usage: verify-apk.sh <apk> <package> <version code> <version> <architecture> <SHA-256 of the certificate>
# Needs ANDROID_HOME, and java for apksigner.
set -euo pipefail
apk="$1" package="$2" code="$3" version="$4" architecture="$5"
certificate="$(tr -d ':[:space:]' <<< "$6" | tr '[:upper:]' '[:lower:]')"
tools="$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)"

fail() { echo "::error::$1"; exit 1; }
[[ "$certificate" =~ ^[0-9a-f]{64}$ ]] || fail "The expected certificate is not a SHA-256: '$6'"

badging="$("$tools/aapt2" dump badging "$apk" | tr -d '\r')"
grep -qF "package: name='$package' versionCode='$code' versionName='$version'" <<< "$badging" ||
  fail "Not $package $version ($code): $(grep '^package:' <<< "$badging")"
grep -qx "native-code: '$architecture'" <<< "$badging" ||
  fail "Not only $architecture: $(grep '^native-code' <<< "$badging" || echo none)"
! grep -q '^application-debuggable' <<< "$badging" || fail "The APK is debuggable"

signer=("$tools/apksigner")
[[ -f "$tools/apksigner" ]] || signer=(java -jar "$tools/lib/apksigner.jar")
signers="$("${signer[@]}" verify --print-certs "$apk" | tr -d '\r')"
found="$(sed -n 's/.*certificate SHA-256 digest: *\([0-9a-f]*\)$/\1/p' <<< "$signers" | sort -u)"
[[ "$found" == "$certificate" ]] || fail "Signed with another certificate: $found"
echo "$package $version ($code), $architecture, signed with $certificate"
