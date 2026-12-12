# Ejecución — Phase 6.13: Etapas por operación del wizard CLI

> Plan: `tasks/plan.md`. Cada bloque es una tajada; se ejecuta **en orden** y cada una cierra con su
> commit atómico antes de abrir la siguiente. Branch: `fix/tui-issues`. **Sin push, sin tag, sin
> Release, sin PyPI.**
>
> Leyenda: `[ ]` pendiente · `[~]` en curso · `[x]` cerrada (con commit) · `[!]` bloqueada (anotar el
> motivo debajo).

## Reglas permanentes de la ola

* [ ] Todo comando por receta del `Justfile`. Prohibidos `uv`/`pytest`/`cargo`/`python` crudos.
* [ ] `CARGO_TARGET_DIR` bajo `/tmp/opencode/` (las recetas `rust-*` ya lo fijan).
* [ ] Nada en segundo plano (`&`, `nohup`, `disown`, `setsid`).
* [ ] Un commit por tajada: `type: resumen` ≤72 col + trailer `Co-Authored-By: Huitzilopochtli <dev@fisherk2.com>`.
* [ ] ADR *Accepted* no se re-edita: cualquier desviación de contrato ⇒ ADR/enmienda nuevo + fila en `docs/BACKLOG.md` §8.
* [ ] La UI V-01…V-19 no cambia: solo la mecánica interna.

---

## S1 — `MODEL_DIR` canónico y payload

**Estado: [x] cerrada (`eb20fcb`).**

* [ ] **S1.1** Python: `flow/tepochcalli_flow/config.py` resuelve `Config.models_dir` desde la env
      `MODEL_DIR` (relativa al vault o absoluta dentro); default `.tepochcalli/models` + DEBUG, cero fallo.
* [ ] **S1.2** Python: `mcp/tepochcalli_mcp/diagnostics.py` — `MODEL_DIR` en `KNOWN_ENV` y publicado en
      `rag_status.config`.
* [ ] **S1.3** Python: frontera B′ — `..`/symlink ⇒ `VALIDATION_ERROR` antes del primer escrito; fuera de
      `.tepochcalli/` pero dentro del vault ⇒ warning en `config.problems`.
* [ ] **S1.4** Python: `tests/unit/test_model_dir.py` (nuevo) — default, override, B′ y warning.
* [ ] **S1.5** Payload: `obsidian-workspace/opencode.json` → `"MODEL_DIR": ".tepochcalli/models"`.
* [ ] **S1.6** Payload: espejo `crates/tepochcalli/wheel-data/data/obsidian-workspace/opencode.json` con el
      mismo valor.
* [ ] **S1.7** Payload: `.gitignore` gana `.tepochcalli-staging*/` y `.tepochcalli-backup-*/`.
* [ ] **S1.8** Payload: regla `edit` deny `*.tepochcalli-staging*` (el deny de lectura del backup ya existe).
* [ ] **S1.9** `tests/unit/test_payload_permissions.py` actualizado si el gate lo exige.

**CP-1** · [x] `just python-test-file payload_permissions` · [x] `just python-test-file model_dir` ·
[x] `just test-mcp-wire` · [x] `just rust-wheel-verify` · [x] `just quality` · [x] `git -C <vault> status --porcelain` vacío ·
[x] fila en `docs/BACKLOG.md` §8 + TD-84 cerrada · [x] **commit** (`eb20fcb`)

---

## S2 — Descarga por CLI de HuggingFace

**Estado: [x] cerrada (`f279382`).**

* [ ] **S2.1** Módulo de descarga: `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha>
      --exclude … --local-dir <MODEL_DIR>/<slug>@<sha>`, cwd = `state_dir()`, `uvx` del host.
* [ ] **S2.2** SHA del HEAD vía `hf models info <id> --format json`.
* [ ] **S2.3** Total de la barra vía `--dry-run`; sin red ⇒ estado sin `%`.
* [ ] **S2.4** `tqdm` del stderr del hijo → barra (patrón b9).
* [ ] **S2.5** SIGINT ⇒ killpg, `pgrep -f hf` vacío, purga solo parciales, conserva el snapshot completo.
* [ ] **S2.6** `.cache/huggingface/` queda dentro del snapshot; `find <MODEL_DIR> -name '*.onnx'` = 0.
* [ ] **S2.7** `application/embedder_gate.rs` separa gate de descarga (el gate sobrevive, se mueve a I5).
* [ ] **S2.8** `crates/tepochcalli/tests/int_model_download.rs` (nuevo, `ProcessRunner` fake);
      `int_download_cancel.rs` reescrito.

**CP-2** · [x] `just rust-test-filter download` · [x] `just rust-test-filter gate` · [x] `just rust-ci` ·
[x] fila en §8 · [x] **commit** (`f279382`)

---

## S3 — Install por etapas I1–I5

