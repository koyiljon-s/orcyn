#!/bin/sh
# Installs the Orcyn CLI (`orcyn`).
#
#   curl -fsSL https://orcyn.xyz/install.sh | sh
#
# Options (environment variables):
#   ORCYN_VERSION=v0.1.0          a specific release (default: latest)
#   ORCYN_INSTALL_DIR=~/bin       where to put the binary (default: ~/.orcyn/bin)
#   ORCYN_DOWNLOAD_URL=...        download from a mirror instead of GitHub Releases
#   ORCYN_NO_MODIFY_PATH=1        don't add orcyn to your shell's PATH
#
# Downloads a prebuilt binary from GitHub Releases, checks its SHA-256, copies it
# into ORCYN_INSTALL_DIR, and adds that folder to PATH in your shell's startup
# file (~/.zshrc, ~/.bashrc / ~/.bash_profile, fish config or ~/.profile).
# Nothing else on your system is changed.
set -eu

REPO=koyiljon-s/orcyn
VERSION=${ORCYN_VERSION:-latest}
INSTALL_DIR=${ORCYN_INSTALL_DIR:-$HOME/.orcyn/bin}

fail() { echo "orcyn install: $*" >&2; exit 1; }
command -v curl >/dev/null || fail "curl is required"
command -v tar >/dev/null || fail "tar is required"

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)               target=aarch64-apple-darwin ;;
  Darwin-x86_64)              target=x86_64-apple-darwin ;;
  Linux-x86_64)               target=x86_64-unknown-linux-gnu ;;
  Linux-aarch64|Linux-arm64)  target=aarch64-unknown-linux-gnu ;;
  *) fail "no prebuilt binary for $(uname -s) $(uname -m); build from source: cargo install --git https://github.com/$REPO orcyn-cli" ;;
esac

if [ "$VERSION" = latest ]; then
  base="https://github.com/$REPO/releases/latest/download"
else
  base="https://github.com/$REPO/releases/download/$VERSION"
fi
base=${ORCYN_DOWNLOAD_URL:-$base}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "Downloading orcyn ($VERSION, $target)..."
curl -fsSL "$base/orcyn-$target.tar.gz" -o "$tmp/orcyn.tar.gz" || fail "download failed ($base/orcyn-$target.tar.gz)"
curl -fsSL "$base/orcyn-$target.tar.gz.sha256" -o "$tmp/orcyn.sha256" || fail "checksum download failed"

expected=$(cut -d' ' -f1 "$tmp/orcyn.sha256")
if command -v sha256sum >/dev/null; then
  actual=$(sha256sum "$tmp/orcyn.tar.gz" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$tmp/orcyn.tar.gz" | cut -d' ' -f1)
fi
[ "$expected" = "$actual" ] || fail "checksum mismatch (expected $expected, got $actual); not installing"

tar xzf "$tmp/orcyn.tar.gz" -C "$tmp"
mkdir -p "$INSTALL_DIR"
mv "$tmp/orcyn" "$INSTALL_DIR/orcyn"
chmod 755 "$INSTALL_DIR/orcyn"

echo "Installed $("$INSTALL_DIR/orcyn" --version) to $INSTALL_DIR/orcyn"

# Add the install folder to PATH for future shells (once; idempotent).
path_line="export PATH=\"$INSTALL_DIR:\$PATH\""
case "${SHELL:-}" in
  */zsh)  rc="$HOME/.zshrc" ;;
  */bash) if [ "$(uname -s)" = Darwin ]; then rc="$HOME/.bash_profile"; else rc="$HOME/.bashrc"; fi ;;
  */fish) rc="$HOME/.config/fish/config.fish"; path_line="fish_add_path \"$INSTALL_DIR\"" ;;
  *)      rc="$HOME/.profile" ;;
esac

on_path=no
case ":$PATH:" in *":$INSTALL_DIR:"*) on_path=yes ;; esac

if [ "${ORCYN_NO_MODIFY_PATH:-}" = 1 ]; then
  [ "$on_path" = yes ] || { echo; echo "Add orcyn to your PATH:"; echo "  $path_line"; }
elif [ -f "$rc" ] && { grep -qF "$INSTALL_DIR" "$rc" || { [ "$INSTALL_DIR" = "$HOME/.orcyn/bin" ] && grep -qF '.orcyn/bin' "$rc"; }; }; then
  [ "$on_path" = yes ] || { echo; echo "orcyn is already in $rc. Open a new terminal (or run: . $rc)."; }
else
  mkdir -p "$(dirname "$rc")"
  printf '\n# orcyn CLI (added by https://orcyn.xyz/install.sh)\n%s\n' "$path_line" >> "$rc"
  echo "Added $INSTALL_DIR to PATH in $rc"
  [ "$on_path" = yes ] || { echo; echo "Open a new terminal, or run this to use orcyn right away:"; echo "  . $rc"; }
fi

echo
echo "Get started:"
echo "  orcyn login --api <API URL>"
echo "  orcyn --help"
