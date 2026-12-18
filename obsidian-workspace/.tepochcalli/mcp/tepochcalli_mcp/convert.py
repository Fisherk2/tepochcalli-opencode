"""Conversion of external sources to Markdown with markitdown IN-PROCESS (D-b, T5).

Anchored against the INSTALLED package (`markitdown==0.1.10`, source-driven, not from
memory): `MarkItDown().convert(source: str | requests.Response | Path |
BinaryIO, *, stream_info=None, **kwargs) -> DocumentConverterResult` — in
0.1.10 the active result field is `result.markdown` (`text_content` is
soft-deprecated in its own docstring). No subprocess and no MCP client
(plan §2 D-b decision): the SAME library in the SAME venv, zero additional
cost over D18.

This module IS infrastructure (it imports `markitdown`, a forbidden root for the
domain and for `tools.*` — architecture test): it is consumed ONLY by the
composition root (`server.py`) via the `_convert_seam` seam.
`tools/add_source.py` NEVER imports it — the plan §5 `TOOLS → CONV` deviation is
documented in that handler's docstring.

The resulting markdown is wrapped with the traceability frontmatter of
spec-markitdown §Contract (`source_uri`, `converted_at`): it is what makes
citable a document whose offsets are unreliable. `source_uri` goes quoted
as a JSON string (URI with `:`/spaces ⇒ valid YAML). Tests assert
ONLY the presence of `converted_at`, never its value (G1 rule: zero
time-dependent assertions).

**W-02 (5-axis review): own prefetch of `http(s)`.** The raw URI no longer goes
directly to markitdown (which today blindly follows automatic redirects):
`convert_source` fetches with `requests` (`allow_redirects=False`,
`timeout=(10, 60)`) and re-validates SSRF on EACH hop — the edge guard covers the
incoming URI, but a redirect response could jump into the internal network.
Hops: max 5, http/s schemes only; each hop approved, the body is downloaded with
the byte cap (105 MB ≈ the `convert_base64` envelope) and delivered to
markitdown as a `Response` (`_markitdown.py:311`). **S1 (rebinding):** the
hostname is resolved ONCE per hop with the same guard channel and the
connection is pinned to THAT IP (original Host/SNI) — the second resolution
`requests` used to make was the rebinding window. No new dependency:
`requests` ALREADY travels inside markitdown (R1/ADR-011).
"""

from __future__ import annotations

import io
import ipaddress
import json
from datetime import UTC, datetime
from pathlib import Path
from typing import Final
from urllib.parse import urljoin, urlsplit, urlunsplit

import requests
from markitdown import MarkItDown, PdfLimits, ResourceLimitExceeded, StreamInfo
from markitdown._exceptions import UnsupportedFormatException
from tepochcalli_flow.config import ExtractionConfig, load_config

from tepochcalli_mcp import formats, paths
from tepochcalli_mcp.paths import redact_uri

_MAX_REDIRECT_HOPS: Final = 5
"""Redirect hops the converter follows: more than 5 is a loop, not a source."""

_MAX_RESPONSE_BYTES: Final = 105_000_000
"""Cap of the downloaded body (W-02/W-08): ~100 MB ≡ the 140M-char base64 envelope."""

_FETCH_TIMEOUT: Final = (10.0, 60.0)
"""W-02 prefetch timeout: (connect 10 s, read between packets 60 s)."""

PDF_MAX_CHARS_PER_PAGE: Final = 100_000
"""Internal per-page quota of the pin — NOT configurable (outside `[extraction]`)."""


def _pdf_limits(extraction: ExtractionConfig) -> PdfLimits:
    """Effective `PdfLimits`: `max_input_bytes` FOLLOWS the configured `max_file_bytes`.

    Same pattern as `parsers` (each package builds its own; without importing
    the engine flow from here): the pin's input guard (128 MiB) never
    binds below a user-raised cap.
    """
    return PdfLimits(
        max_input_bytes=extraction.max_file_bytes,
        max_chars_per_page=PDF_MAX_CHARS_PER_PAGE,
        max_total_chars=extraction.max_total_chars,
        max_output_chars=extraction.max_output_chars,
    )


_PDF_LIMITS: Final = _pdf_limits(ExtractionConfig())
"""Default engine quotas (no `[extraction]` in the TOML)."""


