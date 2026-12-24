#!/usr/bin/env python3
"""Signs a Windows installer so that an installed Pulse will run it.

The installer has no Windows code signature, so Pulse verifies an Ed25519
signature made with the same key the Mac's updates are signed with. What is
signed is not the file but a short statement naming the version, the file, its
length and its SHA-256 (core/crates/pulse-shell/src/update_install.rs and
Docs/windows-packaging.md), written beside the installer as
`<installer>.ed25519`.

Usage:
    SPARKLE_PRIVATE_KEY=... windows-update-sign.py <version> <installer>
        [--public-key <file>]

The key is the value of the SPARKLE_PRIVATE_KEY secret, as `generate_keys -x`
exports it: base64 of the 32-byte seed, or of the older 96-byte form. It is
read from the environment only and never printed. The public key defaults to
Scripts/sparkle-public-key.txt; the script stops if the two do not belong
together.

Only the standard library is used, so nothing is downloaded. The Ed25519
arithmetic follows RFC 8032, section 6. It is not constant time, which is
acceptable on a CI machine that runs nothing else.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

p = 2**255 - 19
q = 2**252 + 27742317777372353535851937790883648493
d = -121665 * pow(121666, p - 2, p) % p
root_of_minus_one = pow(2, (p - 1) // 4, p)

Point = tuple


def add(a: Point, b: Point) -> Point:
    A = (a[1] - a[0]) * (b[1] - b[0]) % p
    B = (a[1] + a[0]) * (b[1] + b[0]) % p
    C = 2 * a[3] * b[3] * d % p
    D = 2 * a[2] * b[2] % p
    E, F, G, H = B - A, D - C, D + C, B + A
    return (E * F % p, G * H % p, F * G % p, E * H % p)


def multiply(n: int, point: Point) -> Point:
    total = (0, 1, 1, 0)
    while n:
        if n & 1:
            total = add(total, point)
        point = add(point, point)
        n >>= 1
    return total


def encode(point: Point) -> bytes:
    inverse = pow(point[2], p - 2, p)
    x, y = point[0] * inverse % p, point[1] * inverse % p
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


def base_point() -> Point:
    y = 4 * pow(5, p - 2, p) % p
    x2 = (y * y - 1) * pow(d * y * y + 1, p - 2, p) % p
    x = pow(x2, (p + 3) // 8, p)
    if (x * x - x2) % p:
        x = x * root_of_minus_one % p
    if x & 1:
        x = p - x
    return (x, y, 1, x * y % p)


G = base_point()


def number(data: bytes) -> int:
    return int.from_bytes(data, "little")


def keys(secret: bytes) -> tuple[int, bytes]:
    """The scalar and the prefix."""
    if len(secret) == 32:
        expanded = hashlib.sha512(secret).digest()
        scalar = number(expanded[:32])
        scalar &= (1 << 254) - 8
        scalar |= 1 << 254
        return scalar, expanded[32:]
    if len(secret) == 96:
        return number(secret[:32]), secret[32:64]
    sys.exit("SPARKLE_PRIVATE_KEY is not a key this script knows.")


def sign(secret: bytes, message: bytes) -> tuple[bytes, bytes]:
    """The public key and the signature."""
    scalar, prefix = keys(secret)
    public = encode(multiply(scalar, G))
    r = number(hashlib.sha512(prefix + message).digest()) % q
    encoded_r = encode(multiply(r, G))
    h = number(hashlib.sha512(encoded_r + public + message).digest()) % q
    s = (r + h * scalar) % q
    return public, encoded_r + s.to_bytes(32, "little")


def statement(version: str, installer: Path) -> bytes:
    digest = hashlib.sha256()
    size = 0
    with installer.open("rb") as file:
        while part := file.read(1 << 20):
            digest.update(part)
            size += len(part)
    return (
        "Pulse for Windows update\n"
        f"version {version}\n"
        f"file {installer.name}\n"
        f"size {size}\n"
        f"sha256 {digest.hexdigest()}\n"
    ).encode()


def main() -> None:
    arguments = sys.argv[1:]
    public_file = ROOT / "Scripts/sparkle-public-key.txt"
    if "--public-key" in arguments:
        at = arguments.index("--public-key")
        public_file = Path(arguments[at + 1])
        del arguments[at : at + 2]
    if len(arguments) != 2:
        sys.exit(__doc__)
    version, installer = arguments[0], Path(arguments[1])

    expected = f"Pulse-Windows-{version}-x64-Setup.exe"
    if installer.name != expected:
        sys.exit(f"The installer of {version} is named {expected}, not {installer.name}.")
    try:
        secret = base64.b64decode(os.environ.get("SPARKLE_PRIVATE_KEY", "").strip(), validate=True)
    except binascii.Error:
        sys.exit("SPARKLE_PRIVATE_KEY is not base64.")

    public, signature = sign(secret, statement(version, installer))
    if public != base64.b64decode(public_file.read_text().strip()):
        sys.exit("The private key does not belong to the public key Pulse carries.")
    output = installer.with_name(installer.name + ".ed25519")
    output.write_bytes(base64.b64encode(signature) + b"\n")
    print(f"Signed {installer.name}")


if __name__ == "__main__":
    main()
