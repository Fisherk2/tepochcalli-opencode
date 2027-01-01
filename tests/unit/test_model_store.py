"""T6/D59: a single local model path for write and read, materialized once.

Sources of truth:

* `specs/spec-rag-engine.md` §Embeddings — a single embedder to index and to
query; the reference is the local snapshot `<models>/<slug>@<sha>/`.
* `tasks/todo.md` → T6 AC (a)(b): write and read resolve **the same path**, not
just the same name; the model materializes once and is idempotent.
* Installed pin: `SentenceTransformer(model, revision=, cache_folder=).save(path)`
(`sentence_transformers/sentence_transformer/model.py:154-176`,
`sentence_transformers/base/model.py:715-725`).

Tests do NOT download: the loader is injected with a double writing a
marker into the stable directory.
"""

from __future__ import annotations

import logging
import sys
import types
from dataclasses import replace
from pathlib import Path

import pytest
from tepochcalli_flow import app as flow_app
from tepochcalli_flow import model_store
from tepochcalli_flow.config import Config, EmbeddingConfig
from tepochcalli_mcp import embedder

MODEL = "org/custom-model"
REVISION = "abc123"


OTHER_REVISION = "0ld5ha"


def _write_snapshot(path: Path, *, weights: str = "model.safetensors") -> Path:
    """Minimal snapshot loadable by `SentenceTransformer(path)`: manifest + weights."""
    path.mkdir(parents=True, exist_ok=True)  # `save()` receives an already-created staging
    (path / "config.json").write_text("{}", encoding="utf-8")
    (path / weights).write_bytes(b"pesos")
    return path


class _FakeModel:
    """Double of the loaded model: `save` leaves a loadable snapshot (config + weights)."""

    def save(self, path: str) -> None:
        _write_snapshot(Path(path))


class _FakeOp:
    """Minimal double of cocoindex's async op (not run in this test)."""

    async def embed(self, _text: str) -> object:
        return [0.0]


def _config(tmp_path: Path) -> Config:
    """Temporary-vault config with the test's custom model/revision."""
    return Config(
        models_dir=tmp_path / ".tepochcalli" / "models",
        embedding=EmbeddingConfig(provider="local", model=MODEL, revision=REVISION),
    )


def _never_api(_model: str, _key: str, _kwargs: dict[str, str]) -> _FakeOp:
    raise AssertionError("la rama local no construye la op de API")


@pytest.fixture(autouse=True)
def _no_hub(monkeypatch: pytest.MonkeyPatch) -> None:
    """No materialization test touches HuggingFace: dry-run/tree/snapshot are seams.

    Default fakes do not download; tests verifying the denominator
    replace them with doubles recording the patterns and pending bytes.
    """
    monkeypatch.setattr(
        model_store, "hub_tree_paths", lambda _repo, _rev: ["config.json", "model.safetensors"]
    )
    monkeypatch.setattr(model_store, "_hub_dry_run", lambda *_args: [])
    monkeypatch.setattr(model_store, "_hub_snapshot", lambda *_args: None)


def _dry_entry(size: int | None, *, will_download: bool = True) -> object:
    """Minimal double of `DryRunFileInfo` (only the two fields we consume)."""
    return types.SimpleNamespace(file_size=size, will_download=will_download)


def test_stable_path_is_slug_at_sha_under_models(tmp_path: Path) -> None:
    """`<models>/<slug>@<sha>/`: the id's `/` is substituted by `__` (T6)."""
    config = _config(tmp_path)

    assert config.embedding_model_path == (
        tmp_path / ".tepochcalli" / "models" / "org__custom-model@abc123"
    )
    assert config.embedding.model == MODEL, "`model` stays the id for display"


