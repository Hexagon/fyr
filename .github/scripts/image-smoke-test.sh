#!/bin/sh
# Start a Fyr Docker image and check that it answers.
#
#   image-smoke-test.sh <image> <platform>     (linux/amd64 or linux/arm64)
#
# Run it on a machine of the same platform: under emulation a pass says
# little about the CPU features the image was compiled for. Needs docker,
# curl and grep. Nothing is pulled or pushed; the image must exist locally.
set -eu

IMAGE="${1:-}"
PLATFORM="${2:-}"
TIMEOUT="${SMOKE_TIMEOUT:-60}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
CONTAINER=""

fail() {
  echo "::error::smoke test of $IMAGE: $*" >&2
  if [ -n "$CONTAINER" ]; then
    echo "--- container state" >&2
    docker inspect -f '{{json .State}}' "$CONTAINER" >&2 || true
    echo "--- container log" >&2
    docker logs "$CONTAINER" >&2 || true
  fi
  exit 1
}

cleanup() {
  if [ -n "$CONTAINER" ]; then
    docker rm -f -v "$CONTAINER" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT
trap 'exit 1' INT TERM

# fetch <path>: print the body, fail on connection errors and HTTP >= 400.
fetch() {
  curl -fsS --max-time 10 "$BASE$1" || fail "GET $1 failed"
}

[ -n "$IMAGE" ] && [ -n "$PLATFORM" ] || fail "usage: image-smoke-test.sh <image> <platform>"

actual="$(docker image inspect -f '{{.Os}}/{{.Architecture}}' "$IMAGE")" || fail "image not found locally"
[ "$actual" = "$PLATFORM" ] || fail "image is $actual, expected $PLATFORM"

# Same as a user's `docker run`, except for a free local port and a faster
# health check interval. The health check command itself is the image's own.
CONTAINER="$(docker run -d --pull never --health-interval 2s -p 127.0.0.1::8080 "$IMAGE")" \
  || fail "container did not start"

waited=0
while :; do
  state="$(docker inspect -f '{{.State.Status}} {{.State.Health.Status}}' "$CONTAINER")" \
    || fail "cannot inspect the container"
  case "$state" in
    "running healthy") break ;;
    # Unhealthy is not final: a slow start may still get there in time.
    "running "*) ;;
    *) fail "container is '$state'" ;;
  esac
  [ "$waited" -lt "$TIMEOUT" ] || fail "container is '$state' after ${TIMEOUT}s"
  sleep 1
  waited=$((waited + 1))
done

BASE="http://$(docker port "$CONTAINER" 8080/tcp | head -n 1)"

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
[ -n "$version" ] || fail "no version found in Cargo.toml"
status="$(fetch /api/status)"
echo "$status" | grep -qF '"status":"running"' || fail "unexpected /api/status: $status"
echo "$status" | grep -qF "\"version\":\"$version\"" || fail "expected version $version: $status"

# The web UI: the start page and the script it loads.
script="$(fetch / | grep -o '/static/js/[^"]*\.js' | head -n 1)" || true
[ -n "$script" ] || fail "the start page does not load a /static/js/ script"
fetch "$script" >/dev/null

# The bundled manuals are copied to /data at startup, so this also proves that
# the unprivileged user can write there.
for manual in user-manual developer-manual; do
  fetch "/data/books/$manual.md" >/dev/null
done

echo "OK: $IMAGE ($PLATFORM) runs Fyr $version, healthy after about ${waited}s"
