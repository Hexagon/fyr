#!/bin/sh
# Classify a release tag and check that the repository is ready to release it.
#
#   release-meta.sh <tag> [<commit-sha>]
#
# Tags are SemVer with a leading "v":
#   vX.Y.Z           stable release      -> must be reachable from origin/main
#   vX.Y.Z-<pre>     pre-release         -> must be reachable from origin/dev
#                    (e.g. v1.0.0-beta.0, v1.0.0-rc.1)
#
# The version without "v" must equal the workspace Cargo.toml version and
# crates/ui/frontend/package.json, so the binary, the UI footer and the image
# tag always agree. Branch checks are skipped when SKIP_BRANCH_CHECK=1 (used
# by the tests).
#
# On success prints key=value lines (append them to $GITHUB_OUTPUT):
#   tag, version, channel (stable|prerelease), branch, gh_prerelease,
#   make_latest
set -eu

TAG="${1:-}"
SHA="${2:-HEAD}"
ROOT="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"

fail() {
  echo "::error::$*" >&2
  exit 1
}

[ -n "$TAG" ] || fail "usage: release-meta.sh <tag> [<commit-sha>]"

# SemVer 2.0.0 core + optional pre-release; no build metadata (Docker tags
# cannot contain "+").
NUM='(0|[1-9][0-9]*)'
PRE_ID='(0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)'
if ! printf '%s\n' "$TAG" | grep -Eq "^v$NUM\\.$NUM\\.$NUM(-$PRE_ID(\\.$PRE_ID)*)?\$"; then
  fail "Tag '$TAG' is not a release tag. Use vX.Y.Z for stable or vX.Y.Z-<pre> (for example v1.0.0-beta.0) for a pre-release."
fi

VERSION="${TAG#v}"
case "$VERSION" in
  *-*) CHANNEL=prerelease; BRANCH=dev ;;
  *) CHANNEL=stable; BRANCH=main ;;
esac

# Versions committed in the tree being released.
CARGO_VERSION="$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p;}' "$ROOT/Cargo.toml" | head -n 1)"
NPM_VERSION="$(sed -n 's/^[[:space:]]*"version":[[:space:]]*"\([^"]*\)".*/\1/p' "$ROOT/crates/ui/frontend/package.json" | head -n 1)"

[ "$CARGO_VERSION" = "$VERSION" ] || fail "Cargo.toml [workspace.package] version is '$CARGO_VERSION' but the tag is '$TAG'. Bump it to $VERSION, commit, and tag that commit."
[ "$NPM_VERSION" = "$VERSION" ] || fail "crates/ui/frontend/package.json version is '$NPM_VERSION' but the tag is '$TAG'. Bump it to $VERSION, commit, and tag that commit."

if [ "${SKIP_BRANCH_CHECK:-0}" != "1" ]; then
  git fetch --quiet origin "$BRANCH" || fail "Could not fetch origin/$BRANCH."
  if ! git merge-base --is-ancestor "$SHA" "origin/$BRANCH"; then
    if [ "$CHANNEL" = stable ]; then
      fail "Stable tag $TAG must point to a commit on main. Pre-releases (vX.Y.Z-<pre>) are tagged on dev."
    else
      fail "Pre-release tag $TAG must point to a commit on dev. Stable releases (vX.Y.Z) are tagged on main."
    fi
  fi
fi

# GitHub release flags: pre-releases never become "Latest". 0.x stable
# releases are still marked as pre-releases of 1.0 on GitHub (as before).
case "$CHANNEL:$VERSION" in
  prerelease:*) GH_PRERELEASE=true; MAKE_LATEST=false ;;
  stable:0.*) GH_PRERELEASE=true; MAKE_LATEST=false ;;
  *) GH_PRERELEASE=false; MAKE_LATEST=true ;;
esac

echo "tag=$TAG"
echo "version=$VERSION"
echo "channel=$CHANNEL"
echo "branch=$BRANCH"
echo "gh_prerelease=$GH_PRERELEASE"
echo "make_latest=$MAKE_LATEST"
