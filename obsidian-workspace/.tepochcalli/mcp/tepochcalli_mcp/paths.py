"""Path validation at the MCP edge: `search` glob, `add_source` `subdir`/slug/`file:`.

Pure server domain (SPEC.md §Boundaries: “validate inputs at the
MCP edge”). Sources of truth:

* tasks/plan.md §5 — `path_filter` absolute or with `..` → `VALIDATION_ERROR`;
  `subdir` normalized, with no `..`, no absolutes, destination always inside
  `00-resources/`, `_inbox` by default; slug name + `.md` with numeric suffix
  on collision (plan §T5).
* specs/spec-mcp-server.md §Security — path traversal → `VALIDATION_ERROR`.
* D16 (ratified 2026-10-26, docs/WORKFLOW.md §8) — `file:` OUTSIDE the vault
  ⇒ REJECTED with `VALIDATION_ERROR`: the strict version of the
  spec-mcp-server §Security vs spec-markitdown §Testing conflict. markitdown can
  read any file accessible to the process (spec-markitdown
  §Channel security), so this edge is the ONLY gate deciding which `file:`
  reaches the converter.

Documented decision: THIS module validates the SHAPE of paths, but does NOT translate
the glob to SQL — the `*`→`%` translation lives and is frozen in
`tepochcalli_flow.adapters.lancedb_reader.path_filter_to_like_predicate` and the
adapter applies it (importing it here would drag `lancedb` into the server
package; architecture test). The adapter also re-validates at its own
edge: defense in depth WITHOUT duplicating the translation.

**B′ boundary (T7, D31/D64/D65).** `validate_input_path`/`validate_destination`
cover input and output of the converter's 3 tools (`validate_vault_path`
stays as a dispatcher for the edge tests): inside the vault ⇒ absolute
path; external absolute, `..` or escaping symlink ⇒ `VaultPathError` (the edge maps it to
`VALIDATION_ERROR`). Existence and type are decided HERE, before touching the
disk, because the engine `walk_dir` `ValueError` would come out as `INTERNAL`
for a mistyped path (D64). `validate_roots` applies the same rules to N
roots with atomic fail-fast (D65) and `vault_dirs` publishes what does exist
(D67, reused by `rag_status` in T8).

Threshold (docs/CODE_STYLE.md): 553 lines, 501-700 justified band — the split
of `validate` by input/destination (2026-11-17) added ~40 API lines for
clarity; the natural cut to <500 (SSRF/`redact_uri` to `uri_guard.py`) is
blocked: `test_mcp_convert_source_fetch.py` monkeypatches
`paths._deny_internal_host` and moving it would break the W-02 fixture.
"""

from __future__ import annotations

import ipaddress
import re
import socket
from collections.abc import Callable, Sequence
from pathlib import Path, PurePosixPath
from typing import Final, Literal
from urllib.parse import parse_qsl, unquote, urlencode, urlsplit, urlunsplit

from tepochcalli_flow.citation import RESOURCES_DIR
from tepochcalli_flow.config import DEFAULT_INDEXER_ROOTS

from tepochcalli_mcp.suggestions import suggest_names

DEFAULT_SUBDIR: Final = "_inbox"
"""Canonical destination subdirectory of `add_source` when none is named (plan §T5)."""

MAX_SLUG_LENGTH: Final = 80
"""Cap of the URI-derived slug: observable file names, not walls of text."""

MAX_SLUG_SUFFIX: Final = 1000
"""Maximum numeric suffix on collisions: a saturated directory is INTERNAL, not a loop."""

MAX_PATH_FILTER_LENGTH: Final = 1024
"""Cap of the `path_filter` glob (W-08): a KB-sized pattern is translation DoS, not a citation."""


