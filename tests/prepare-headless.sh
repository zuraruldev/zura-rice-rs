#!/usr/bin/env bash
# Optional Arch Linux test dependency. Never installs system packages.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target/headless
cd target/headless
pacman -Sp --print-format '%f %h' sway | while read -r file digest; do
    case $file in sway-[0-9]*|libliftoff-[0-9]*|wlroots[0-9]*|wlroots-[0-9]*) ;;
        *) echo "Additional test dependency needs manual review: $file" >&2; exit 1;;
    esac
    [[ $file != */* && $digest =~ ^[0-9a-f]{64}$ ]]
    if [[ ! -f $file ]]; then
        curl --proto '=https' --proto-redir '=https' --fail --silent --show-error --location \
            "https://geo.mirror.pkgbuild.com/extra/os/x86_64/$file" -o "$file"
    fi
    printf '%s  %s\n' "$digest" "$file" | sha256sum -c -
    bsdtar -xf "$file" usr
done
LD_LIBRARY_PATH="$PWD/usr/lib" usr/bin/sway --version
