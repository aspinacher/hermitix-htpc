#!/usr/bin/env python3
"""Hermitix 原型预览服务器（开发用）：http.server + 禁缓存头。

为什么不用 python -m http.server：默认不带 Cache-Control，浏览器会缓存
index.html，改了原型后用户端看不到更新（本会话实测复现）。本服务对每个响应
发 no-store，保证每次加载都取最新文件。
"""
import http.server
import socketserver
import sys

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8791


class NoCacheHandler(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cache-Control", "no-store, no-cache, must-revalidate")
        self.send_header("Pragma", "no-cache")
        self.send_header("Expires", "0")
        super().end_headers()

    def end_headers_keepalive(self):  # py<3.11 兼容（老版本无此方法则不影响）
        pass


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True


if __name__ == "__main__":
    with Server(("127.0.0.1", PORT), NoCacheHandler) as httpd:
        print(f"serving on http://127.0.0.1:{PORT} (no-store)")
        httpd.serve_forever()