def test_ensure_local_model_materializes_once_and_cleans_the_temporaries(
    tmp_path: Path,
) -> None:
    """Materialization is idempotent and leaves no temporary caches inside `models/`."""
    config = _config(tmp_path)
    calls: list[tuple[str, dict[str, str]]] = []

    def _loader(model: str, **kwargs: str) -> _FakeModel:
        calls.append((model, dict(kwargs)))
        return _FakeModel()

    written = model_store.ensure_local_model(config, loader=_loader)
    again = model_store.ensure_local_model(config, loader=_loader)

    assert written == config.embedding_model_path
    assert again == written
    assert (written / "config.json").is_file()
    assert len(calls) == 1, "the second call sees the snapshot and does not load again"
    assert calls[0][0] == MODEL
    assert calls[0][1]["revision"] == REVISION, "the snapshot downloads pinned"
    assert not list(config.models_dir.glob(".model-*")), "temporary cache/staging deleted"


def test_write_and_read_resolve_the_exact_same_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Write (`app`) and read (`embedder.build_read_cut`) receive the SAME stable path."""
    config = _config(tmp_path)
    written = model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    read_paths: list[Path] = []
    cut = embedder.build_read_cut(
        config,
        local_op_factory=lambda path, _device: read_paths.append(path) or _FakeOp(),
        api_op_factory=_never_api,
    )
    assert callable(cut)

    write_paths: list[str] = []
    monkeypatch.setattr(
        flow_app,
        "SentenceTransformerEmbedder",
        lambda path, device=None, **_kwargs: write_paths.append(path) or object(),
    )
    flow_app._build_embedder(config)

    assert read_paths == [written], "the read path demands the materialized stable path"
    assert write_paths == [str(written)], "the write path loads the SAME path"
    assert str(written) != MODEL, "the model id is not passed to the op"
    assert written.name.endswith(f"@{REVISION}")


# --- materialization failure branches (T6, 79% gap coverage) ---------------


def test_empty_stable_directory_is_materialized_not_accepted(tmp_path: Path) -> None:
    """An empty `<slug>@<sha>/` is NOT a valid snapshot: it gets materialized."""
    config = _config(tmp_path)
    config.embedding_model_path.mkdir(parents=True)  # exists, but empty
    calls: list[str] = []

    def _loader(model: str, **_kwargs: str) -> _FakeModel:
        calls.append(model)
        return _FakeModel()

    written = model_store.ensure_local_model(config, loader=_loader)

    assert written == config.embedding_model_path
    assert calls == [MODEL], "an empty directory cannot pass for materialized"
    assert (written / "config.json").is_file()


def test_interrupted_stable_snapshot_is_redownloaded_not_returned(tmp_path: Path) -> None:
    """P1-a: a directory with entries but NO weights (cut) is re-downloaded, not returned.

    The write path's early return used “non-empty” and returned a broken path to
    `SentenceTransformer`; now it shares the read path's `snapshot_defect == None` predicate
    (TD-29). The defective one is discarded before the atomic rename
    (a non-empty destination would make `os.replace` fail).
    """
    config = _config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")  # manifest with no weights
    calls: list[str] = []

    def _loader(model: str, **_kwargs: str) -> _FakeModel:
        calls.append(model)
        return _FakeModel()

    written = model_store.ensure_local_model(config, loader=_loader)

    assert written == stable
    assert calls == [MODEL], "an incomplete snapshot forces the re-download"
    assert (stable / "model.safetensors").is_file(), "a complete snapshot is published"
    assert not list(config.models_dir.glob(".model-*")), "no residual staging"


def test_rename_failure_propagates_and_cleans_the_temporaries(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Failure publishing the staging ⇒ the error rises and no temporaries nor partial.

    path remain.
    """
    config = _config(tmp_path)

    def _fail_replace(_src: Path, _dst: Path) -> None:
        raise OSError("rename/publish failed")

    monkeypatch.setattr(model_store.os, "replace", _fail_replace)

    with pytest.raises(OSError, match="rename/publish failed"):
        model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert not config.embedding_model_path.exists(), "a half snapshot is not published"
    assert not list(config.models_dir.glob(".model-*")), "temporary staging and cache deleted"


