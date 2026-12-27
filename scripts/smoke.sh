#!/usr/bin/env bash
# End-to-end check on a clean machine: the CLI installs a real version and builds the launch
# command. It downloads official files from Mojang and never starts the game.
set -euo pipefail
export PUMICE_HOME="${RUNNER_TEMP:-$(mktemp -d)}/pumice-smoke"
rm -rf "$PUMICE_HOME"
run() { cargo run --quiet --locked -p pumice-cli -- "$@"; }

echo "== version and API"
run --version
run api list | wc -l
run call app.info

echo "== create and install"
run call settings.update '{"patch":{"ownsGame":true}}' >/dev/null
run call accounts.addOffline '{"name":"SmokeTest"}' >/dev/null
run instance create "Smoke" --version 1.21.1 --loader fabric --json
run instance list --json

echo "== launch command (dry run)"
run launch smoke --dry-run --json | head -c 1500
echo
echo "== exit codes"
set +e
run instance show does-not-exist --json; code=$?
set -e
[ "$code" = 3 ] || { echo "expected exit code 3, got $code"; exit 1; }
echo "smoke test passed"