def validate_path_filter(path_filter: str | None) -> str | None:
    """Validate the shape of the `path_filter` glob and returns it as-is (untranslated).

    Vault-relative, non-empty and with no `..`: a filter escaping the vault is
    a trust boundary (spec-mcp-server §Security). `None` searches the whole
    index. `ValueError` → the handler answers `VALIDATION_ERROR`.
    """
    if path_filter is None:
        return None
    normalized = path_filter.replace("\\", "/")
    if not normalized:
        raise ValueError("path_filter vacío: usa None para buscar en todo el índice")
    if len(normalized) > MAX_PATH_FILTER_LENGTH:  # W-08: the adapter revalidates it the same
        raise ValueError(
            f"path_filter demasiado largo: {len(normalized)} chars superan el tope "
            f"{MAX_PATH_FILTER_LENGTH}"
        )
    if normalized.startswith("/"):
        raise ValueError(
            f"path_filter debe ser un glob relativo al vault, no absoluto: {path_filter!r}"
        )
    if ".." in PurePosixPath(normalized).parts:
        raise ValueError(
            f"path_filter no puede contener segmentos '..' (escape del vault): {path_filter!r}"
        )
    return path_filter


def validate_subdir(subdir: str | None) -> str:
    r"""Normalize `subdir` (`add_source` edge) to a resource-relative POSIX path.

    `None`/empty/`.`/`00-resources` → `_inbox` (DEFAULT_SUBDIR); `\` → `/`;
    a subdir already starting with `00-resources` loses that prefix (the destination
    is composed with `resources_destination`). Absolute or with `..` → `ValueError`:
    it is never written outside `00-resources/` (D9.1, plan §T5).
    """
    normalized = (subdir or "").strip().replace("\\", "/")
    if normalized.startswith("/"):
        raise ValueError(f"subdir debe ser relativo a {RESOURCES_DIR}/, no absoluto: {subdir!r}")
    parts = [part for part in PurePosixPath(normalized).parts if part not in ("", ".")]
    if ".." in parts:
        raise ValueError(f"subdir no puede contener segmentos '..': {subdir!r}")
    if parts and parts[0] == RESOURCES_DIR:
        parts = parts[1:]
    return "/".join(parts) if parts else DEFAULT_SUBDIR


def resources_destination(subdir: str | None) -> Path:
    """Canonical destination of `add_source`: `00-resources/<subdir|_inbox>`, vault-relative."""
    return Path(RESOURCES_DIR) / validate_subdir(subdir)


def _slugify_text(text: str) -> str:
    """Normalize free text to a slug: alnum are kept (unicode included), the rest → `-`."""
    collapsed = "".join(char if char.isalnum() else "-" for char in text)
    dedashed = "-".join(part for part in collapsed.split("-") if part)
    return dedashed.lower()[:MAX_SLUG_LENGTH].rstrip("-")


def slugify_uri(uri: str) -> str:
    """Slug of the candidate file name derived from the URI (plan §T5: slug + `.md`).

    The name comes from the LAST path segment WITHOUT extension (percent-decode
    included: `ruiz%20final.pdf` → `ruiz-final`); with no useful segment it falls back to the
    hostname and, ultimately, to `source`. Pure: it does not touch the filesystem —
    collision is resolved by `available_name`.
    """
    parsed = urlsplit(uri)
    stem = PurePosixPath(unquote(parsed.path)).stem
    slug = _slugify_text(stem)
    if slug:
        return slug
    host = parsed.hostname or ""
    return _slugify_text(host) or "source"


def available_name(slug: str, taken: Callable[[str], bool]) -> str:
    """First free name: `<slug>.md` or `<slug>-N.md` with growing N (plan §T5).

    `taken` is the filesystem seam (does that name already exist in the
    destination?): collision logic stays PURE and testable without directories.
    A destination saturated beyond `MAX_SLUG_SUFFIX` raises `RuntimeError` —
    the `internal_guard` turns it into `INTERNAL`, never an infinite loop.
    """
    candidate = f"{slug}.md"
    suffix = 2
    while taken(candidate):
        if suffix > MAX_SLUG_SUFFIX:
            raise RuntimeError(f"sin nombres libres para el slug {slug!r} tras {MAX_SLUG_SUFFIX}")
        candidate = f"{slug}-{suffix}.md"
        suffix += 1
    return candidate


