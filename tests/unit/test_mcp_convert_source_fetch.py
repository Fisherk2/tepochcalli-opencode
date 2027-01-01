"""W-02 (5-axis review): converter prefetch with per-hop SSRF guard (unit).

`convert_source` stops passing the raw URI to markitdown (blind automatic redirects):
own fetch with `requests` (`allow_redirects=False`,
`timeout=(10, 60)`) and per-hop SSRF revalidation — a redirect towards the
internal network raises `paths.VaultPathError` ⇒ `VALIDATION_ERROR` in the handler.

Cases with a local HTTP stub (`127.0.0.1`), seated over the REAL guard of
`paths._deny_internal_host` — the fixture only makes it permissive for
loopback, the only boundary of these tests (localhost is its job
here): a real guard denying `127.0.0.1` would make it impossible to prove on a
local machine the converter's PATH (internal-host denial itself
lives in `test_mcp_paths.py`):

* (a) redirect to an internal address ⇒ rejection BEFORE connecting to `_METADATA_URL` (which is
a constant, not a mounted server);
* (b) legitimate hop ⇒ converts (the `Response` reaches markitdown);
* (c) no response (timeout) ⇒ does not hang (a stub raising `requests.Timeout`).
"""

from __future__ import annotations

import http.server
import threading
from collections.abc import Iterator
from urllib.parse import urlsplit

import pytest
import requests
from tepochcalli_mcp import convert, paths

_CONTENT = b"linea de datos\notra linea\n"
"""Plain body the stub serves; markitdown reproduces it as-is (text/plain)."""

_METADATA_URL = "http://169.254.169.254/latest/meta-data"
"""Classic internal destination (cloud metadata): test constant, NEVER connected to."""

_LOCAL_HOSTS = ("127.0.0.1", "localhost")


class _SourceHandler(http.server.BaseHTTPRequestHandler):
    """Test server: `text/plain` corpus, or 302 → the case's constant."""

    redirect_to: str | None = None

    def do_GET(self) -> None:  # noqa: N802 (stdlib API name)
        """Serve a 302 (if the case configures a destination) or the plain corpus."""
        if type(self).redirect_to is not None:
            self.send_response(302)
            self.send_header("Location", type(self).redirect_to)
            self.end_headers()
        else:
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.send_header("Content-Length", str(len(_CONTENT)))
            self.end_headers()
            self.wfile.write(_CONTENT)

    def log_message(self, *args: object) -> None:
        """Silence: the stub's access log is not test output."""


def _make_server(redirect_to: str | None) -> http.server.HTTPServer:
    """Ephemeral server on 127.0.0.1 with the case's behaviour."""
    handler = type("Handler", (_SourceHandler,), {"redirect_to": redirect_to})
    server = http.server.HTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


@pytest.fixture()
def allow_localhost_guard(monkeypatch: pytest.MonkeyPatch) -> None:
    """Install the REAL `paths` guard, tolerating the stub's loopback (only here)."""
    real = paths._deny_internal_host

    def permissive_for_loopback(url: str) -> None:
        if urlsplit(url).hostname in _LOCAL_HOSTS:
            return
        real(url)

    monkeypatch.setattr(paths, "_deny_internal_host", permissive_for_loopback)


@pytest.fixture()
def plain_url(allow_localhost_guard: None) -> Iterator[str]:
    """Provide the base URL of a stub delivering `_CONTENT` as `text/plain`."""
    server = _make_server(None)
    try:
        yield f"http://127.0.0.1:{server.server_port}/paper.txt"
    finally:
        server.shutdown()
        server.server_close()


def test_a_redirect_to_an_internal_address_is_rejected_before_connecting(
    allow_localhost_guard: None,
) -> None:
    """(a) 127.0.0.1 → 302 → `169.254.169.254` ⇒ `VaultPathError`, validated per hop.

    The internal destination is a CONSTANT: if the guard ran AFTER the
    fetch (or only at hop 1), the test's write would attempt to connect. Per-hop
    guard = the edge's same criterion, applied to what the redirect RESOLVES.
    """
    server = _make_server(_METADATA_URL)
    try:
        url = f"http://127.0.0.1:{server.server_port}/start"
        with pytest.raises(paths.VaultPathError, match="169.254.169.254"):
            convert.convert_source(url)
    finally:
        server.shutdown()
        server.server_close()


def test_b_no_redirect_converts_the_body_via_the_response(plain_url: str) -> None:
    """(b) legitimate hop ⇒ the markdown carries the body and the traceable frontmatter."""
    markdown = convert.convert_source(plain_url)

    assert "linea de datos" in markdown
    assert "otra linea" in markdown
    assert markdown.startswith("---\nsource_uri: "), "the traceability frontmatter stays"
    assert "converted_at:" in markdown


def test_c_no_response_times_out_without_hanging(
    allow_localhost_guard: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    """(c) the timed-out fetch does not hang before a non-responding source."""

    def sleepy(*args: object, **kwargs: object) -> None:
        raise requests.exceptions.ConnectTimeout("sin respuesta (stub)")

    monkeypatch.setattr(convert.requests, "get", sleepy)
    with pytest.raises(requests.exceptions.ConnectTimeout):
        convert.convert_source("http://127.0.0.1/stubbed")
