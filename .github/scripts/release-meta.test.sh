#!/bin/sh
# Tests for release-meta.sh. Run: sh .github/scripts/release-meta.test.sh
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
SCRIPT="$HERE/release-meta.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
PASS=0
FAILED=0

# Fake repository root with the two version files.
setup() {
  rm -rf "$WORK/repo"
  mkdir -p "$WORK/repo/crates/ui/frontend"
  printf '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "%s"\nedition = "2021"\n\n[workspace.dependencies]\nfoo = { version = "9.9.9" }\n' "$1" > "$WORK/repo/Cargo.toml"
  printf '{\n  "name": "fyr-frontend",\n  "version": "%s",\n  "dependencies": { "x": "1.0.0" }\n}\n' "${2:-$1}" > "$WORK/repo/crates/ui/frontend/package.json"
  git -C "$WORK/repo" init -q 2>/dev/null
}

run() { (cd "$WORK/repo" && SKIP_BRANCH_CHECK=1 sh "$SCRIPT" "$@" 2>&1); }

expect_ok() { # name tag expected-substring...
  name="$1"; tag="$2"; shift 2
  if out="$(run "$tag")"; then
    for want in "$@"; do
      if ! printf '%s\n' "$out" | grep -qx "$want"; then
        echo "FAIL $name: missing '$want' in:"; echo "$out"; FAILED=$((FAILED + 1)); return
      fi
    done
    PASS=$((PASS + 1))
  else
    echo "FAIL $name: expected success, got:"; echo "$out"; FAILED=$((FAILED + 1))
  fi
}

expect_fail() { # name tag message-substring
  if out="$(run "$2")"; then
    echo "FAIL $1: expected failure, got:"; echo "$out"; FAILED=$((FAILED + 1))
  elif printf '%s\n' "$out" | grep -q "$3"; then
    PASS=$((PASS + 1))
  else
    echo "FAIL $1: wrong message:"; echo "$out"; FAILED=$((FAILED + 1))
  fi
}

setup 1.0.0
expect_ok "stable 1.x" v1.0.0 "channel=stable" "branch=main" "version=1.0.0" "gh_prerelease=false" "make_latest=true"

setup 1.0.0-beta.0
expect_ok "beta" v1.0.0-beta.0 "channel=prerelease" "branch=dev" "version=1.0.0-beta.0" "gh_prerelease=true" "make_latest=false"

setup 2.1.0-rc.12
expect_ok "rc" v2.1.0-rc.12 "channel=prerelease" "branch=dev"

setup 0.9.1
expect_ok "0.x stable stays a GitHub pre-release" v0.9.1 "channel=stable" "branch=main" "gh_prerelease=true" "make_latest=false"

setup 1.0.0
expect_fail "missing v" 1.0.0 "not a release tag"
expect_fail "build metadata" v1.0.0+build.1 "not a release tag"
expect_fail "leading zero" v1.01.0 "not a release tag"
expect_fail "empty pre-release" v1.0.0- "not a release tag"
expect_fail "leading zero numeric pre-release" v1.0.0-beta.01 "not a release tag"
expect_fail "branch-like tag" vnext "not a release tag"
expect_fail "Cargo mismatch" v1.0.1 "Cargo.toml"

setup 1.0.0-beta.0 1.0.0
expect_fail "package.json mismatch" v1.0.0-beta.0 "package.json"

echo "release-meta: $PASS passed, $FAILED failed"
[ "$FAILED" -eq 0 ]
