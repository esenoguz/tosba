"""Loopback-only signed SES update publisher. Run one instance under systemd."""
import base64
import hashlib
import json
import os
import re
import secrets
import tempfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
from cryptography.hazmat.primitives.serialization import load_der_public_key

ROOT = Path("/var/lib/ses-updates")
LATEST = ROOT / "latest.json"
KEY = Path("/opt/ses-updates/update-key.der")
LIMIT = 40 * 1024 * 1024
VERSION = re.compile(r"(?:0|[1-9][0-9]{0,9})(?:\.(?:0|[1-9][0-9]{0,9})){2}")


def check(key, version, size, digest, signature):
    if not VERSION.fullmatch(version) or type(size) is not int or not 0 < size <= LIMIT:
        raise ValueError("version or size")
    if not re.fullmatch(r"[a-f0-9]{64}", digest) or len(signature) != 88:
        raise ValueError("digest or signature")
    raw = base64.b64decode(signature, validate=True)
    if len(raw) != 64 or base64.b64encode(raw).decode("ascii") != signature:
        raise ValueError("noncanonical signature")
    signed = f"SES-UPDATE-v1\n{version}\n{size}\n{digest}\n".encode("utf-8")
    key.verify(raw, signed)
    return tuple(map(int, version.split(".")))


def current(key):
    try:
        data = LATEST.read_bytes()
    except FileNotFoundError:
        return None, None
    item = json.loads(data)
    if not re.fullmatch(r"[a-f0-9]{48}\.exe", item["file"]):
        raise ValueError("invalid published file")
    version = check(key, item["version"], item["size"], item["sha256"], item["signature"])
    return version, item


def commit(stream, path):
    stream.flush()
    os.fchmod(stream.fileno(), 0o644)
    os.fsync(stream.fileno())
    os.replace(stream.name, path)
    directory = os.open(ROOT, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)


def encode(item):
    return (json.dumps(item, separators=(",", ":")) + "\n").encode("ascii")


class Publisher(BaseHTTPRequestHandler):
    timeout = 30

    def log_message(self, *args):
        # Never log caller-provided data, credentials, or publication URLs.
        pass

    def reply(self, status, body=b""):
        self.close_connection = True
        self.send_response(status)
        self.send_header("Connection", "close")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if body:
            self.wfile.write(body)

    def header(self, name):
        values = self.headers.get_all(name, [])
        if len(values) != 1:
            raise ValueError("missing or duplicate header")
        return values[0]

    def do_POST(self):
        if self.path != "/updates/publish":
            return self.reply(404)
        if "Transfer-Encoding" in self.headers or "Content-Encoding" in self.headers:
            return self.reply(400)
        try:
            length = self.header("Content-Length")
            if not re.fullmatch("[1-9][0-9]*", length):
                return self.reply(400)
            if len(length) > 8 or int(length) > LIMIT:
                return self.reply(413)
            size = int(length)
            version = self.header("X-SES-Version")
            digest = self.header("X-SES-SHA256")
            signature = self.header("X-SES-Signature")
            incoming = check(self.server.key, version, size, digest, signature)
        except ValueError:
            return self.reply(400)
        except InvalidSignature:
            return self.reply(403)

        # HTTPServer serializes requests, including the version check and both
        # renames. A corrupt existing manifest must never reset the version.
        try:
            previous, item = current(self.server.key)
        except (ValueError, TypeError, KeyError, OSError, InvalidSignature):
            return self.reply(500)
        if previous is not None and (
            incoming < previous or
            (incoming == previous and (size != item["size"] or digest != item["sha256"]))
        ):
            return self.reply(409)

        # Keep both names on the publication filesystem for atomic replacement.
        # The manifest becomes visible only after its executable is durable.
        with tempfile.TemporaryDirectory(dir=ROOT, prefix=".upload-") as staging:
            with open(Path(staging) / "binary", "xb") as output:
                sha = hashlib.sha256()
                remaining = size
                while remaining:
                    block = self.rfile.read(min(remaining, 128 * 1024))
                    if not block:
                        return self.reply(400)
                    sha.update(block)
                    output.write(block)
                    remaining -= len(block)
                if sha.hexdigest() != digest:
                    return self.reply(422)
                if incoming == previous:
                    # A retry after a lost HTTP response keeps the same URL.
                    path = ROOT / item["file"]
                    if not path.is_file() or path.stat().st_size != size:
                        commit(output, path)
                    return self.reply(200, encode(item))
                name = secrets.token_hex(24) + ".exe"
                commit(output, ROOT / name)
            item = dict(version=version, size=size, sha256=digest,
                        signature=signature, file=name)
            body = encode(item)
            with open(Path(staging) / "manifest", "xb") as output:
                output.write(body)
                commit(output, LATEST)
        self.reply(200, body)


if __name__ == "__main__":
    public = load_der_public_key(KEY.read_bytes())
    if not isinstance(public, Ed25519PublicKey):
        raise TypeError("Expected an Ed25519 update verification key")
    with HTTPServer(("127.0.0.1", 8499), Publisher) as server:
        server.key = public
        server.serve_forever()