class ExtractionLimitError(Exception):
    """A `PdfLimits` quota bound on conversion: `limit_kind` + effective value.

    Crosses the worker seam as `LIMIT:<kind>:<chars>` and the handler maps it
    to an honest `VALIDATION_ERROR` (`errors.extraction_limit_from`) —
    never to `SOURCE_UNREACHABLE`. The mapped literals are the pin's real ones
    (`markitdown/_pdf_limits.py` 0.1.10).
    """

    def __init__(self, limit_kind: str | None, limit_chars: int | None) -> None:
        """Fix the closed `limit_kind` of the quota; `limit_chars` its effective value."""
        super().__init__(f"límite de extracción superado: {limit_kind} ({limit_chars})")
        self.limit_kind = limit_kind
        self.limit_chars = limit_chars


def _limit_from_message(message: str, extraction: ExtractionConfig) -> ExtractionLimitError:
    """Translate the pin's `ResourceLimitExceeded` to this layer's typed exception."""
    if "PDF total character limit exceeded" in message:
        return ExtractionLimitError("pdf_total_chars", extraction.max_total_chars)
    if "PDF output character limit exceeded" in message:
        return ExtractionLimitError("pdf_output_chars", extraction.max_output_chars)
    if "PDF per-page character limit exceeded" in message:
        return ExtractionLimitError("pdf_per_page_chars", PDF_MAX_CHARS_PER_PAGE)
    if "PDF input byte limit exceeded" in message:
        return ExtractionLimitError("pdf_input_bytes", extraction.max_file_bytes)
    return ExtractionLimitError(None, None)


def _extraction_for(vault_root: Path | None) -> ExtractionConfig:
    """Effective limits: `load_config(vault_root)` (never raises) or defaults with no vault."""
    return load_config(vault_root).extraction if vault_root is not None else ExtractionConfig()


class _PinnedIPAdapter(requests.adapters.HTTPAdapter):
    """TLS adapter that verifies against the original hostname despite connecting to the fixed IP.

    S1 (rebinding): the connection goes to the URL's literal IP; `server_hostname`
    descends to urllib3's `HTTPSConnection` (2.8) so SNI and certificate
    verification keep using the original hostname — without this an https cert would be
    checked against the IP and would always fail.
    """

    def __init__(self, hostname: str) -> None:
        super().__init__()
        self.poolmanager.connection_pool_kw["server_hostname"] = hostname


def _pin_resolved_ip(url: str) -> tuple[str, str, dict[str, str]] | None:
    """Resolve the host ONCE and returns (literal_ip, pinned_url, headers) (S1).

    DNS rebinding: the guard judges ITS resolution, but `requests` resolved
    AGAIN on connect — a second DNS response could point into the internal
    network. Here it resolves with the SAME guard channel
    (`paths._resolve_addresses`), re-judges each IP with
    `paths._is_internal_address` and pins the connection to the first with the
    original Host. Already-literal, absent host or empty DNS ⇒ None (requests
    connects as-is, as today).
    """
    parts = urlsplit(url)
    host = parts.hostname or ""
    netloc = parts.netloc
    idx, width = netloc.rfind(f"[{host}]"), len(host) + 2
    if idx < 0:
        idx, width = netloc.rfind(host), len(host)
    if not host or idx < 0:
        return None
    try:
        ipaddress.ip_address(host)  # already literal: DNS does not intervene, no rebinding
        return None
    except ValueError:
        pass
    addresses = paths._resolve_addresses(host)
    for address in addresses:
        if paths._is_internal_address(address):
            raise ValueError(
                f"URI no aceptable: {redact_uri(url)!r} resuelve a una dirección de red interna"
            )
    if not addresses:
        return None  # unresolvable: requests will fail on its own, as today
    literal = f"[{addresses[0]}]" if addresses[0].version == 6 else str(addresses[0])
    pinned_url = urlunsplit(
        (parts.scheme, literal + netloc[idx + width :], parts.path, parts.query, parts.fragment)
    )
    return literal, pinned_url, {"Host": netloc[idx:]}