def test_rename_race_with_a_winner_returns_the_materialized_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """If another process published a COMPLETE snapshot before the rename, it is accepted.

    The winner leaves the `snapshot_defect` predicate empty (manifest + weights): only
    then is it returned; the losing staging is not mixed in.
    """
    config = _config(tmp_path)
    stable = config.embedding_model_path

    def _race(_src: Path, dst: Path) -> None:
        winner = Path(dst)
        winner.mkdir(parents=True)
        (winner / "config.json").write_text('{"winner": true}', encoding="utf-8")
        (winner / "model.safetensors").write_bytes(b"winner-weights")
        raise OSError("destination exists (race)")

    monkeypatch.setattr(model_store.os, "replace", _race)

    written = model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert written == stable
    assert (stable / "config.json").read_text(encoding="utf-8") == '{"winner": true}'
    assert (stable / "model.safetensors").read_bytes() == b"winner-weights", (
        "the winner's artefacts are kept; the losing staging is not mixed in"
    )
    assert not list(config.models_dir.glob(".model-*"))


def test_loader_failure_cleans_only_the_staging(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A loader failure deletes only the staging; HF already deleted its partial blob in.

    its `finally`.
    """
    config = _config(tmp_path)
    calls: list[tuple[Path, bool]] = []
    real_rmtree = model_store.shutil.rmtree

    def _tracking_rmtree(path: str | Path, *, ignore_errors: bool = False) -> None:
        calls.append((Path(path), ignore_errors))
        real_rmtree(path, ignore_errors=ignore_errors)

    monkeypatch.setattr(model_store.shutil, "rmtree", _tracking_rmtree)

    def _boom(_model: str, **kwargs: str) -> _FakeModel:
        cache = Path(kwargs["cache_folder"])
        partial = cache / "partial.incomplete"
        partial.parent.mkdir(parents=True, exist_ok=True)
        try:
            partial.write_bytes(b"x")
            raise RuntimeError("download failed")
        finally:
            # huggingface_hub 1.33.0: `tmp_path.unlink(missing_ok=True)` in the `finally`
            # of `_download_to_tmp_and_move` — the partial blob does NOT survive the process.
            partial.unlink(missing_ok=True)

    with pytest.raises(RuntimeError, match="download failed"):
        model_store.ensure_local_model(config, loader=_boom)

    assert not list(config.models_dir.glob(".model-*"))
    assert len(calls) == 1, "only the staging is cleaned; the cache is not wholly deleted"
    assert all(ignore_errors for _path, ignore_errors in calls), (
        "cleanup must not mask the loader failure with a deletion error"
    )
    assert not list(config.models_dir.rglob("*.incomplete")), "no reusable partial blobs"


def test_retry_uses_the_same_cache_dir_but_not_a_resumable_partial_blob(tmp_path: Path) -> None:
    """The cache is stable; the `.incomplete` blob is NOT resumed between runs.

    `huggingface_hub 1.33.0` downloads to `<etag>.<uuid>.incomplete` and deletes it in its
    `finally`: `Range` retries only exist INSIDE one run. The
    wizard owns cancellation (SIGINT/rollback); here only that a
    second call finds no remains of the previous attempt is checked.
    """
    config = _config(tmp_path)
    cache_paths: list[Path] = []
    partial_seen_on_retry: list[bool] = []

    def _loader(model: str, **kwargs: str) -> _FakeModel:
        cache = Path(kwargs["cache_folder"])
        cache_paths.append(cache)
        blobs = cache / "models--org--custom-model" / "blobs"
        incomplete = blobs / "model.safetensors.<uuid>.incomplete"
        try:
            blobs.mkdir(parents=True, exist_ok=True)
            incomplete.write_bytes(b"parcial")
            if len(cache_paths) == 1:
                raise RuntimeError("gate killed the download")
        finally:
            incomplete.unlink(missing_ok=True)  # real HF cleanup (v1.33.0)
        partial_seen_on_retry.append(incomplete.is_file())
        (blobs / "model.safetensors").write_bytes(b"completo")
        return _FakeModel()

    with pytest.raises(RuntimeError, match="gate killed the download"):
        model_store.ensure_local_model(config, loader=_loader)

    written = model_store.ensure_local_model(config, loader=_loader)

    expected_cache = config.models_dir / ".cache" / "org__custom-model@abc123"
    assert cache_paths == [expected_cache, expected_cache], "the cache is stable across attempts"
    assert partial_seen_on_retry == [False], "the retry does NOT resume the partial blob"
    assert not expected_cache.exists(), "once published, the cache is not reused"
    assert (written / "config.json").is_file()
    assert not list(config.models_dir.rglob("*.incomplete")), "no *.incomplete on completion"
    assert not list(config.models_dir.glob(".model-*")), "only the staging is temporary"


def test_hub_cache_is_dropped_only_after_the_snapshot_is_published(tmp_path: Path) -> None:
    """The hub cache weighs more than the model: it is deleted on publication, not before.

    A failed `save()` keeps the cache for the retry (valid blobs do not
    download again); once the stable snapshot is published, nobody reuses it.
    """
    config = _config(tmp_path)
    cache = config.models_dir / ".cache" / "org__custom-model@abc123"

    def _boom(_model: str, **_kwargs: str) -> _FakeModel:
        raise RuntimeError("download failed")

    with pytest.raises(RuntimeError, match="download failed"):
        model_store.ensure_local_model(config, loader=_boom)

    assert cache.is_dir(), "a failure leaves the cache intact for the retry"

    model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert not cache.exists(), "once the snapshot is published, the download cache is discarded"


def test_default_loader_pins_the_revision_and_the_temp_cache(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The real loader is called with `revision=<sha>` and a `cache_folder` inside `models/`."""
    config = _config(tmp_path)
    recorded: dict[str, object] = {}

    class _FakeSentenceTransformer:
        def __init__(self, model: str, **kwargs: object) -> None:
            recorded["model"] = model
            recorded.update(kwargs)

        def save(self, path: str) -> None:
            Path(path, "config.json").write_text("{}", encoding="utf-8")

    monkeypatch.setitem(
        sys.modules,
        "sentence_transformers",
        types.SimpleNamespace(SentenceTransformer=_FakeSentenceTransformer),
    )

    written = model_store.ensure_local_model(config)

    assert written == config.embedding_model_path
    assert recorded["model"] == MODEL
    assert recorded["revision"] == REVISION, "the snapshot downloads pinned"
    assert str(recorded["cache_folder"]).startswith(str(config.models_dir))
    assert recorded["device"] == config.embedding.device
    assert not list(config.models_dir.glob(".model-*"))


# --- ADR-020 §4.4: the TOML NEVER authorizes a download with third-party code -------------


def _config_with_toml_consent(tmp_path: Path) -> Config:
    """Config as if the TOML carried `[embedding] trust_remote_code = true`."""
    config = _config(tmp_path)
    return replace(config, embedding=replace(config.embedding, trust_remote_code=True))


def test_toml_trust_remote_code_never_reaches_the_download_loader(tmp_path: Path) -> None:
    """TOML `trust_remote_code = true` + incomplete snapshot ⇒ the download receives False.

    The TOML record only authorizes LOADING an already-materialized snapshot
    (ADR-020 §4.4); a new download —and thus third-party code execution— demands
    the wizard's per-run consent, arriving as an explicit parameter and never from
    `config.embedding.trust_remote_code`.
    """
    config = _config_with_toml_consent(tmp_path)
    recorded: list[dict[str, object]] = []

    def _loader(model: str, **kwargs: object) -> _FakeModel:
        recorded.append(dict(kwargs))
        return _FakeModel()

    model_store.ensure_local_model(config, loader=_loader)

    assert recorded[0]["trust_remote_code"] is False, "a download never honors the TOML"


def test_complete_snapshot_is_returned_without_download_even_with_toml_consent(
    tmp_path: Path,
) -> None:
    """TOML `true` + COMPLETE snapshot ⇒ no download: returned for loading.

    It is the only case the record authorizes without asking (ADR-020 §4.4):
    reusing what is already materialized, executing nothing new from the network.
    """
    config = _config_with_toml_consent(tmp_path)
    stable = _write_snapshot(config.embedding_model_path)
    downloaded: list[str] = []

    def _loader(model: str, **_kwargs: object) -> _FakeModel:
        downloaded.append(model)
        return _FakeModel()

    assert model_store.ensure_local_model(config, loader=_loader) == stable
    assert downloaded == [], "a complete snapshot is not re-downloaded"


def test_ensure_offline_incomplete_snapshot_raises_without_deleting_or_downloading(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Beta.13: offline gate + incomplete snapshot ⇒ typed error with NO deletion nor download.

    The wizard forces `HF_HUB_OFFLINE=1` in the gate child (the model was already
    downloaded by the HF CLI once): a defective stable one is reported with its
    defect, never discarded for a silent re-download.
    """
    from huggingface_hub.errors import LocalEntryNotFoundError

    config = _config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    (stable / "config.json").write_text("{}", encoding="utf-8")

    monkeypatch.setenv("HF_HUB_OFFLINE", "1")

    def _boom(*_args: object, **_kwargs: object) -> object:
        raise AssertionError("offline: ninguna costura de hub puede ejecutarse")

    monkeypatch.setattr(model_store, "hub_tree_paths", _boom)
    monkeypatch.setattr(model_store, "_hub_dry_run", _boom)
    monkeypatch.setattr(model_store, "_hub_snapshot", _boom)
    loaded: list[str] = []

    def _loader(model: str, **_kwargs: object) -> _FakeModel:
        loaded.append(model)
        return _FakeModel()

    with pytest.raises(LocalEntryNotFoundError, match="offline"):
        model_store.ensure_local_model(config, loader=_loader)

    assert stable.is_dir(), "the defective stable one is NOT deleted in offline mode"
    assert (stable / "config.json").is_file(), "the content stays for diagnostics"
    assert loaded == [], "the loader is never invoked with no complete snapshot"


def test_explicit_per_run_consent_still_reaches_the_download_loader(tmp_path: Path) -> None:
    """Per-run consent (the wizard's “Yes”) does pass True to the download."""
    config = _config(tmp_path)
    recorded: list[dict[str, object]] = []

    def _loader(model: str, **kwargs: object) -> _FakeModel:
        recorded.append(dict(kwargs))
        return _FakeModel()

    model_store.ensure_local_model(config, loader=_loader, trust_remote_code=True)

    assert recorded[0]["trust_remote_code"] is True, "explicit consent is not lost"


# --- TD-29: the read path demands the COMPLETE snapshot -------------


@pytest.mark.parametrize("present", [["config.json"], ["model.safetensors"]])
def test_incomplete_snapshot_raises_model_invalid(tmp_path: Path, present: list[str]) -> None:
    """Interrupted download: the directory has something, but not what loading demands."""
    config = _config(tmp_path)
    stable = config.embedding_model_path
    stable.mkdir(parents=True)
    for name in present:
        (stable / name).write_bytes(b"x")

    with pytest.raises(embedder.EmbedderModelError, match="tepochcalli config embedder"):
        embedder.require_local_model(config)


def test_snapshot_of_another_revision_raises_model_invalid(tmp_path: Path) -> None:
    """A complete snapshot of ANOTHER revision (HF hub layout) is not the pinned one."""
    config = _config(tmp_path)
    snapshot = _write_snapshot(
        config.models_dir / f"models--{MODEL.replace('/', '--')}" / "snapshots" / OTHER_REVISION
    )
    config.embedding_model_path.symlink_to(snapshot, target_is_directory=True)

    with pytest.raises(embedder.EmbedderModelError, match="tepochcalli config embedder"):
        embedder.require_local_model(config)


def test_complete_snapshot_is_accepted_by_the_read_path(tmp_path: Path) -> None:
    """The legitimate case (manifest + weights) still passes — it is the one the whole.

    suite uses.
    """
    config = _config(tmp_path)
    written = _write_snapshot(config.embedding_model_path)

    assert embedder.require_local_model(config) == written


# --- C6 W1: REAL progress denominator, with no invented percentages --------------------


def test_pending_bytes_sums_only_files_that_will_download() -> None:
    """`dry_run=True`: the sum uses `file_size` ONLY of `will_download` entries."""
    entries = [
        _dry_entry(10_000, will_download=False),  # already cached
        _dry_entry(250),
        _dry_entry(750),
    ]

    assert model_store._pending_download_bytes(entries) == 1_000


def test_pending_bytes_is_unknown_when_a_pending_file_has_no_size() -> None:
    """A `file_size: None` makes the total unknown: inventing it would be a fake `%`."""
    entries = [_dry_entry(250), _dry_entry(None)]

    assert model_store._pending_download_bytes(entries) is None


def test_dry_run_denominator_and_patterns_exclude_the_heavy_formats(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """The total comes from the dry-run and the tree patterns exclude onnx/openvino/tf.

    `pytorch_model.bin` is a REAL weight (`_WEIGHT_FILES`): NOT excluded — before a
    substring `"pytorch"` marker threw it away and prefetch did not download it.
    """
    config = _config(tmp_path)
    tree = [
        "config.json",
        "model.safetensors",
        "onnx/model.onnx",
        "openvino/model.xml",
        "tf_model.h5",
        "pytorch_model.bin",
    ]
    recorded: dict[str, object] = {}
    monkeypatch.setattr(model_store, "hub_tree_paths", lambda _repo, _rev: list(tree))

    def _dry(_repo: str, _rev: str, _cache: str, allow: list[str]) -> list[object]:
        recorded["dry_patterns"] = list(allow)
        return [_dry_entry(300), _dry_entry(9_999, will_download=False)]

    def _snapshot(_repo: str, _rev: str, _cache: str, allow: list[str], tqdm_class: type) -> None:
        recorded["snap_patterns"] = list(allow)
        recorded["tqdm_class"] = tqdm_class

    monkeypatch.setattr(model_store, "_hub_dry_run", _dry)
    monkeypatch.setattr(model_store, "_hub_snapshot", _snapshot)
    expected = ["config.json", "model.safetensors", "pytorch_model.bin"]

    with caplog.at_level(logging.INFO):
        model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert recorded["dry_patterns"] == expected
    assert "pytorch_model.bin" in recorded["dry_patterns"], "a real weight is not excluded"
    assert recorded["snap_patterns"] == expected
    assert "300 bytes" in caplog.text
    seen: dict[str, object] = {}
    tqdm_class = recorded["tqdm_class"]
    hub_tqdm = next(c for c in tqdm_class.__mro__ if c.__module__ == "huggingface_hub.utils.tqdm")
    real_init = hub_tqdm.__init__

    def _spy(self: object, *args: object, **kwargs: object) -> None:
        seen.update(kwargs)
        real_init(self, *args, **kwargs)  # type: ignore[arg-type, no-untyped-call]

    monkeypatch.setattr(hub_tqdm, "__init__", _spy)
    tqdm_class(desc="x", total=1, disable=True)  # type: ignore[operator]
    assert seen["file"] is sys.stderr, "progress goes to stderr, never to stdout"


def test_stderr_tqdm_keeps_writing_when_stderr_is_not_a_tty(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The wizard drains stderr through a pipe: the bar cannot auto-disable.

    HF passes `disable=None` (`_create_progress_bar`, pin v1.33.0) and `tqdm` 4.70.1
    turns the bar off when `file` is not a TTY (`tqdm/std.py:979-980`).
    """
    assert not sys.stderr.isatty(), "the scenario under test is non-TTY stderr"

    bar = model_store._progress_class(4)(total=4, disable=None)  # what HF injects
    # Looked at BEFORE `close()`: tqdm auto-disables itself at `close()` (double-close
    # guard), so afterwards it would always be True and the test would prove nothing.
    assert bar.disable is False, "non-TTY cannot disable the bar"
    bar.update(2)
    bar.close()

    err = capsys.readouterr().err
    assert "50%" in err, "an update leaves its status line"
    assert "\r" in err, "tqdm separates updates with \\r"
    assert "\x1b" not in err, "no ANSI: the drain interprets no colours"


@pytest.mark.parametrize(
    ("tree", "expected"),
    [
        (
            [
                "config.json",
                "model.safetensors",
                "onnx/model.onnx",
                "openvino/model.onnx",
                "openvino_model.bin",
                "openvino_model.xml",
                "tokenizer.json",
            ],
            ["config.json", "model.safetensors", "tokenizer.json"],
        ),
        (
            [
                "1_Pooling/config.json",
                "config.json",
                "flax_model.msgpack",
                "pytorch_model.bin",
                "sentence_bert_config.json",
                "tf_model.h5",
            ],
            [
                "1_Pooling/config.json",
                "config.json",
                "pytorch_model.bin",
                "sentence_bert_config.json",
            ],
        ),
    ],
)
def test_allow_patterns_come_only_from_the_tree_and_the_format_globs(
    tree: list[str], expected: list[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    """The filter is FORMAT: with no IDs nor sizes, the same code serves every repo.

    Two different trees (one with `openvino_model.*` at the ROOT, another without it): what
    downloads is exactly `tree - globs`, and real weights survive.
    """
    monkeypatch.setattr(model_store, "hub_tree_paths", lambda _repo, _rev: list(tree))

    assert model_store._download_allow_patterns(MODEL, REVISION) == expected


def test_unknown_total_emits_status_text_without_a_percentage(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    """With no known total: status text and bar with no `{percentage}` (never a fake %)."""
    config = _config(tmp_path)
    recorded: dict[str, object] = {}
    monkeypatch.setattr(model_store, "_hub_dry_run", lambda *_args: [_dry_entry(None)])

    def _snapshot(_repo: str, _rev: str, _cache: str, _allow: list[str], tqdm_class: type) -> None:
        recorded["tqdm_class"] = tqdm_class

    monkeypatch.setattr(model_store, "_hub_snapshot", _snapshot)

    with caplog.at_level(logging.INFO):
        model_store.ensure_local_model(config, loader=lambda _m, **_k: _FakeModel())

    assert "unknown size" in caplog.text
    assert "%" not in caplog.text
    seen: dict[str, object] = {}
    tqdm_class = recorded["tqdm_class"]
    hub_tqdm = next(c for c in tqdm_class.__mro__ if c.__module__ == "huggingface_hub.utils.tqdm")
    real_init = hub_tqdm.__init__

    def _spy(self: object, *args: object, **kwargs: object) -> None:
        seen.update(kwargs)
        real_init(self, *args, **kwargs)  # type: ignore[arg-type, no-untyped-call]

    monkeypatch.setattr(hub_tqdm, "__init__", _spy)
    tqdm_class(desc="x", total=1, disable=True)  # type: ignore[operator]
    assert "{percentage}" not in str(seen["bar_format"])
    assert seen["file"] is sys.stderr


@pytest.mark.parametrize(
    ("total", "expected"),
    [(None, "unknown size"), (0, "no pending downloads")],
)
def test_status_is_text_only_without_a_known_positive_total(
    total: int | None, expected: str
) -> None:
    """Neither `None` nor zero can become a percentage."""
    message = model_store._download_status("org/model", REVISION, total)

    assert expected in message
    assert "%" not in message
