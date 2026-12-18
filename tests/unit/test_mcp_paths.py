"""T2: path validation at the MCP edge — `search` glob and `add_source` `subdir`.

Sources of truth:

* SPEC.md §Boundaries — “validate inputs at the MCP edge (`add_source` paths)”.
* tasks/plan.md §5 — absolute `path_filter` or with `..` → `VALIDATION_ERROR`;
normalized `subdir`, no `..`, no absolutes, destination always inside
`00-resources/`, `_inbox` by default (T5).
* specs/spec-mcp-server.md §Security — path traversal → `VALIDATION_ERROR`.

Documented decision: THIS module validates the glob's shape (relative, no `..`)
at the server edge, but does NOT translate it to SQL — the `*`→`%` translation lives
and is frozen in `tepochcalli_flow.adapters.lancedb_reader.path_filter_to_like_predicate`
and the adapter applies it (importing it here would drag `lancedb` into
the server package; architecture test). The adapter also re-validates at its own edge: defense in
depth, without
duplicating the translation.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from tepochcalli_mcp import paths

# --- path_filter (vault-relative glob) ---------------------------------------


def test_none_is_a_valid_path_filter() -> None:
    """With no filter it searches the whole index: `None` is valid and returned as-is."""
    assert paths.validate_path_filter(None) is None


@pytest.mark.parametrize(
    "glob",
    [
        "00-resources/*.md",
        "00-resources/sub/*",
        "00-resources/lit-pediatría/**/*.pdf",
        "00-resources/con_guion_bajo.md",
        "00-resources/?.md",
        "00-resources/ñ-日.md",
    ],
)
def test_relative_globs_under_resources_are_accepted(glob: str) -> None:
    """Relative multibyte globs included: accepted untouched (adapter semantics)."""
    assert paths.validate_path_filter(glob) == glob


@pytest.mark.parametrize(
    "glob",
    [
        "/absoluto/*.md",
        "00-resources/../secreto/*.md",
        "00-resources\\..\\secreto\\*.md",  # normalized backslash: same rejection
        "../fuera-del-vault.md",
        "sub/../../etc/passwd",
    ],
)
def test_absolute_or_traversal_globs_are_rejected(glob: str) -> None:
    """Absolute or with `..` → `ValueError`; the handler maps it to `VALIDATION_ERROR`."""
    with pytest.raises(ValueError):
        paths.validate_path_filter(glob)


def test_empty_glob_is_rejected_as_well() -> None:
    """An empty glob filters nothing and is not a path: rejected at the edge."""
    with pytest.raises(ValueError):
        paths.validate_path_filter("")


# --- subdir (add_source, T5 over this base) -------------------------------------


def test_missing_subdir_defaults_to_inbox() -> None:
    """`None`, empty or blank → `_inbox` (canonical destination of plan §add_source)."""
    assert paths.validate_subdir(None) == paths.DEFAULT_SUBDIR
    assert paths.validate_subdir("") == paths.DEFAULT_SUBDIR
    assert paths.validate_subdir("   ") == paths.DEFAULT_SUBDIR


@pytest.mark.parametrize(
    ("given", "normalized"),
    [
        ("lit", "lit"),
        ("lit-pediatría", "lit-pediatría"),
        ("lit/pediatría", "lit/pediatría"),
        ("./lit/", "lit"),
        ("lit\\pediatría", "lit/pediatría"),  # backslash → POSIX (D9.1)
        ("ñ-日", "ñ-日"),
    ],
)
def test_subdir_is_normalized_to_a_relative_posix_path(given: str, normalized: str) -> None:
    """`subdir` ends up relative, POSIX and with no empty segments (D9.1)."""
    assert paths.validate_subdir(given) == normalized


@pytest.mark.parametrize(
    "subdir",
    [
        "/absoluto",
        "../fuera",
        "lit/../../fuera",
        "lit\\..\\fuera",
    ],
)
def test_subdir_that_escapes_resources_is_rejected(subdir: str) -> None:
    """Absolute or `..` → `ValueError`: never written outside `00-resources/` (D9.1)."""
    with pytest.raises(ValueError):
        paths.validate_subdir(subdir)


def test_subdir_root_is_canonicalized_to_the_default() -> None:
    """`00-resources` or `.` fall to the default: they are not a resource subdirectory."""
    assert paths.validate_subdir(".") == paths.DEFAULT_SUBDIR
    assert paths.validate_subdir("00-resources/") == paths.DEFAULT_SUBDIR


def test_validated_subdir_joins_resources_dir() -> None:
    """The destination helper composes `00-resources/<subdir>` without duplicating the prefix."""
    assert str(paths.resources_destination("lit")) == "00-resources/lit"
    assert str(paths.resources_destination(None)) == "00-resources/_inbox"


# --- filename slug and collision (T5) -----------------------------------


@pytest.mark.parametrize(
    ("uri", "slug"),
    [
        ("https://example.org/papers/ruiz-2024.pdf", "ruiz-2024"),
        ("https://example.org/papers/ruiz%20final.pdf", "ruiz-final"),
        ("file:///vault/staging/Informe Anual.docx", "informe-anual"),
        ("file:///vault/staging/notas.md", "notas"),
        ("https://example.org/papers/ñ-日.pdf", "ñ-日"),  # multibyte alnum is kept
        ("https://example.org/", "example-org"),  # no segment: hostname
        ("file:///", "source"),  # no hostname nor segment: fallback
    ],
)
def test_slugify_uri_derives_the_filename_stem(uri: str, slug: str) -> None:
    """The slug comes from the LAST segment, extension-less; separators → `-` (plan §T5)."""
    assert paths.slugify_uri(uri) == slug


def test_slugify_uri_caps_the_length_without_trailing_dash() -> None:
    """Very long URI slugs are bounded with no trailing `-` (Observable names)."""
    slug = paths.slugify_uri("https://example.org/" + "a" * 300 + ".pdf")
    assert len(slug) <= 80
    assert not slug.endswith("-")


def test_available_name_returns_the_slug_when_free() -> None:
    """With no collision the name is `<slug>.md`."""
    assert paths.available_name("ruiz-2024", lambda _name: False) == "ruiz-2024.md"


def test_available_name_appends_numeric_suffix_on_collision() -> None:
    """Collision ⇒ first free numeric suffix `<slug>-N.md` (growing N)."""
    taken = {"ruiz-2024.md", "ruiz-2024-2.md"}
    assert paths.available_name("ruiz-2024", taken.__contains__) == "ruiz-2024-3.md"


def test_available_name_gives_up_after_the_cap() -> None:
    """A directory where everything is taken is not an infinite loop: RuntimeError (⇒ INTERNAL)."""
    with pytest.raises(RuntimeError):
        paths.available_name("ruiz-2024", lambda _name: True)


# --- file: D16 — inside the vault, never outside --------------------------------------


def test_resolve_file_uri_accepts_paths_inside_the_vault(tmp_path: Path) -> None:
    """An absolute `file:` INSIDE the vault resolves to the requested path (D16, strict version)."""
    vault = tmp_path / "vault"
    inside = vault / "staging" / "nota.md"
    inside.parent.mkdir(parents=True)
    inside.write_text("nota", encoding="utf-8")
    resolved = paths.resolve_file_uri(inside.as_uri(), vault)
    assert resolved == inside.resolve()


def test_resolve_file_uri_rejects_a_missing_file(tmp_path: Path) -> None:
    """Nonexistent `file:` ⇒ `ValueError` (D64: mistyped path, not an unreadable document)."""
    vault = tmp_path / "vault"
    (vault / "staging").mkdir(parents=True)

    with pytest.raises(ValueError, match="nonexistent"):
        paths.resolve_file_uri((vault / "staging" / "fantasma.md").as_uri(), vault)


def test_resolve_file_uri_rejects_paths_outside_the_vault(tmp_path: Path) -> None:
    """D16: `file:` outside the vault ⇒ ValueError → VALIDATION_ERROR (never converted)."""
    vault = tmp_path / "vault"
    vault.mkdir()
    with pytest.raises(ValueError):
        paths.resolve_file_uri(Path("/etc/hostname").as_uri(), vault)


def test_resolve_file_uri_rejects_traversal_out_of_the_vault(tmp_path: Path) -> None:
    """A `..` in the `file:` does not escape: it is resolved and rejected (anti-traversal)."""
    vault = tmp_path / "vault"
    vault.mkdir()
    traversal = vault.as_uri() + "/../secreto.md"
    with pytest.raises(ValueError):
        paths.resolve_file_uri(traversal, vault)


def test_resolve_file_uri_rejects_symlinks_pointing_outside(tmp_path: Path) -> None:
    """A symlink INSIDE the vault pointing OUTSIDE is also rejected (strict resolve)."""
    vault = tmp_path / "vault"
    vault.mkdir()
    secret = tmp_path / "secreto.md"
    secret.write_text("secreto", encoding="utf-8")
    link = vault / "enlace.md"
    link.symlink_to(secret)
    with pytest.raises(ValueError):
        paths.resolve_file_uri(link.as_uri(), vault)


def test_resolve_file_uri_rejects_non_file_schemes(tmp_path: Path) -> None:
    """Only `file:` passes through this helper; other schemes are not resolved as a path."""
    vault = tmp_path / "vault"
    with pytest.raises(ValueError):
        paths.resolve_file_uri("ftp://example.org/x.docx", vault)


@pytest.mark.parametrize(
    ("uri", "reason"),
    [
        ("file://otrohost/vault/nota.md", "host"),
        ("file:nota-relativa.md", "absolute"),
    ],
)
def test_resolve_file_uri_rejects_remote_hosts_and_relative_paths(
    tmp_path: Path, uri: str, reason: str
) -> None:
    """`file://host/…` and relative `file:` are rejected: D16 only accepts absolute local paths.

    A `file:` with a host designates another machine and a relative one depends on the
    server's cwd: both escape the vault by construction, so the edge
    cuts them before markitdown touches the disk.
    """
    vault = tmp_path / "vault"
    vault.mkdir()

    with pytest.raises(ValueError, match=reason):
        paths.resolve_file_uri(uri, vault)


def test_ensure_within_keeps_the_target_inside_base(tmp_path: Path) -> None:
    """Defense in depth: destination inside base ⇒ passes; outside ⇒ ValueError."""
    base = tmp_path / "00-resources"
    base.mkdir()
    assert (
        paths.ensure_within(base, base / "_inbox" / "x.md") == (base / "_inbox" / "x.md").resolve()
    )
    with pytest.raises(ValueError):
        paths.ensure_within(base, tmp_path / "fuera.md")


# --- schemes accepted by add_source (T5) ------------------------------------------


def _public_dns(monkeypatch: pytest.MonkeyPatch) -> None:
    """Fake DNS resolving everything to a PUBLIC address — zero network in unit."""
    monkeypatch.setattr(
        paths.socket,
        "getaddrinfo",
        lambda *_: [(2, 0, 6, "", ("93.184.216.34", 0))],
    )


@pytest.mark.parametrize(
    "uri",
    [
        "https://example.org/papers/ruiz-2024.pdf",
    ],
)
def test_validate_source_uri_accepts_http_and_https(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, uri: str
) -> None:
    """`http(s)` with a PUBLIC host is admitted by the `add_source` contract (plan §T5).

    DNS is stubbed to a public IP: the internally-resolving rejected case
    is in the rejects below (2026-10-27 SSRF review).
    """
    _public_dns(monkeypatch)
    paths.validate_source_uri(uri, tmp_path)  # does not raise


def test_validate_source_uri_accepts_file_inside_the_vault(tmp_path: Path) -> None:
    """`file:` INSIDE the vault passes the edge (the path resolves, D16 only expels outside)."""
    inside = tmp_path / "staging" / "nota.md"
    inside.parent.mkdir(parents=True)
    inside.write_text("nota", encoding="utf-8")
    paths.validate_source_uri(inside.as_uri(), tmp_path)  # does not raise


@pytest.mark.parametrize(
    "uri",
    [
        "ftp://example.org/x.docx",
        "mailto:autor@example.org",
        "https://",  # no host: malformed URI for download
        "file:///etc/hostname",  # D16: outside the vault (tmp_path IS the vault)
    ],
)
def test_validate_source_uri_rejects_everything_else(tmp_path: Path, uri: str) -> None:
    """Unknown scheme, no host or outside `file:` ⇒ ValueError → VALIDATION_ERROR."""
    with pytest.raises(ValueError):
        paths.validate_source_uri(uri, tmp_path)


@pytest.mark.parametrize(
    "uri",
    [
        "http://localhost/articulo.html",  # loopback by name
        "http://mantequilla.local/articulo.html",  # mDNS (*.local), no real DNS
        "http://127.0.0.1:8123/articulo.html",  # 127.0.0.0/8 (formerly ACCEPTED case)
        "http://[::1]:8123/articulo.html",  # ::1
        "http://0.0.0.0/articulo.html",  # unspecified
        "http://169.254.169.254/latest/meta-data/",  # link-local: cloud metadata
        "http://10.0.0.5/articulo.html",  # 10.0.0.0/8
        "http://172.16.0.1/articulo.html",  # 172.16.0.0/12
        "http://192.168.1.1/articulo.html",  # 192.168.0.0/16
        "http://usuario@example.org/articulo.html",  # userinfo in the URI
        "https://user:clave@89.234.183.98/articulo.html",  # userinfo (RFC 2732)
    ],
)
def test_validate_source_uri_rejects_ssrf_internal_hosts(uri: str) -> None:
    """SSRF denylist: internal/private-literal/userinfo hosts ⇒ ValueError WITHOUT fetch.

    Phase review 2026-10-27: fetch is earlier than rejection by edge design
    (the VALIDATION_ERROR leaves BEFORE the converter sees anything) — the
    hosts above are literals or `.local`/`localhost`, verified WITHOUT
    resolving DNS (and with no network: the unit does not touch the socket).
    """
    with pytest.raises(ValueError, match="internal-network|userinfo"):
        paths.validate_source_uri(uri, Path("/vault"))


def test_validate_source_uri_rejects_hostname_resolving_to_internal(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A DNS hostname resolving to a PRIVATE IP also falls (SSRF by resolution)."""
    monkeypatch.setattr(
        paths.socket,
        "getaddrinfo",
        lambda *_: [(2, 0, 6, "", ("10.9.8.7", 0))],
    )

    with pytest.raises(ValueError, match="internal-network"):
        paths.validate_source_uri("http://intranet.corp/articulo.html", Path("/vault"))


