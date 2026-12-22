#!/usr/bin/env python3
"""Downloads the Windows setup program of a public release and checks it like Onset's updater:
the manifest must be signed with the release key in crates/inflect-update/src/lib.rs, and the
file must have the size and SHA-256 in that manifest.

Usage: get-setup.py <nightly | v1.2.3> <folder>     (needs OpenSSL 3 as `openssl` on PATH)

Writes Onset-Setup.exe and setup.json, which says what was downloaded.
"""

from __future__ import annotations

import base64
import hashlib
import json
import re
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
# The fixed bytes in front of a 32-byte Ed25519 public key in DER form.
ED25519_DER = bytes.fromhex("302a300506032b6570032100")


def get(url: str) -> bytes:
    print(f"get {url}", flush=True)
    with urllib.request.urlopen(url, timeout=120) as answer:
        return answer.read()


def of_the_updater(name: str) -> str:
    """A constant of Onset's updater, so that both go by the same address and key."""
    source = (REPO / "crates/inflect-update/src/lib.rs").read_text(encoding="utf-8")
    found = re.search(rf'const {name}: &str =\s*"([^"]+)"', source)
    if found is None:
        sys.exit(f"no {name} in crates/inflect-update/src/lib.rs")
    return found[1]


def signature_is_good(manifest: bytes, signature: bytes) -> bool:
    key = base64.b64decode(of_the_updater("RELEASE_PUBLIC_KEY_B64"))
    with tempfile.TemporaryDirectory() as tmp:
        files = {"key": ED25519_DER + key, "msg": manifest, "sig": base64.b64decode(signature)}
        for name, data in files.items():
            (Path(tmp) / name).write_bytes(data)
        done = subprocess.run(
            ["openssl", "pkeyutl", "-verify", "-pubin", "-keyform", "DER", "-inkey", "key",
             "-rawin", "-in", "msg", "-sigfile", "sig"],
            cwd=tmp, capture_output=True, text=True,
        )
    print(f"openssl: {done.stdout.strip()} {done.stderr.strip()}", flush=True)
    return done.returncode == 0


def main() -> None:
    tag, folder = sys.argv[1], Path(sys.argv[2])
    if tag != "nightly" and not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        sys.exit(f"not a release tag: {tag!r}")
    releases = of_the_updater("ALLOWED_ASSET_URL_PREFIX")
    base = f"{releases}{tag}/onset-{'nightly' if tag == 'nightly' else 'stable'}.json"
    raw = get(base)
    if not signature_is_good(raw, get(base + ".sig")):
        sys.exit("the manifest is not signed with Onset's release key")
    manifest = json.loads(raw)
    asset = manifest["assets"].get("windows-x64")
    if asset is None:
        sys.exit(f"release {tag} has no Windows setup program")
    if not asset["url"].startswith(releases):
        sys.exit(f"the manifest names another address: {asset['url']}")
    data = get(asset["url"])
    digest = hashlib.sha256(data).hexdigest()
    if (len(data), digest) != (asset["size"], asset["sha256"]):
        sys.exit(f"the setup program is not the signed one: {len(data)} bytes, {digest}")
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "Onset-Setup.exe").write_bytes(data)
    about = {
        "source": f"release {tag}, signature and SHA-256 checked",
        "version": manifest["version"], "commit": manifest["commit"], "sha256": digest,
    }
    (folder / "setup.json").write_text(json.dumps(about, indent=1) + "\n", encoding="utf-8")
    print(json.dumps(about, indent=1))


if __name__ == "__main__":
    main()
