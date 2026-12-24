#!/bin/sh
# Tests for docs/site/install.sh and install.ps1 with a fake `docker`.
# Run: sh .github/scripts/install.test.sh
# install.ps1 is tested when PowerShell (`pwsh`) is on PATH.
set -eu
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
PASS=0
FAILED=0
export WORK

# Keeps one container: its environment in env, its mounts in binds.
mkdir -p "$WORK/bin"
cat > "$WORK/bin/docker" <<'EOF'
#!/bin/sh
echo "$1" >> "$WORK/log"
case "$1" in
  --version) echo "Docker version 0" ;;
  ps) if [ $# -gt 1 ] && [ -f "$WORK/env" ]; then echo 0123abcd; fi ;;
  inspect) case "$3" in *Env*) cat "$WORK/env" ;; *Binds*) cat "$WORK/binds" ;; esac ;;
  pull) [ ! -f "$WORK/offline" ] ;;
  rm) rm -f "$WORK/env" "$WORK/binds" ;;
  run)
    : > "$WORK/env"; : > "$WORK/binds"
    while [ $# -gt 0 ]; do
      case "$1" in
        -e) printf '%s\n' "$2" >> "$WORK/env"; shift ;;
        -v) printf '%s\n' "$2" >> "$WORK/binds"; shift ;;
      esac
      shift
    done ;;
esac
EOF
chmod +x "$WORK/bin/docker"
PATH="$WORK/bin:$PATH"
export PATH

reset() { rm -rf "$WORK/home" "$WORK/env" "$WORK/binds" "$WORK/log" "$WORK/offline"; mkdir -p "$WORK/home"; }
sh_install() { HOME="$WORK/home" sh "$ROOT/docs/site/install.sh" "$@" > "$WORK/out" 2>&1; }
# As documented: the script text as a script block, with arguments.
ps_install() {
  APPDATA="$WORK/home" pwsh -NoProfile -Command \
    "& ([scriptblock]::Create((Get-Content -Raw '$ROOT/docs/site/install.ps1'))) $*" > "$WORK/out" 2>&1
}

check() { # name command...
  name="$1"; shift
  if "$@"; then PASS=$((PASS + 1)); else echo "FAIL $name"; cat "$WORK/out"; FAILED=$((FAILED + 1)); fi
}
has() { grep -qxF -- "$2" "$WORK/$1" 2>/dev/null; }
hasnt() { ! grep -q -- "$2" "$WORK/$1" 2>/dev/null; }
says() { grep -qi -- "$1" "$WORK/out"; }

# --- install.sh ---
PW="it's a \$HOME & * \"pass\"  word\\"
reset
sh_install --admin-password "$PW" --readonly
check "sh: password is passed on literally" has env "FYR_ADMIN_PASSWORD=$PW"
sh_install update
check "sh: update keeps the password" has env "FYR_ADMIN_PASSWORD=$PW"
check "sh: update keeps read-only" has env "FYR_READONLY=true"
check "sh: password is not stored on disk" hasnt home/.config/fyr/install.conf 'pass"'

cp "$WORK/home/.config/fyr/install.conf" "$WORK/before"
sh_install --port 9999 || true
check "sh: a refused install leaves the settings alone" cmp -s "$WORK/before" "$WORK/home/.config/fyr/install.conf"

touch "$WORK/offline"
sh_install update || true
check "sh: a failed download keeps the container" has env "FYR_ADMIN_PASSWORD=$PW"
rm "$WORK/offline"

rm "$WORK/env"
if sh_install update; then code=0; else code=1; fi
check "sh: refuses to lose the password" [ "$code" = 1 ]
check "sh: ... and says why" says "--no-admin-password"
sh_install update --no-admin-password --no-readonly
check "sh: password can be removed" hasnt env FYR_ADMIN_PASSWORD
check "sh: read-only can be turned off" hasnt env FYR_READONLY
sh_install update
check "sh: ... and stays removed" hasnt env FYR_ADMIN_PASSWORD

reset
sh_install --data-dir "$WORK/my data" --admin-password a
rm -r "$WORK/home/.config"
sh_install update
check "sh: without saved settings, the data directory is kept" has binds "$WORK/my data:/data"
check "sh: ... and the password" has env "FYR_ADMIN_PASSWORD=a"
sh_install update --data-volume other
check "sh: the data location can be changed" has binds "other:/data"

# --- install.ps1 ---
if command -v pwsh >/dev/null 2>&1; then
  reset
  ps_install -AdminPassword hemligt -ReadOnly -DataDir "'$WORK/my data'"
  check "ps1: password is passed on" has env "FYR_ADMIN_PASSWORD=hemligt"
  ps_install -Update
  check "ps1: update keeps the password" has env "FYR_ADMIN_PASSWORD=hemligt"
  check "ps1: update keeps read-only" has env "FYR_READONLY=true"
  check "ps1: update keeps the data directory" has binds "$WORK/my data:/data"
  check "ps1: password is not stored on disk" hasnt home/fyr/install.conf hemligt
  rm -r "$WORK/home/fyr"
  ps_install -Update
  check "ps1: without saved settings, the data directory is kept" has binds "$WORK/my data:/data"
  # The form documented up to 1.0.0-rc.0.
  APPDATA="$WORK/home" pwsh -NoProfile -Command \
    "Get-Content -Raw '$ROOT/docs/site/install.ps1' | iex; Install-Fyr -Update -Tag next" > "$WORK/out" 2>&1
  check "ps1: Install-Fyr works after iex" says "fyr:next"
  check "ps1: ... and keeps the password" has env "FYR_ADMIN_PASSWORD=hemligt"
  touch "$WORK/offline"
  ps_install -Update
  check "ps1: a failed download keeps the container" has env "FYR_ADMIN_PASSWORD=hemligt"
  rm "$WORK/offline" "$WORK/env"
  ps_install -Update
  check "ps1: refuses to lose the password" [ ! -f "$WORK/env" ]
  check "ps1: ... and says why" says "-NoAdminPassword"
  ps_install -Update -NoAdminPassword -NoReadOnly
  check "ps1: password can be removed" hasnt env FYR_ADMIN_PASSWORD
  check "ps1: read-only can be turned off" hasnt env FYR_READONLY
else
  echo "pwsh not found; skipping install.ps1"
fi

echo "$PASS passed, $FAILED failed"
[ "$FAILED" = 0 ]