def validate_source_uri(uri: str, vault_root: Path) -> None:
    """Validate the `add_source` `uri` at the edge: `http(s):` or `file:` INSIDE the vault.

    Unknown scheme, host-less `http(s)` or `file:` outside the vault (D16,
    via `resolve_file_uri`) ⇒ `ValueError` → the handler answers
    `VALIDATION_ERROR` BEFORE the converter sees anything — markitdown with
    `file:` would read any file accessible to the process (spec-markitdown
    §Channel security).

    Phase 2 review (2026-10-27, SSRF): for `http(s)` it additionally REJECTS —
    before any fetch — userinfo in the URI (`user@host`), internal-network
    hosts (`localhost`, `*.local`) and loopback/private/link-
    local/reserved addresses, whether literal IP or by DNS resolution (`getaddrinfo`):
    the converter fetches from the vault process and a URI pointing into the
    internal network (e.g. `169.254.169.254` cloud metadata) is exfiltration,
    not a source. DNS that does not resolve is NOT rejected: it will fail at fetch
    (`SOURCE_UNREACHABLE`), with no SSRF surface to traverse.
    """
    parsed = urlsplit(uri)
    if parsed.scheme == "file":
        resolve_file_uri(uri, vault_root)  # D16: raises if it stays outside the vault
    elif parsed.scheme in ("http", "https"):
        if not parsed.netloc:
            raise ValueError(f"{parsed.scheme}: debe incluir host: {uri!r}")
        if parsed.username is not None:
            raise ValueError(
                f"http(s) con userinfo (usuario@host) rechazado (SSRF/filtración "
                f"de credenciales); sin credenciales inline: {uri!r}"
            )
        _deny_internal_host(uri)
    else:
        raise ValueError(f"uri debe empezar por http://, https:// o file:: {uri!r}")


def redact_uri(uri: str) -> str:
    """URI with REDACTED credentials — for frontmatter, log and payload (2026-10-27 review).

    Credential-export configuration of `add_source` (axis 4): the
    original URI stays ONLY for the fetch; all persistence/observability
    uses THIS version:

    * userinfo (`//user:pass@`) → `//***@`;
    * query params whose name contains `key`/`token`/`password`/`secret`
      (and from the 5-axis review: `pwd`/`cred`/`auth`/`sess`/`sig`/`passphrase`)
      → value `***` (order and non-secret parameters intact);
    * the fragment (post `#`) IS frequent credential (`#access_token=…`) and
      is entirely replaced by `***`;
    * a credential-free URI is returned BYTE BY BYTE (Hyrum: existing frontmatter
      asserts without credentials do not notice the pass-through).
    """
    if urlsplit(uri).scheme not in ("http", "https"):
        return uri
    without_userinfo = re.sub(r"//[^/?#]*@", "//***@", uri)
    parsed = urlsplit(without_userinfo)
    if not parsed.query and not parsed.fragment:
        return without_userinfo
    params: list[tuple[str, str]] = []
    for name, value in parse_qsl(parsed.query, keep_blank_values=True):
        lowered = name.lower()
        params.append(
            (name, "***") if any(word in lowered for word in QUERY_SECRET_WORDS) else (name, value)
        )
    return urlunsplit(
        parsed._replace(
            query=urlencode(params, safe="*"), fragment="***" if parsed.fragment else ""
        )
    )


QUERY_SECRET_WORDS: Final = (
    "key",
    "token",
    "password",
    "secret",
    "pwd",
    "cred",
    "auth",
    "sess",
    "sig",
    "passphrase",
)
"""Query-parameter items betraying credential for `redact_uri` (SSRF review; W-04)."""