**Estado: [x] cerrada (`f93556a`).**

* [ ] **S3.1** `domain/phase.rs` → etapas por operación (I/U/C/D/R); `grep "F[1-8]"` vacío en `src/`.
* [ ] **S3.2** `cli/install_phases.rs` reescrito con literales de etapa y literales de UI del ADR-023.
* [ ] **S3.3** I1: unión de árboles (payload gana), merge de `opencode.json` por clave, define `MODEL_DIR`.
* [ ] **S3.4** I3 escribe solo `tepochcalli.toml` (modelo + `device`).
* [ ] **S3.5** I4: puerta V-19; `--non-interactive` acepta con WARN; «No» ⇒ V-18.
* [ ] **S3.6** I5: deps + gate `test-embed` + `index-meta.json` con `revision` + verificación estructural.
* [ ] **S3.7** Flags: `--skip-model`, `--resume` por etapa.
* [ ] **S3.8** `.install-state` legacy (b10) mapeado a etapas nuevas sin abortar la re-entrada.
* [ ] **S3.9** División de ficheros >500 (`install.rs` 793, `installer.rs` 620, `phase8.rs` 649,
      `install_phases.rs` 706).
* [ ] **S3.10** `specs/spec-installer-wizard.md` dividida (<500) con enlaces re-indexados (TD-83).
* [ ] **S3.11** 323 tests reescritos con `Stage` (`e2e_install_*`, `int_install_f4_f5`, `int_phase_f7/f8`,
      `int_cancel_*`, `int_rollback_*`).

**CP-3** · [x] `just rust-ci` · [x] `just quality` · [x] `just md-lint` · [x] `tests/int_architecture.rs` ·
[x] `grep "F[1-8]" crates/tepochcalli/src` (solo histórico comentado) · [x] TD-83/TD-85 cerradas ·
[x] fila en §8 · [x] **commit** (`f93556a`)

---

## S4 — Update por etapas U1–U5

**Estado: [x] cerrada (`cb82042`).**

* [ ] **S4.1** U1: backup `.tepochcalli-backup-<UTC>/` con exactamente 2 ficheros (`tepochcalli.toml`,
      `opencode.json`).
* [ ] **S4.2** U2: refresh gestionado — conserva `[embedding]`/`api_key`; actualiza `.example` si cambió.
* [ ] **S4.3** U3: solo `.tepochcalli/`, `.opencode/`, `opencode.json`; `AGENTS.md` y `MODEL_DIR` intocables.
* [ ] **S4.4** U3: excepción `.gitignore` de 2 líneas solo si faltan.
* [ ] **S4.5** U4: puerta V-19; U5: deps.
* [ ] **S4.6** Rollback: restaura los 2 configs byte-a-byte y purga el staging.
* [ ] **S4.7** V-17 avisa de configs sobrescritas + ruta del backup.
* [ ] **S4.8** `e2e_update.rs` (7 tests), `int_rollback_integrity.rs`, `int_staging.rs` reescritos.
* [ ] **S4.9** `grep "journal\|\.bak"` vacío; `tepochcalli-backup` solo en la ruta de update.

**CP-4** · [x] `just rust-ci` · [x] `just quality` · [x] dos Updates ⇒ dos backups · [x] SIGINT en U3 ⇒
byte-a-byte · [x] fila en §8 · [x] **commit** (`cb82042`)

---

## S5 — Change Embedder C1–C3 y Delete D1–D3

**Estado: [x] cerrada (`e7fb0ae`).**

* [ ] **S5.1** C1: lista snapshots con nombre, dir y GB (<3 s), badge `update`/`install`.
* [ ] **S5.2** C2: nuevo `<slug>@<sha>`; el snapshot viejo sobrevive (acumulación).
* [ ] **S5.3** C3: escribe `[embedding]` y V-17 avisa «índice obsoleto hasta `index_refresh`».
* [ ] **S5.4** D1: badge `delete`; D2: borra el modelo activo; D3: vacía las variables del TOML
      (API ⇒ `api_key` + ID/proveedor).
* [ ] **S5.5** V-17 de D2: nombra el eliminado y su ubicación, lista los que quedan.
* [ ] **S5.6** `application/swap.rs` y `application/embedder_gc.rs` borrados; `--keep-previous` muerto;
      `grep "embedder_gc\|gc_old_model\|keep_previous"` vacío.
* [ ] **S5.7** `int_embedder_stages.rs` nuevo; `int_swap_*` y `e2e_swap_cli.rs` retirados;
      `e2e_maintenance.rs` ajustado.

**CP-5** · [x] `just rust-ci` · [x] `just quality` · [x] acumulación verificada · [x] fila en §8 · [x] **commit** (`e7fb0ae`)

---

## S6 — Remove por etapas R1–R4

**Estado: [x] cerrada (`4d145ab`).**

