#!/usr/bin/env python3
"""Sign or verify an Arc Debian package using an OpenPGP release key."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile


def verify(package, signature, public_key, fingerprint):
    with tempfile.TemporaryDirectory(prefix="arc-release-keyring-") as keyring:
        gpg = ["gpg", "--no-options", "--batch", "--homedir", keyring,
               "--no-auto-key-retrieve", "--no-auto-key-import"]
        subprocess.run([*gpg, "--import", public_key], check=True)
        status = subprocess.run(
            [*gpg, "--status-fd", "1", "--verify", signature, package],
            check=True, stdout=subprocess.PIPE, text=True,
        ).stdout

    signers = []
    for line in status.splitlines():
        fields = line.split()
        if len(fields) < 2 or fields[0] != "[GNUPG:]":
            continue
        if fields[1] in {"EXPKEYSIG", "EXPSIG", "REVKEYSIG", "BADSIG", "ERRSIG"}:
            raise ValueError(f"GnuPG rejected the release signature ({fields[1]})")
        if fields[1] == "VALIDSIG":
            if len(fields) != 12 or fields[10] != "00":
                raise ValueError("A binary-document signature is required")
            signers.append(fields[11])
    if signers != [fingerprint]:
        raise ValueError("The signature must match the expected release key fingerprint")


def sign(package, signature, public_key, fingerprint):
    if signature.exists():
        raise FileExistsError(signature)
    with tempfile.TemporaryDirectory(prefix=".arc-signature-", dir=package.parent) as stage:
        candidate = Path(stage) / "signature.asc"
        subprocess.run(
            ["gpg", "--no-options", "--local-user", fingerprint, "--armor",
             "--no-textmode", "--output", candidate, "--detach-sign", package],
            check=True,
        )
        verify(package, candidate, public_key, fingerprint)
        os.link(candidate, signature)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("sign", "verify"))
    parser.add_argument("package", type=Path)
    parser.add_argument("--public-key", type=Path, required=True)
    parser.add_argument("--fingerprint", required=True, help="Trusted primary key fingerprint")
    args = parser.parse_args()
    fingerprint = args.fingerprint.upper()
    if not re.fullmatch(r"[0-9A-F]{40}|[0-9A-F]{64}", fingerprint):
        parser.error("Provide the complete release key fingerprint")
    try:
        package = args.package.resolve(strict=True)
        public_key = args.public_key.resolve(strict=True)
        if not package.is_file() or package.suffix != ".deb":
            parser.error("Provide a Debian package file ending in .deb")
        signature = package.with_name(f"{package.name}.asc")
        operation = sign if args.action == "sign" else verify
        operation(package, signature, public_key, fingerprint)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Arc package {args.action} failed. {error}\n")
    print(f"Verified signature for {package.name} with {fingerprint}")


if __name__ == "__main__":
    main()