def _deny_internal_host(uri: str) -> None:
    """Rejects internal-network hosts in an http(s) `uri` — SSRF denylist (2026-10-27 review).

    Covers (approved in review): `localhost` and `*.local`; `127.0.0.0/8`,
    `::1`, `0.0.0.0`, `169.254.0.0/16`, `10.0.0.0/8`, `172.16.0.0/12` and
    `192.168.0.0/16`. The literal IP resolves with `ipaddress`; a DNS hostname
    that RESOLVES to any sensitive IP also falls (`socket.getaddrinfo`)
    — the converter's fetch would resolve through the same channel and reach the
    internal service. `is_private`/`is_link_local`/`is_reserved` are the
    conservative superset of those exact ranges (more envelopes, not fewer).
    """
    host = urlsplit(uri).hostname or ""  # hostname already lowercase and bracketless (urlsplit)
    try:
        literal = ipaddress.ip_address(host) if host else None
    except ValueError:
        literal = None
    if literal is not None and _is_internal_address(literal):
        raise ValueError(_SSRF_MESSAGE.format(uri=redact_uri(uri)))
    if literal is None:
        host_l = host.lower()
        if host_l == "localhost" or host_l.endswith(".local"):
            raise ValueError(_SSRF_MESSAGE.format(uri=redact_uri(uri)))
        for resolved in _resolve_addresses(host):
            if _is_internal_address(resolved):
                raise ValueError(_SSRF_MESSAGE.format(uri=redact_uri(uri)))


def _is_internal_address(address: ipaddress.IPv4Address | ipaddress.IPv6Address) -> bool:
    """Is it an address of the internal-network space? (2026-10-27 SSRF review)."""
    return (
        address.is_private
        or address.is_loopback
        or address.is_link_local
        or address.is_reserved
        or address.is_unspecified
        or address.is_multicast  # 224.0.0.0/4 and ff00::/8 (CGNAT/Tailscale below)
        or address in ipaddress.ip_network("100.64.0.0/10")  # CGNAT / Tailscale MagicDNS
    )


def _resolve_addresses(hostname: str) -> list[ipaddress.IPv4Address | ipaddress.IPv6Address]:
    """Resolve the hostname by DNS (`getaddrinfo`); unresolved ⇒ [] (the fetch will fail)."""
    addresses: list[ipaddress.IPv4Address | ipaddress.IPv6Address] = []
    try:
        infos = socket.getaddrinfo(hostname, None)
    except (OSError, UnicodeError):
        return addresses
    for info in infos:
        try:
            addresses.append(ipaddress.ip_address(info[4][0]))
        except ValueError:
            continue
    return addresses


_SSRF_MESSAGE: Final = (
    "URI no aceptable: add_source no alcanza hosts de red interna (localhost, "
    "*.local, loopback o rangos privados/reservados) — usa la URL pública "
    "de la fuente: {uri!r}"
)


def resolve_file_uri(uri: str, vault_root: Path) -> Path:
    """Resolve a `file:` to an absolute path INSIDE the vault, or `ValueError` (D16).

    Trust boundary of `add_source`: markitdown with `file:` can read
    any file accessible to the process (spec-markitdown §Channel
    security), so this edge applies the strict version ratified in D16 —
    EVERYTHING staying outside the vault is REJECTED here, before converting.
    `resolve()` (non-strict) collapses `..` and symlinks: a link INSIDE the
    vault pointing OUTSIDE is also rejected. Nonexistent or non-file ⇒
    `ValueError`: a mistyped path is `VALIDATION_ERROR` (D64), never an
    unreadable document (`SOURCE_UNREACHABLE`).
    """
    parsed = urlsplit(uri)
    if parsed.scheme != "file":
        raise ValueError(f"solo `file:` se resuelve como ruta local: {uri!r}")
    if parsed.netloc:
        raise ValueError(f"`file:` sin host (usa file:///ruta/absoluta): {uri!r}")
    local = Path(unquote(parsed.path))
    if not local.is_absolute():
        raise ValueError(f"`file:` debe ser una ruta absoluta: {uri!r}")
    try:
        resolved = local.resolve()
    except ValueError as exc:  # W-03: OS null byte (`%00`) — mistyped input, not a bug
        raise VaultPathError(f"ruta invalida: {uri!r} ({exc})") from None
    if not resolved.is_relative_to(vault_root.resolve()):
        raise ValueError(f"D16: `file:` fuera del vault rechazado: {uri!r}")
    if not resolved.is_file():
        raise ValueError(f"`file:` inexistente o no es un fichero (ruta mal escrita): {uri!r}")
    return resolved