# --- redact_uri (Phase 2 review, axis 4) ------------------------------------------------


def test_redact_uri_removes_userinfo_and_secret_query_values() -> None:
    """`//user:pass@` → `//***@` and params with key/token/password/secret → `***`."""
    assert (
        paths.redact_uri("https://user:pass@example.com/p.txt") == "https://***@example.com/p.txt"
    )
    assert (
        paths.redact_uri("https://api.com/p.docx?token=z&lang=es")
        == "https://api.com/p.docx?token=***&lang=es"
    )
    assert (
        paths.redact_uri("https://api.com/p?api_key=z&q=2") == "https://api.com/p?api_key=***&q=2"
    )


def test_redact_uri_leaves_plain_uris_byte_a_byte() -> None:
    """With no credentials it is identical (Hyrum: existing asserts do not notice the step)."""
    plain = "https://user@example.org"  # userinfo is ALSO redacted (only the value, hmm)
    assert paths.redact_uri("http://example.org/papers/ruiz.pdf?q=1") == (
        "http://example.org/papers/ruiz.pdf?q=1"
    )
    assert paths.redact_uri(plain) == "https://***@example.org"
    assert paths.redact_uri("file:///vault/x.bin") == "file:///vault/x.bin"  # http(s) only


# --- W-03/W-04 (5-axis review): null byte and fuller redaction -------------------


