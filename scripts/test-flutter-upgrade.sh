#!/bin/bash
# Run only the unmodified Dart components used for update discovery in v1.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
assets=$(cd "$2" && pwd)
cache=${PUB_CACHE:-$HOME/.pub-cache}
if [[ ! -d "$cache/hosted/pub.dev/desktop_updater-2.7.0" ]]; then
  dart pub cache add desktop_updater --version 2.7.0
fi
test "$(cat "$cache/hosted-hashes/pub.dev/desktop_updater-2.7.0.sha256")" = 671dd9ec9e7776000e64c42c8bfa87d3cc91f2da53a00ab05de3ffa0119c02c3
cp -R "$cache/hosted/pub.dev/desktop_updater-2.7.0/lib" "$work/"
cp "$1/lib/core/update/github_release_source.dart" scripts/check_upgrade.dart "$work/"
cd "$work"
cat > pubspec.yaml <<'YAML'
name: desktop_updater
environment:
  sdk: ^3.10.0
dependencies:
  crypto: 3.0.7
  http: 1.6.0
  pub_semver: 2.2.0
YAML
dart pub get "${@:3}"
dart check_upgrade.dart "$assets" "$MQTT_RELEASE_VERSION"
