"""Tiny stdlib HTTP helper for the release drills (no SDK dependency, so the drills
also run against older server versions)."""

import json
import os
import ssl
import urllib.error
import urllib.request


class HttpError(Exception):
    def __init__(self, status, body):
        super().__init__(f"HTTP {status}: {body}")
        self.status = status
        self.body = body
        try:
            self.code = json.loads(body)["error"]["code"]
        except Exception:  # noqa: BLE001 - diagnostics only
            self.code = None


def call(base, method, path, key=None, body=None, admin=None, cafile=None, timeout=30):
    headers = {"Accept": "application/json"}
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    if key:
        headers["Authorization"] = f"Bearer {key}"
    if admin:
        headers["Authorization"] = f"Bearer {admin}"
    req = urllib.request.Request(base + path, data=data, headers=headers, method=method)
    cafile = cafile or os.environ.get("COGNIVEX_DRILL_CAFILE")
    ctx = ssl.create_default_context(cafile=cafile) if cafile else None
    try:
        with urllib.request.urlopen(req, timeout=timeout, context=ctx) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw else None)
    except urllib.error.HTTPError as e:
        raise HttpError(e.code, e.read().decode(errors="replace")) from None


def ok(base, method, path, key=None, body=None, **kw):
    return call(base, method, path, key=key, body=body, **kw)[1]


def admin_token():
    return os.environ["COGNIVEX_ADMIN_TOKEN"]


def check(cond, msg):
    if not cond:
        raise SystemExit(f"DRILL FAILED: {msg}")