def _fetch_via(url: str, pinned: tuple[str, str, dict[str, str]] | None) -> requests.Response:
    """GET of the hop: with `pinned`, connects to the fixed IP with the original Host (S1).

    On https the `_PinnedIPAdapter` adapter restores server_hostname from the
    original hostname; on http the Host header suffices. With empty headers none are
    passed: `requests` puts its own.
    """
    if pinned is None:
        return requests.get(url, allow_redirects=False, timeout=_FETCH_TIMEOUT, stream=True)
    literal, pinned_url, headers = pinned
    if urlsplit(pinned_url).scheme == "https":
        session = requests.Session()
        try:
            session.mount(f"https://{literal}", _PinnedIPAdapter(urlsplit(url).hostname or ""))
            return session.get(
                pinned_url,
                headers=headers,
                allow_redirects=False,
                timeout=_FETCH_TIMEOUT,
                stream=True,
            )
        finally:
            session.close()
    return requests.get(
        pinned_url, headers=headers, allow_redirects=False, timeout=_FETCH_TIMEOUT, stream=True
    )


def convert_source(uri: str, *, vault_root: Path | None = None) -> str:
    """Convert `uri` (http(s)/file) to Markdown with traceability frontmatter.

    Any failure —network, unsupported format, unreadable file— rises as a
    markitdown exception: the `add_source` handler maps it to
    `SOURCE_UNREACHABLE` and the traceback stays in the server stderr log,
    never in the payload (spec-mcp-server §Error handling). SSRF rejections
    of a redirect rise as `paths.VaultPathError` — the handler maps them
    to `VALIDATION_ERROR` with the SAME message as the edge guard.
    Phase 2 review (axis 4): the frontmatter is redacted with
    `paths.redact_uri` — credentials in the URI (userinfo/secret query)
    are never persisted quoted in the vault.
    """
    source: str | requests.Response
    scheme = urlsplit(uri).scheme
    source = _fetch_http(uri) if scheme in ("http", "https") else uri
    extraction = _extraction_for(vault_root)
    try:
        markdown = MarkItDown(pdf_limits=_pdf_limits(extraction)).convert(source).markdown
    except ResourceLimitExceeded as exc:
        raise _limit_from_message(str(exc), extraction) from exc
    redacted = json.dumps(redact_uri(uri), ensure_ascii=False)
    stamp = datetime.now(UTC).isoformat(timespec="seconds")
    return f"---\nsource_uri: {redacted}\nconverted_at: {stamp}\n---\n\n{markdown}\n"


def _fetch_http(uri: str) -> requests.Response:
    """W-02 prefetch: the downloaded body and the wire metadata, hop by hop.

    Per hop: SSRF guard (`paths._deny_internal_host`, the SAME edge guard)
    BEFORE connecting; `GET` with no automatic redirects; on a 3xx with
    `location` the relative URL is resolved and the next destination is re-judged
    (non-http/s schemes REJECTED). The body is downloaded with the byte cap; the
    returned `Response` keeps headers/URL, so markitdown
    (`convert_response`) picks the extractor with the wire's content-type/charset/
    extension.
    """
    url: str = uri
    for _hop in range(_MAX_REDIRECT_HOPS + 1):
        pinned: tuple[str, str, dict[str, str]] | None
        try:
            paths._deny_internal_host(url)
            pinned = _pin_resolved_ip(url)
        except ValueError as exc:
            raise paths.VaultPathError(str(exc)) from None
        response = _fetch_via(url, pinned)
        location = response.headers.get("location") if 300 <= response.status_code < 400 else None
        if location is None:
            _drain_body(response)
            return response
        response.close()
        target = urljoin(url, location)
        if urlsplit(target).scheme not in ("http", "https"):
            raise ValueError(
                f"redirect a esquema no aceptado (solo http/https): {target!r} desde {url!r}"
            )
        url = target
    raise ValueError(f"demasiados redirects (> {_MAX_REDIRECT_HOPS}) desde {uri!r}")


def _drain_body(response: requests.Response) -> None:
    """Download the body of `response` INTO the response itself, with the byte cap.

    markitdown (`convert_response`) calls `response.iter_content`: by restoring
    the downloaded body as `_content`, the cap applies — a server announcing
    gigabytes does not exhaust the vault process memory (W-02/W-08).
    """
    buffer = bytearray()
    for chunk in response.iter_content(chunk_size=65536):
        buffer.extend(chunk)
        if len(buffer) > _MAX_RESPONSE_BYTES:
            response.close()
            raise ValueError(
                f"La respuesta de {response.url!r} supera el tope de {_MAX_RESPONSE_BYTES} "
                "bytes (~100 MB); documentos mayores: guardarlos en el vault y usar "
                "`convert_document`."
            )
    response.close()
    # The body was ALREADY consumed by this download (stream=True): restoring it as
    # `_content` makes markitdown's `iter_content` serve slices of these
    # bytes — cap respected — keeping the wire's headers/URL/charset.
    response._content = bytes(buffer)
    response._content_consumed = True


