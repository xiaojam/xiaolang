#!/usr/bin/env bash
set -euo pipefail

OS="$(uname -s)"
ARCH="$(uname -m)"
ASSET=""

if [ "$OS" = "Linux" ]; then
  ASSET="xiao-linux-amd64"
elif [ "$OS" = "Darwin" ]; then
  if [ "$ARCH" = "arm64" ]; then
    ASSET="xiao-darwin-arm64"
  else
    ASSET="xiao-darwin-amd64"
  fi
else
  echo "Unsupported OS: $OS"
  exit 1
fi

URL="https://github.com/xiaojam/xiaolang/releases/latest/download/${ASSET}"
echo "Downloading Xiaolang from ${URL}..."
curl -fsSL "$URL" -o /tmp/xiao
chmod +x /tmp/xiao
sudo mv /tmp/xiao /usr/local/bin/xiao
echo "Installed! Run 'xiao version' to verify."
