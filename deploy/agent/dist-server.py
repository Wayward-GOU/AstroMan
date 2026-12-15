#!/usr/bin/env python3
"""AstroMan 通用压测包轻量下载服务（仅 Python 标准库，兼容 Python 3.6+，无需 nginx）。

只暴露 /api/version/download/<文件名>（兼容 /download/<文件名> 与 /<文件名>），
从 --dir（默认 /app/astroman）读取白名单类型文件；拒绝目录列表、隐藏文件、
符号链接、路径穿越，以及 relay.json / *.key / *.crt / data/ 等敏感文件。
"""

import argparse
import logging
import os
import signal
import sys
from email.utils import formatdate
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from socketserver import ThreadingMixIn
from typing import Optional, Tuple
from urllib.parse import unquote, urlsplit

logger = logging.getLogger("astroman-dist")

DOWNLOAD_PREFIXES = ("/api/version/download/", "/download/")
ALLOWED_SUFFIXES = (
    ".tar.gz",
    ".tar",
    ".tgz",
    ".zip",
    ".gz",
    ".sha256",
    ".txt",
    ".md",
    ".sh",
    ".bat",
    ".cmd",
    ".ps1",
    ".exe",
    ".msi",
    ".dmg",
    ".pkg",
)
ALLOWED_EXACT = {"manifest.json"}
CONTENT_TYPES = {
    ".tar.gz": "application/gzip",
    ".tgz": "application/gzip",
    ".gz": "application/gzip",
    ".tar": "application/x-tar",
    ".zip": "application/zip",
    ".sha256": "text/plain; charset=utf-8",
    ".txt": "text/plain; charset=utf-8",
    ".md": "text/plain; charset=utf-8",
    ".sh": "text/x-shellscript; charset=utf-8",
    ".bat": "text/plain; charset=utf-8",
    ".cmd": "text/plain; charset=utf-8",
    ".ps1": "text/plain; charset=utf-8",
    ".exe": "application/octet-stream",
    ".msi": "application/octet-stream",
    ".dmg": "application/octet-stream",
    ".pkg": "application/octet-stream",
    ".json": "application/json; charset=utf-8",
}
SORTED_SUFFIXES = sorted(
    (suffix for suffix in CONTENT_TYPES if suffix != ".json"), key=len, reverse=True
)
CHUNK_SIZE = 64 * 1024


class ThreadingHTTPServer(ThreadingMixIn, HTTPServer):
    """兼容 Python 3.6：标准库 3.7 才提供 http.server.ThreadingHTTPServer。"""

    daemon_threads = True
    allow_reuse_address = True


class DistServer(ThreadingHTTPServer):
    def __init__(self, addr, handler, root_dir: Path):
        self.root_dir = root_dir.resolve()
        super().__init__(addr, handler)


def content_type_for(name: str) -> str:
    if name == "manifest.json":
        return CONTENT_TYPES[".json"]
    for suffix in SORTED_SUFFIXES:
        if name.endswith(suffix):
            return CONTENT_TYPES[suffix]
    return "application/octet-stream"