def ensure_within(base: Path, target: Path) -> Path:
    """Defense in depth (T5): resolved `target` must fall inside `base`.

    Last check BEFORE writing, after composing the final destination — if a future
    slug/collision refactor composed an escaping path,
    it cuts here with `ValueError`. **That `ValueError` is NOT user
    validation:** in `add_source` real validation (`validate_source_uri`/
    `validate_subdir`) already ran BEFORE with its `VALIDATION_ERROR`; if THIS
    check fires, the previous chain failed — a bug of ours, and the handler
    lets `@errors.internal_guard` turn it into a loud `INTERNAL`
    (T6 correction to the docstring, CP-B risk R3): defense in depth
    must SOUND, not disguise itself as an argument error.
    """
    resolved = target.resolve()
    if not resolved.is_relative_to(base.resolve()):
        raise ValueError(f"destino fuera de {base}: {target}")
    return resolved


# --- B′ boundary: input and output inside the vault (T7, D31/D64/D65) --------------


class VaultPathError(ValueError):
    """Path rejected at the B′ edge: the handler maps it to `VALIDATION_ERROR`.

    Subclass of `ValueError` so existing edges already capturing
    `ValueError` keep working; `details` is the payload's `details`
    (spec-mcp-server §Error handling shape).
    """

    def __init__(self, message: str, details: dict[str, object] | None = None) -> None:
        """Fix the actionable message and the structured `details` (optional)."""
        super().__init__(message)
        self.details = details


def vault_dirs(vault_root: Path) -> tuple[str, ...]:
    """FIRST-level vault directories, sorted and without dot ones (D67).

    `.tepochcalli/`, `.obsidian/` and `.trash/` are not indexable roots; the rest
    is what `rag_status.index.available_roots` publishes and what the agent uses
    to correct a mistyped root.
    """
    if not vault_root.is_dir():
        return ()
    return tuple(
        sorted(
            entry.name
            for entry in vault_root.iterdir()
            if entry.is_dir() and not entry.name.startswith(".")
        )
    )


def _kind(path: Path) -> str:
    """Type of a path in contract terms: `file`, `directory` or `other`."""
    if path.is_dir():
        return "directory"
    return "file" if path.is_file() else "other"


def _first_missing(resolved: Path, root: Path) -> str:
    """Missing segment, the first one that does not exist from the vault root (D64).

    It is the name compared against to suggest: in `Documents/report.docx` the
    typo is in `Documents`, not in the file — `report.docx` resembles
    no folder and there would be no useful suggestion.
    """
    current = root
    for part in resolved.relative_to(root).parts:
        current = current / part
        if not current.exists():
            return part
    return resolved.name


def _missing_details(requested: str, resolved: Path, vault_root: Path) -> dict[str, object]:
    """`details` of the “does not exist” bucket: requested, resembling, existing (D64)."""
    dirs = vault_dirs(vault_root)
    return {
        "requested": requested,
        "exists": False,
        "suggestions": suggest_names(_first_missing(resolved, vault_root), dirs),
        "vault_dirs": list(dirs),
    }


def _wrong_type_details(requested: str, expected: str, found: Path) -> dict[str, object]:
    """`details` of the “exists but is not of the requested type” bucket (D64)."""
    return {
        "requested": requested,
        "exists": True,
        "expected": expected,
        "found": _kind(found),
    }


def _resolve_within_vault(raw: str | Path, root: Path) -> tuple[Path, str]:
    """Resolve `raw` inside the vault (B′) or raises `VaultPathError`.

    `root` must already come resolved (`vault_root.resolve()`). Covers the common
    input and destination rejections: empty, `..`, null byte (W-03) and a path that does not
    resolve inside the vault. Returns the resolved ABSOLUTE shape and the requested
    text (later buckets name it in their message).
    """
    text = str(raw).strip()
    if not text:
        raise VaultPathError("ruta vacía: indica un path dentro del vault")
    candidate = Path(text.replace("\\", "/"))
    if ".." in candidate.parts:
        raise VaultPathError(f"ruta con segmentos '..' (escape del vault): {text!r}")
    try:
        resolved = (candidate if candidate.is_absolute() else root / candidate).resolve()
    except ValueError as exc:  # W-03: null byte (`output_path="a\x00.md"`) — not our bug
        raise VaultPathError(f"ruta invalida: {text!r} ({exc})") from None
    if not resolved.is_relative_to(root):
        raise VaultPathError(f"fuera del vault (B′): {text!r} no resuelve dentro de {root}")
    return resolved, text