def test_validate_vault_path_rejects_null_byte_as_vault_path_error(tmp_path: Path) -> None:
    r"""A null byte (`\x00`) in the path ⇒ `VaultPathError`: mistyped input, not our bug.

    Today, `resolve()` raises the OS's `ValueError` (“embedded null byte”) which the
    `internal_guard` converted to `INTERNAL`; the agent must be able to correct
    `output_path` on a retry.
    """
    with pytest.raises(paths.VaultPathError, match="invalid path"):
        paths.validate_vault_path(f"{tmp_path}/a\x00.md", tmp_path, must_exist=True)


def test_resolve_file_uri_rejects_percent_encoded_null_byte(tmp_path: Path) -> None:
    """`filename="x%00.md"` decodes to a null byte ⇒ `VaultPathError` (≠ INTERNAL)."""
    with pytest.raises(paths.VaultPathError, match="invalid path"):
        paths.resolve_file_uri(f"file://{tmp_path.as_posix()}/x%00.md", tmp_path)


def test_redact_uri_covers_more_secret_words_and_the_fragment() -> None:
    """`pwd`/`cred`/`auth`/`sess`/`sig`/`passphrase` in the query and the fragment → `***`.

    W-04: `https://u:pw@example.com/x?pwd=abc&credential=zzz&apikey=1#tok` stops
    leaking the fragment (`#access_token` is a credential too).
    """
    uri = "https://usuario:pas0rd@example.com/x?pwd=abc123&credential=zzz9&apikey=1&lang=es#tok123"
    redacted = paths.redact_uri(uri)
    assert "pas0rd" not in redacted, "userinfo stays redacted"
    assert "abc123" not in redacted and "zzz9" not in redacted, "pwd/credential redacted"
    assert "tok123" not in redacted, "the fragment is substituted"
    assert redacted.count("***") == 5, "userinfo + 3 secret params + fragment (lang=es intact)"


def test_redact_uri_without_query_still_redacts_the_fragment() -> None:
    """A fragment with no query is also neutralized (new case of the early loop)."""
    redacted = paths.redact_uri("https://example.com/paper.pdf#access_token=secret")
    assert redacted.endswith("#***")
    assert "secret" not in redacted


# --- W-08: glob length cap (5-axis review) -----------------------------------


def test_path_filter_length_cap_at_the_exact_boundary() -> None:
    """W-08: a `path_filter` of exactly 1024 chars passes; 1025 ⇒ `ValueError`."""
    ok = "00-resources/" + "a" * (1024 - len("00-resources/"))
    assert len(ok) == 1024
    assert paths.validate_path_filter(ok) == ok
    with pytest.raises(ValueError, match="1024"):
        paths.validate_path_filter("00-resources/" + "a" * 1025)