class DistHandler(BaseHTTPRequestHandler):
    server_version = "AstroManDist/1.1"
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args) -> None:
        logger.info("%s %s", self.client_address[0], fmt % args)

    def _send_text(
        self,
        status: HTTPStatus,
        text: str,
        extra_headers: Optional[dict] = None,
    ) -> None:
        body = (text + "\n").encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        if extra_headers:
            for key, value in extra_headers.items():
                self.send_header(key, value)
        self.end_headers()
        if self.command != "HEAD":
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

    def _extract_filename(self) -> Optional[str]:
        raw_path = urlsplit(self.path).path
        path = unquote(raw_path)
        for prefix in DOWNLOAD_PREFIXES:
            if path.startswith(prefix):
                name = path[len(prefix) :]
                break
        else:
            name = path.lstrip("/")
        if not name or len(name) > 255:
            return None
        if "/" in name or "\\" in name or "\x00" in name:
            return None
        if name in (".", "..") or name.startswith(".") or name != os.path.basename(name):
            return None
        if name not in ALLOWED_EXACT and not name.endswith(ALLOWED_SUFFIXES):
            return None
        root = self.server.root_dir
        candidate = root / name
        # 拒绝符号链接，避免目录内链接指向 relay.json / relay.key 等文件
        if candidate.is_symlink() or not candidate.is_file():
            return None
        try:
            resolved = candidate.resolve(strict=True)
        except OSError:
            return None
        if resolved.parent != root:
            return None
        return str(resolved)

    @staticmethod
    def _parse_range(header: str, size: int) -> Optional[Tuple[int, int]]:
        if not header.startswith("bytes="):
            return None
        spec = header[len("bytes=") :].split(",")[0].strip()
        if "-" not in spec:
            return None
        start_text, end_text = spec.split("-", 1)
        try:
            if start_text == "":
                suffix = int(end_text)
                if suffix <= 0:
                    return None
                start = max(0, size - suffix)
                end = size - 1
            else:
                start = int(start_text)
                end = int(end_text) if end_text else size - 1
        except ValueError:
            return None
        if start < 0 or end < start or start >= size:
            return None
        return start, min(end, size - 1)

    def _handle(self) -> None:
        path = urlsplit(self.path).path
        if path == "/healthz":
            self._send_text(HTTPStatus.OK, "ok")
            return
        if path in ("", "/"):
            self._send_text(
                HTTPStatus.OK,
                "AstroMan agent download server. Use /api/version/download/<filename>",
            )
            return
        if self.command not in ("GET", "HEAD"):
            self._send_text(
                HTTPStatus.METHOD_NOT_ALLOWED,
                "Method Not Allowed",
                {"Allow": "GET, HEAD"},
            )
            return
        file_path = self._extract_filename()
        if file_path is None:
            self._send_text(HTTPStatus.NOT_FOUND, "Not Found")
            return
        try:
            stat = os.stat(file_path)
        except OSError:
            self._send_text(HTTPStatus.NOT_FOUND, "Not Found")
            return
        size = stat.st_size
        name = os.path.basename(file_path)
        content_type = content_type_for(name)

        start, end, status = 0, size - 1, HTTPStatus.OK
        range_header = self.headers.get("Range")
        if range_header and size > 0:
            parsed = self._parse_range(range_header, size)
            if parsed is None:
                self.send_response(HTTPStatus.REQUESTED_RANGE_NOT_SATISFIABLE)
                self.send_header("Content-Range", "bytes */%d" % size)
                self.send_header("Content-Length", "0")
                self.send_header("Accept-Ranges", "bytes")
                self.send_header("X-Content-Type-Options", "nosniff")
                self.end_headers()
                return
            start, end = parsed
            status = HTTPStatus.PARTIAL_CONTENT

        length = 0 if size == 0 else end - start + 1
        safe_name = name.replace('"', "").replace("\\", "_").replace("\r", "").replace("\n", "")
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Disposition", 'attachment; filename="%s"' % safe_name)
        self.send_header("Content-Length", str(length))
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Last-Modified", formatdate(stat.st_mtime, usegmt=True))
        self.send_header("Cache-Control", "no-cache")
        self.send_header("X-Content-Type-Options", "nosniff")
        if status == HTTPStatus.PARTIAL_CONTENT:
            self.send_header("Content-Range", "bytes %d-%d/%d" % (start, end, size))
        self.end_headers()
        if self.command == "HEAD" or length == 0:
            return
        try:
            with open(file_path, "rb") as handle:
                handle.seek(start)
                remaining = length
                while remaining > 0:
                    chunk = handle.read(min(CHUNK_SIZE, remaining))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    remaining -= len(chunk)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_GET(self) -> None:
        self._handle()

    def do_HEAD(self) -> None:
        self._handle()

    def do_POST(self) -> None:
        self._send_text(
            HTTPStatus.METHOD_NOT_ALLOWED,
            "Method Not Allowed",
            {"Allow": "GET, HEAD"},
        )

    do_PUT = do_DELETE = do_PATCH = do_POST


def main() -> int:
    parser = argparse.ArgumentParser(description="AstroMan 通用压测包轻量下载服务")
    parser.add_argument(
        "--dir",
        default=os.environ.get("ASTROMAN_DIST_DIR", "/app/astroman"),
        help="分发文件所在目录（默认 /app/astroman）",
    )
    parser.add_argument(
        "--host",
        default=os.environ.get("ASTROMAN_DIST_HOST", "0.0.0.0"),
        help="监听地址（默认 0.0.0.0）",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=int(os.environ.get("ASTROMAN_DIST_PORT", "18765")),
        help="监听端口（默认 18765，不常用端口，避免与 8000/8080 等冲突）",
    )
    args = parser.parse_args()

    root_dir = Path(args.dir).expanduser()
    if not root_dir.is_dir():
        print("错误：分发目录不存在或不是目录：%s" % root_dir, file=sys.stderr)
        return 2
    root_dir = root_dir.resolve()

    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s %(levelname)s %(message)s",
    )
    try:
        server = DistServer((args.host, args.port), DistHandler, root_dir)
    except OSError as exc:
        print(
            "错误：监听 %s:%s 失败：%s" % (args.host, args.port, exc),
            file=sys.stderr,
        )
        return 2

    def _stop(_signum, _frame) -> None:
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, _stop)
    signal.signal(signal.SIGINT, _stop)

    logger.info("AstroMan 下载服务已启动：http://%s:%s/", args.host, args.port)
    logger.info("分发目录：%s", root_dir)
    logger.info(
        "示例地址：http://<服务器IP>:%s/api/version/download/start-agent.sh", args.port
    )
    try:
        server.serve_forever(poll_interval=0.5)
    except KeyboardInterrupt:
        logger.info("收到退出信号，下载服务已停止")
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
