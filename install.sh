#!/bin/sh
# Facet++ Universal POSIX Installer (Linux, macOS, OpenBSD, FreeBSD, NetBSD,
# DragonFlyBSD, Solaris/illumos, Alpine ash, WSL, Android/Termux).
set -eu

REPO_URL="https://github.com/mangowithyou/facetpp.git"
SRC_DIR="${FACETPP_SRC:-$HOME/.facetpp-src}"

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" 2>/dev/null && pwd || pwd)"
if [ -f "$SCRIPT_DIR/setup.py" ] && [ -d "$SCRIPT_DIR/crates/facetc" ]; then
  ROOT="$SCRIPT_DIR"
else
  if ! command -v git >/dev/null 2>&1; then
    echo "error: git is required to download Facet++." >&2
    echo "Install git with your package manager (apt/dnf/pacman/brew/pkg_add/pkg/pkgin/apk)." >&2
    exit 1
  fi
  if [ -d "$SRC_DIR/.git" ]; then
    git -C "$SRC_DIR" pull --ff-only
  else
    git clone --depth 1 "$REPO_URL" "$SRC_DIR"
  fi
  ROOT="$SRC_DIR"
fi

if command -v python3 >/dev/null 2>&1; then
  PY="python3"
elif command -v python >/dev/null 2>&1 && python -c 'import sys; sys.exit(0 if sys.version_info[0] >= 3 else 1)' >/dev/null 2>&1; then
  PY="python"
else
  echo "error: python3 is required to run setup.py." >&2
  case "$(uname -s 2>/dev/null || echo unknown)" in
    OpenBSD) echo "  Run: doas pkg_add python3" >&2 ;;
    FreeBSD) echo "  Run: pkg install python3" >&2 ;;
    NetBSD)  echo "  Run: pkgin install python312" >&2 ;;
    Darwin)  echo "  Run: brew install python" >&2 ;;
    *)       echo "  Install python3 via your package manager (apt/dnf/pacman/apk/zypper/pkg)." >&2 ;;
  esac
  exit 1
fi

exec "$PY" "$ROOT/setup.py" "$@"
