#!/usr/bin/env python3
"""Checks that updater signatures were made with the key the app trusts.

Usage: check-updater-signature.py <public key> <file.sig>...

<public key> is `plugins.updater.pubkey` from src-tauri/tauri.conf.json; each
<file.sig> is what `tauri build` writes next to an updater package. Both are
minisign files in base64: after the comment line comes 2 bytes of algorithm,
then the 8-byte id of the key. A signature made with another key (a
TAURI_SIGNING_PRIVATE_KEY that does not match) would be refused by every
installed copy: better to stop the release here.
"""

import base64
import sys


def key_id(text: str) -> str:
    line = base64.b64decode(text).decode().splitlines()[1]
    return base64.b64decode(line)[2:10].hex()


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    trusted = key_id(sys.argv[1])
    failed = False
    for path in sys.argv[2:]:
        with open(path, encoding="ascii") as file:
            signed = key_id(file.read().strip())
        if signed == trusted:
            print(f"{path}: signed by key {signed}")
        else:
            print(
                f"::error::{path} is signed by key {signed}, the app trusts {trusted}: "
                "TAURI_SIGNING_PRIVATE_KEY does not match plugins.updater.pubkey"
            )
            failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
