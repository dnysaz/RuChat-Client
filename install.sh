#!/usr/bin/env bash
# Build & install the RuChat client into ${PREFIX:-$HOME/.local/bin}
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local/bin}"

if [[ ! -f Cargo.toml || ! -d client ]]; then
    echo "run this from the repository root" >&2
    exit 1
fi

echo "==> building release"
cargo build --release --locked

echo "==> installing -> ${PREFIX}/ruchat-client"
install -d "${PREFIX}"
install -m 0755 target/release/ruchat-client "${PREFIX}/ruchat-client"

echo
echo "done. run: ruchat-client"
case ":${PATH}:" in
    *":${PREFIX}:"*) ;;
    *) echo "note: add ${PREFIX} to your PATH if it is not there yet." ;;
esac