def validate_input_path(
    raw: str | Path,
    vault_root: Path,
    *,
    expect: Literal["file", "directory"] | None = None,
) -> Path:
    """Validate an INPUT (must exist) and returns its resolved ABSOLUTE shape.

    Nonexistent ⇒ `VaultPathError` with `details.suggestions`; `expect` additionally requires
    the type (the converter asks for `file`, a root requires nothing). External absolute,
    `..` or escaping symlink ⇒ `VaultPathError` with no `details` (the
    message carries the path and the reason).
    """
    root = vault_root.resolve()
    resolved, text = _resolve_within_vault(raw, root)
    if not resolved.exists():
        raise VaultPathError(f"la ruta no existe: {text!r}", _missing_details(text, resolved, root))
    if expect is not None and _kind(resolved) != expect:
        raise VaultPathError(
            f"se esperaba un {expect} y es un {_kind(resolved)}: {text!r}",
            _wrong_type_details(text, expect, resolved),
        )
    return resolved


def validate_destination(raw: str | Path, vault_root: Path) -> Path:
    """Validate a DESTINATION (does not exist yet) and returns its resolved ABSOLUTE shape.

    The **parent** is validated, must exist and be a directory — the file
    does not exist yet. External absolute, `..` or escaping symlink ⇒
    `VaultPathError` with no `details` (the message carries the path and the reason).
    """
    root = vault_root.resolve()
    resolved, text = _resolve_within_vault(raw, root)
    parent = resolved.parent
    if not parent.is_dir():
        if parent.exists():
            raise VaultPathError(
                f"el padre de {text!r} no es un directorio",
                _wrong_type_details(text, "directory", parent),
            )
        raise VaultPathError(
            f"el directorio padre de {text!r} no existe",
            _missing_details(text, parent, root),
        )
    return resolved


def validate_vault_path(
    raw: str | Path,
    vault_root: Path,
    *,
    must_exist: bool,
    expect: Literal["file", "directory"] | None = None,
) -> Path:
    """B′ edge dispatcher: input (`must_exist=True`) or destination (`False`).

    Logic no longer lives in the flag: `validate_input_path` covers the input
    (must exist, with optional `expect`) and `validate_destination` the destination
    (the parent is validated). The single gate is kept because edge tests
    call it directly (test_paths_frontier.py); production handlers
    already use the specific function. With `must_exist=False`,
    `expect` is ignored — just like in the monolithic version.
    """
    if must_exist:
        return validate_input_path(raw, vault_root, expect=expect)
    return validate_destination(raw, vault_root)


def validate_roots(directories: Sequence[str] | None, vault_root: Path) -> tuple[str, ...]:
    """Validate N indexable roots and returns their vault-RELATIVE paths (D32/D44/D65).

    `None` or empty list ⇒ `("00-resources",)` (the product default, D42 —
    `config.DEFAULT_INDEXER_ROOTS`). Each root passes the same rules as an
    input (`validate_input_path`) and
    must additionally exist: a root can be a **loose file** (D46). The
    failure is **atomic**: `VaultPathError`s —naming the bad root,
    its `suggestions` and `vault_dirs`— are raised before returning any, so a
    mistyped root leaves no half indexing done (D65).
    """
    entries = [str(item).strip() for item in (directories or ())]
    roots: list[str] = []
    for entry in [entry for entry in entries if entry] or list(DEFAULT_INDEXER_ROOTS):
        relative = (
            validate_input_path(entry, vault_root).relative_to(vault_root.resolve()).as_posix()
        )
        if relative == ".":
            raise VaultPathError(
                f"la raíz debe ser una subruta del vault, no el vault entero: {entry!r}"
            )
        roots.append(relative)
    return tuple(roots)
