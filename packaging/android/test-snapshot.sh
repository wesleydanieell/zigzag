#!/usr/bin/env bash
# Test the provider-independent Android file guard with a host JDK.
set -euo pipefail
cd "$(dirname "$0")/../.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
javac --release 8 -d "$tmp" packaging/android/java/org/zigzag/experimental/DocumentSnapshot.java packaging/android/tests/DocumentSnapshotTest.java
java -cp "$tmp" org.zigzag.experimental.DocumentSnapshotTest