def convert_local(
    path: Path,
    *,
    source_uri: str,
    extension_hint: str | None = None,
    vault_root: Path | None = None,
) -> str:
    """Convert a vault document to Markdown, WITHOUT frontmatter (D36/T9).

    `source_uri` is the input as the agent gave it: it is not used to read
    —the B′ boundary already resolved `path`— but to name the typed failure. The
    `add_source` artifact carries traceability frontmatter; this one does not: a
    `converted_at` would make two identical conversions always differ and
    D66 (idempotence) would be unreachable.

    W-06 (owner order, 2026-11-03): `extension_hint` is the handler's `format`
    — real conversion hint (`StreamInfo.extension`): a file
    with NO extension + `format=".txt"` converts instead of answering
    misleading `UnsupportedFormatException`. The DESTINATION suffix is forced by the
    handler (`_destination_suffix`); it is not touched here.

    `UnsupportedFormatException` does not cross the seam: it translates to
    `formats.UnsupportedFormatError` (domain), which the handler maps to
    `VALIDATION_ERROR` with the catalog. Any other failure rises as a
    markitdown exception ⇒ `SOURCE_UNREACHABLE` in the handler.
    """
    stream_info = StreamInfo(extension=extension_hint) if extension_hint else None
    extraction = _extraction_for(vault_root)
    try:
        return (
            MarkItDown(pdf_limits=_pdf_limits(extraction))
            .convert(str(path), stream_info=stream_info)
            .markdown
        )
    except ResourceLimitExceeded as exc:
        raise _limit_from_message(str(exc), extraction) from exc
    except UnsupportedFormatException:
        raise _unsupported(source_uri) from None


def convert_bytes(
    data: bytes,
    *,
    filename: str | None,
    extension: str,
    source_uri: str,
    vault_root: Path | None = None,
) -> str:
    """Convert in-context bytes to Markdown, WITHOUT frontmatter (T10/D36).

    Anchored to the INSTALLED package (`markitdown==0.1.10`): `StreamInfo` is
    `@dataclass(kw_only=True, frozen=True)` with `extension`/`filename`
    (`markitdown/_stream_info.py:5-16`) and `MarkItDown().convert(source,
    *, stream_info=None)` accepts a `BinaryIO` (`_markitdown.py:322-366`,
    `convert_stream`). `extension` is the hint that picks the extractor — with
    dot (`.docx`), just like the one `convert_local` derives from the path—;
    `filename` only reinforces identity and type.

    `source_uri` names the typed failure (the input as it arrived); the
    artifact carries no frontmatter: it would make it different on every call and D66
    (idempotence) unreachable. Same error mapping as
    `convert_local`: `UnsupportedFormatException` ⇒ `formats.
    UnsupportedFormatError`; the rest rises ⇒ `SOURCE_UNREACHABLE` at the edge.
    """
    extraction = _extraction_for(vault_root)
    try:
        return (
            MarkItDown(pdf_limits=_pdf_limits(extraction))
            .convert(
                io.BytesIO(data), stream_info=StreamInfo(extension=extension, filename=filename)
            )
            .markdown
        )
    except ResourceLimitExceeded as exc:
        raise _limit_from_message(str(exc), extraction) from exc
    except UnsupportedFormatException:
        raise _unsupported(source_uri) from None


def _unsupported(source_uri: str) -> formats.UnsupportedFormatError:
    """Typed unsupported-format failure with the catalog (same template).

    The `UnsupportedFormatException` ⇒ `formats.
    UnsupportedFormatError` translation is identical in `convert_local` and `convert_bytes`:
    message with `source_uri` and the curated list, `from None` so as not to drag
    the markitdown traceback into the server log. The handler maps it to
    `VALIDATION_ERROR` with the catalog.
    """
    return formats.UnsupportedFormatError(
        f"formato no soportado para {source_uri!r}; "
        f"usa uno de {', '.join(formats.SUPPORTED_FORMATS)}"
    )
