#!/usr/bin/env python3
import argparse
import functools
import hashlib
import http.server
import json
import os
from pathlib import Path
import shutil
import subprocess
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
CLIENT_URL = "/client"


def build(check=False, profile="release"):
    generator = shutil.which("wasm-bindgen")
    if not generator:
        raise SystemExit("Install wasm-bindgen-cli in the version of wasm-bindgen recorded in Cargo.lock.")
    subprocess.run(["rustup", "target", "add", "wasm32-unknown-unknown", "--toolchain", "1.95.0"], check=True)
    environment = dict(os.environ, CARGO_INCREMENTAL="0")
    command = ["cargo", "+1.95.0", "build", "-j2", "--profile", profile, "-p", "killer-web", "--target", "wasm32-unknown-unknown"]
    if check:
        command.extend(["--features", "platform-check"])
    subprocess.run(command, cwd=ROOT, env=environment, check=True)
    out = ROOT / ("web/checkpkg" if check else "web/pkg")
    subprocess.run([generator, str(ROOT / f"target/wasm32-unknown-unknown/{profile}/killer_web.wasm"), "--target", "web", "--out-dir", str(out)], check=True)
    optimizer = shutil.which("wasm-opt")
    if profile == "dist" and optimizer:
        wasm = out / "killer_web_bg.wasm"
        subprocess.run([optimizer, "-O3", "--all-features", str(wasm), "-o", str(wasm)], check=True)


def client_manifest(root):
    # the page only uses the sha256 to tell versions of a file apart, so it comes from the size and mtime
    files = []
    for path in sorted(p for p in root.rglob("*") if p.is_file() and not p.name.startswith(".")):
        stat = path.stat()
        name = path.relative_to(root).as_posix()
        version = hashlib.sha256(f"{name}|{stat.st_size}|{stat.st_mtime_ns}".encode()).hexdigest()
        files.append({"path": name, "size": stat.st_size, "sha256": version})
    return {"files": files}


def local_config(text, chronicle):
    # the address is absolute because the page compares it with the ones in its cache
    fields = {"clientUrl": f"location.origin+{json.dumps(CLIENT_URL)}", "chronicle": json.dumps(chronicle or "")}
    for field, value in fields.items():
        empty = f"{field}:''"
        if empty not in text:
            raise SystemExit(f"web/config.mjs has no empty field {field} to fill.")
        text = text.replace(empty, f"{field}:{value}")
    return text


class Handler(http.server.SimpleHTTPRequestHandler):
    client = None
    chronicle = None

    def end_headers(self):
        self.send_header("Cache-Control", "no-cache")
        self.send_header("X-Content-Type-Options", "nosniff")
        super().end_headers()

    def list_directory(self, path):
        self.send_error(404)
        return None

    def do_GET(self):
        path = unquote(urlsplit(self.path).path)
        if self.client and path == "/config.mjs":
            return self.send_bytes(local_config((ROOT / "web/config.mjs").read_text(encoding="utf-8"), self.chronicle).encode(), "text/javascript")
        if self.client and path == f"{CLIENT_URL}/manifest.json":
            return self.send_bytes(json.dumps(client_manifest(self.client), separators=(",", ":")).encode(), "application/json")
        if self.client and path.startswith(f"{CLIENT_URL}/"):
            return self.send_client_file(path[len(CLIENT_URL) + 1:])
        return super().do_GET()

    def send_bytes(self, body, content_type):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def send_client_file(self, name):
        target = (self.client / name).resolve()
        if self.client not in target.parents or not target.is_file():
            return self.send_error(404)
        size = target.stat().st_size
        start, end = 0, size - 1
        ranged = self.headers.get("Range")
        if ranged:
            try:
                first, last = ranged.removeprefix("bytes=").split("-", 1)
                start = int(first)
                end = min(int(last), size - 1) if last else size - 1
            except ValueError:
                return self.send_error(400)
            if start > end or start >= size:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.end_headers()
                return None
        self.send_response(206 if ranged else 200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(end - start + 1))
        if ranged:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        with open(target, "rb") as source:
            source.seek(start)
            left = end - start + 1
            while left > 0:
                block = source.read(min(left, 1 << 20))
                if not block:
                    break
                self.wfile.write(block)
                left -= len(block)
        return None

    def log_message(self, format, *args):
        if not self.path.startswith(f"{CLIENT_URL}/"):
            super().log_message(format, *args)


def main():
    parser = argparse.ArgumentParser(description="Builds and serves the local web client")
    parser.add_argument("command", choices=["build", "serve", "run", "check"])
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--profile", default="release", choices=["release", "dist"])
    parser.add_argument("--client", default=os.environ.get("KILLER_CLIENT_DIR"), help="client folder served to the page, which then does not ask for one")
    parser.add_argument("--chronicle", default=os.environ.get("KILLER_CHRONICLE"), choices=["c4", "interlude", "h5"], help="chronicle of the files of --client")
    args = parser.parse_args()
    if args.command in ("build", "run", "check"):
        build(args.command == "check", args.profile)
    if args.command == "check":
        print("Open /check.html on the local server to check synthetic files in the worker.")
    if args.command in ("serve", "run"):
        if args.client:
            Handler.client = Path(args.client).resolve()
            Handler.chronicle = args.chronicle
            if not (Handler.client / "system").is_dir():
                raise SystemExit(f"{Handler.client} is not a client folder (system/ is missing).")
            print(f"Client: {Handler.client} ({args.chronicle or 'chronicle detected from the files'})", flush=True)
        handler = functools.partial(Handler, directory=str(ROOT / "web"))
        with http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler) as server:
            print(f"Killer web: http://127.0.0.1:{args.port}", flush=True)
            server.serve_forever()


if __name__ == "__main__":
    main()