* [ ] **S6.1** R1: lista con badge `delete` (<3 s).
* [ ] **S6.2** R2: borra `.opencode/` + `opencode.json`; R3: borra `MODEL_DIR`; R4: borra `.tepochcalli/`.
* [ ] **S6.3** V-18 de Remove sin promesa de restore (revisar el texto literal, no solo el código).
* [ ] **S6.4** SIGINT en R3 ⇒ menú ofrece «Finish removal» y completa R3–R4.
* [ ] **S6.5** V-17 lista borrado y conservado (notas, `00-resources/`).
* [ ] **S6.6** `e2e_desinstall_large_venv.rs` (+ finish-removal) y `int_cancel_scopes.rs` reescritos.

**CP-6** · [x] `just rust-ci` · [x] `just quality` · [x] fila en §8 · [x] **commit** (`4d145ab`)

---

## S7 — Log por niveles y selector CUDA

**Estado: [x] cerrada (`15c2612`).**

* [ ] **S7.1** `Cargo.toml`: `tracing` 0.1.44 + `tracing-subscriber` 0.3.23 + `tracing-appender` 0.2.5;
      `just rust-lock`.
* [ ] **S7.2** `adapters/logging.rs`: archivo `run-<pid>.log` en `state_dir()` + trail; timer UTC propio.
* [ ] **S7.3** Trail `[HH:MM:SS.mmm LEVEL etapa]` en V-06/V-09/V-13/V-15/V-16/V-18, etiquetado por etapa.
* [ ] **S7.4** Default por versión (beta⇒DEBUG, estable⇒WARN) y precedencia `TEPOCHCALLI_LOG` > `RUST_LOG`.
* [ ] **S7.5** Redacción de `hf_…`/`sk-…` en archivo y trail; unit del `MakeWriter` redactor.
* [ ] **S7.6** Selector CPU/CUDA/`cuda:N` visible en V-08, V-10 y V-14; `--device cuda:0` ⇒ TOML.
* [ ] **S7.7** Revisión de `security-auditor` sobre el scrub de secretos.

**CP-7** · [x] `just rust-ci` · [x] `just rust-wheel-verify` · [x] `just quality` ·
[x] `grep -E 'hf_[A-Za-z]|sk-' <log>` = 0 · [x] fila en §8 · [x] **commit** (`15c2612`)

---

## Cierre de ola

**Estado: [x] cerrada (este commit).**

* [x] **C1** `docs/BACKLOG.md` §8: filas por tajada + fila de cierre de la Phase 6.13.
* [x] **C2** `docs/TECH_DEBT.md`: TD-83, TD-84 y TD-85 cerradas con evidencia.
* [x] **C3** Specs: passadas `declarado` → `medido` donde hubo medida real.
* [x] **C4** `docs/WORKFLOW.md`: fila de cierre en §2 + retirada del summary de §Fases pendientes.
* [x] **C5** Bump one-version a `0.1.0-beta.11` + `## [0.1.0-beta.11]` en `CHANGELOG.md`.
* [x] **C6** `just ci` (local) · `just coverage` (local, una vez) · `just md-lint` · `just mermaid-check`.
* [x] **C7** Revisión de `code-reviewer` sin hallazgos bloqueantes.
* [x] **C8** Commit de cierre firmado con `Moctezuma <dev@fisherk2.com>`.

**CP-8** · [x] todo verde · [x] **sin** tag · [x] **sin** Release · [x] **sin** PyPI · [x] **sin** push ·
[x] publicación solo con orden expresa del dueño

---

## Registro de la ola

| Tajada | Commit | Fecha | Gates | Notas |
| --- | --- | --- | --- | --- |
| S1 | `eb20fcb` | 2026-12-08 | quality 771, wire 28, wheel-verify | MODEL_DIR plural + payload; ADR-025 |
| S2 | `f279382` | 2026-12-08 | rust-ci 64 targets | downloader `uvx hf`, gate intacto |
| S3 | `f93556a` | 2026-12-08 | rust-ci 64 targets, quality 771 | Install I1–I5, split specs, 323 tests |
| S4 | `cb82042` | 2026-12-08 | rust-ci, quality | Update U1–U5, backup 2 ficheros |
| S5 | `e7fb0ae` | 2026-12-08 | rust-ci 60 targets, quality 771 | Change/Delete, retiros swap/GC, TD-85 |
| S6 | `4d145ab` | 2026-12-08 | rust-ci 60 targets, quality 771 | Remove R1–R4, Finish removal |
| S7 | `15c2612` | 2026-12-08 | rust-ci 648/184, wheel-verify, quality 771 | log tracing + CUDA, auditoría GO |
| Cierre | (este commit) | 2026-12-08 | CP-8: ci, coverage 96 % (983), md-lint 83, mermaid-check, review GO | bump beta.11 + CHANGELOG + cierre documental |
