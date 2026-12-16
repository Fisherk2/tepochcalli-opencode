# tasks/plan.md — beta.20

## Phase 6.14 (beta.20) — Pins-first: refresco total, batching API acotado, 429 honesto y Update sin flip diferido

> Fuente: informe completo del multi-agent-systems-architect, transcrito en esta sección, sobre el
> diagnóstico de campo beta.19 ([docs/diagnosis/beta19-field-report.md](../../docs/diagnosis/beta19-field-report.md)).
> Decisiones congeladas en el informe: orden cerrado **S-pins → S-batch → S-gate429 → S-update →
> S-close**; batch API **64 nativo** de la op, aprobado por el dueño en CP-B20-2 (SP1 verde: Go
> acepta 128; SP4: `max_batch_size=64` interno fijo, sin parámetro); ADR-029 nace *Proposed* en T10 y solo pasa a *Accepted* por FTR del dueño en CP-B20-2;
> SP1 lo ejecuta **solo el dueño, con su clave**, y no bloquea. Reglas permanentes: Justfile-first,
> `CARGO_TARGET_DIR` bajo `/tmp/opencode/`, nada en segundo plano, commit ≤72 columnas + trailer,
> ADR *Accepted* no se re-edita, sin tag, sin Release, sin PyPI y sin `push` en esta fase.
>
> Este plan **no autoriza la ejecución**: describe, desglosa y verifica. La ejecución queda bloqueada
> en **CP-B20-2** (sin FTR del dueño sobre ADR-029/FZ-1…FZ-4 no hay relock, T11) y en **CP-B20-6**
> (sin OK expreso: ni README, ni tag, ni Release, ni PyPI, ni `push`). La lista ejecutable vive en
> `tasks/todo.md` §beta.20.

### §0 — Datos verificados

| Pieza | Dato | Consecuencia en el plan |
| --- | --- | --- |
| `specs/spec-rag-engine.md` | 494 líneas | Tramo <500: FZ-2 contrae primero ≥ líneas de la enmienda + ≥10 de margen; `wc -l` <500 en la misma tarea |
| `specs/spec-mcp-server.md` | 487 líneas | Tramo <500: FZ-1 contrae primero ≥ líneas de la enmienda + ≥10 de margen; `wc -l` <500 en la misma tarea |
| `specs/spec-embeddings.md` | 493 líneas | Tramo <500: FZ-3 contrae primero ≥ líneas de la enmienda + ≥10 de margen; `wc -l` <500 en la misma tarea |
| `specs/spec-installer-wizard.md` | 493 líneas | Tramo <500: FZ-4 contrae primero ≥ líneas de la enmienda + ≥10 de margen; `wc -l` <500 en la misma tarea |
| `specs/spec-vault-structure.md` | 321 líneas | Fuera de FZ: el marker vive en `.tepochcalli/` existente, sin cambio de layout |
| `app_chunks.py` | 499 líneas | S-batch no añade líneas netas: helper a módulo nuevo o contraer <480 |
| `app.py` | 813 líneas | Tramo 701–1000 con advertencia: preferir módulo nuevo `latency_gate.py` |
| `config.py` | 669 líneas | Tramo 501–700: solo mapeos puntuales (T22), sin crecer por encima del tramo |
| `installer_venv.rs` | 1226 líneas | >1000: **NO crecer**; el marker vive en el módulo nuevo `installed_extra.rs` |
| Bump espejo beta.19 | 16 ficheros exactos | La lista exacta de T25 sale de `413c5f9`; los históricos de diagnosis no se tocan |
| ADR-029 | No existe | Se crea *Proposed* en T10; *Accepted* solo por FTR del dueño en CP-B20-2 |

### Grafo de dependencias y paralelismos

```mermaid
graph TB
    SP1["SP1 probe batch gateway (solo el dueño, con su clave)"]
    SP2["SP2 cancelacion real del pin (scratch)"]
    SP3["SP3 num_retries=0 en litellm pineado (scratch)"]
    SP4["SP4 imports privados cocoindex 1.4.0 (scratch)"]
    SP5["SP5 indices torch 2.15 y rangos CC (scratch)"]
    SCRATCH["T00 harness scratch /tmp/opencode (sin mutar el repo)"]
    SCRATCH --> SP2
    SCRATCH --> SP3
    SCRATCH --> SP4
    SCRATCH --> SP5
    SP2 --> FZ1["FZ-1 spec-mcp-server (gate 429 y search)"]
    SP3 --> FZ1
    SP2 --> FZ2["FZ-2 spec-rag-engine (batch y cota del gate)"]
    SP4 --> FZ3["FZ-3 spec-embeddings (hub 2.x, litellm, torch)"]
    SP5 --> FZ3
    SP5 --> FZ4["FZ-4 spec-installer-wizard (marker, V-19, HF_PIN, uv)"]
    SP4 --> FZ5["FZ-5 ADR-029 Proposed (refina ADR-011/018/020/027/028)"]
    SP5 --> FZ5
    FZ1 --> CPB["CP-B20-2 dueno acepta ADR-029 (bloquea el relock)"]
    FZ2 --> CPB
    FZ3 --> CPB
    FZ4 --> CPB
    FZ5 --> CPB
    CPB --> PINS["S-pins T11-T19 (uv en commit separado al final)"]
    PINS --> BATCH["S-batch T20 (batch 64 nativo, Python)"]
    PINS --> GATE["S-gate429 T21-T22 (Python, tras S-batch: comparte app.py y embedder.py)"]
    PINS --> UPD["S-update T23-T24 (Rust, independiente en paralelo)"]
    SP1 -.-> B64["SP1 verde (Go acepta 128): batch 64 nativo aprobado en CP-B20-2"]
    BATCH --> CLOSE["S-close T25-T27"]
    GATE --> CLOSE
    UPD --> CLOSE
```

Paralelismos:

* SP2 ∥ SP3 ∥ SP4 ∥ SP5 (seams distintos, worktree scratch cada uno); SP1 asíncrono del dueño, no
  bloquea.
* FZ-1…4 en paralelo por fichero; FZ-5 tras SP4/SP5 y FZ-1…4; CP-B20-2 bloquea S-pins.
* S-update Rust ∥ S-batch→S-gate429 (Python) tras S-pins: cero ficheros comunes; S-batch→S-gate429
  secuenciales (comparten `app.py` y test-engine).
* `uv` en commit separado al final de S-pins (T19, tras T11–T18 verdes).

### Tareas T00–T27

Formato por tarea, igual que las tajadas de §4: objetivo/instrucciones, aceptación, verificación y
ficheros. Los checkpoints CP-B20-1…6 aparecen entre los grupos que cierran.

#### T00 — Harness scratch spikes

**Objetivo/Instrucciones.** Worktree `/tmp/opencode/beta20-<SPn>` @`da21160`, recetas `just` desde
scratch, prohibido `uv`/`cargo`/`python` crudo en el repo principal, sin leer TOML con `api_key`
(dummy por env), retirar el worktree al cerrar. **Aceptación:** status vacío. **Verificación:**
`git status --porcelain` vacío. **Ficheros:** sin ficheros versionados.

#### T01 — SP2 cancelación real del pin

**Objetivo/Instrucciones.** Fake embed que duerme >ventana (clase 18276 ms); `wait_for(threshold)`
sobre `await` del gate (`app.py:275-295`, op `app.py:222-225`); medir si cancela el HTTP o abandona la
espera (contrastar `shield` en `embedder.py:369-380`); veredicto binario registrado (bound de ejecución
vs bound de respuesta); repetir la micro-medida tras el relock a 1.4.0 en T17/T21.
**Verificación:** en scratch, `just python-test-file` con el patrón del spike. **Ficheros:** solo
scratch, sin ficheros versionados.

#### T02 — SP3 `num_retries=0` en litellm pineado

**Objetivo/Instrucciones.** Op de lectura `backend.py:268-273` (`timeout=120`) con `num_retries=0` vía
kwargs de `LiteLLMEmbedder`, fake 429: ¿emerge `RateLimitError` al primer intento? En litellm 1.110.4
**y** en el destino 1.113.5; elegibilidad 3a/3b por versión; si 3a falla en destino, FZ-1 congela 3b
(directa tipo probe `embedder_probe.rs:63-90`, pérdida de resiliencia + excepción D59). **Ficheros:**
solo scratch.

#### T03 — SP4 imports privados cocoindex 1.4.0

**Objetivo/Instrucciones.** En scratch, subir solo `cocoindex` (`just payload-lock` + `python-sync`),
importar el flow (`app.py:62-63` `DeadlineExceededError`/`default_env_loop`) y correr las suites
gate/breaker. **Aceptación:** las rutas existen, o lista exacta de rutas nuevas para FZ-3/ADR-029/T17.
**Ficheros:** solo scratch (lock descartado al retirar el worktree).

#### T04 — SP5 índices torch

**Objetivo/Instrucciones.** Consultar `download.pytorch.org/whl/{cpu,cu126,cu130,rocm7.14}` sin
descargar wheels; tabla extra→versión (esperado divergente: `cpu`/`rocm714` 2.15.0, `cu126`/`cu130`
quedan 2.14.1) + rangos de compute capability para FZ-3. **Ficheros:** solo scratch; la tabla viaja a
FZ-3/FZ-5 como dato, no como fichero.

#### T05 — SP1 probe batch gateway (solo el dueño)

**Objetivo/Instrucciones.** Probe de batch 64/128 contra el gateway **con la clave del dueño**, que
devuelve solo acepta/rechaza; los agentes nunca lo ejecutan ni ven la credencial; no bloquea (el
arranque es batch 64 nativo). **Ficheros:** ninguno; el resultado anotado es acepta/rechaza, sin secreto.

**CP-B20-1** · informe de spikes sin secretos · SP1 verde (Go acepta 64/128; OpenRouter 429 no concluyente) · `git status
--porcelain` vacío · worktrees retirados · sin commit.

#### T06 — FZ-1 `spec-mcp-server` (487 líneas hoy)

**Objetivo/Instrucciones.** Contraer primero; enmienda del gate single-shot
`cause ∈ {latency_gate, rate_limited}` sin `E_*` nuevo, bound según el veredicto SP2 declarado,
`search` 3a/3b según SP3, y retirar la afirmación D-GATE2 falsada (`:430`). **Aceptación:** `wc -l`
<500 y la enmienda nombra SP2/SP3. **Verificación:** `just md-lint` + `wc -l`. **Ficheros:**
`specs/spec-mcp-server.md`.

#### T07 — FZ-2 `spec-rag-engine` (494 líneas hoy)

**Objetivo/Instrucciones.** Contraer primero; batch 64 nativo sobre el batcher de la op
(`max_batch_size=64` interno fijo, sin parámetro), `max_inflight=4` intacto, breaker/digest/
`_EmbedPhaseError` preservados, breaker cuenta lotes W=3, local intacto, cota del gate (`:482`)
corregida; batch 64 aprobado por el dueño en CP-B20-2 (SP1 verde, Go acepta 128). **Aceptación:**
`wc -l` <500. **Verificación:** `just md-lint` + `wc -l`. **Ficheros:** `specs/spec-rag-engine.md`.

#### T08 — FZ-3 `spec-embeddings` (493 líneas hoy)

**Objetivo/Instrucciones.** Contraer primero; litellm 1.113.5 (ADR-029), hub 2.7.0 en venv + `HF_PIN`
(`hf_cli.rs:30`), torch divergente según SP5, mypy 2.4.1 `--strict`, sentence-transformers 6.3.0 /
transformers 5.27.1, cocoindex 1.4.0 condicionado a SP4, riesgo gateway declarado como no verificado.
**Aceptación:** `wc -l` <500. **Verificación:** `just md-lint` + `wc -l`. **Ficheros:**
`specs/spec-embeddings.md`.

#### T09 — FZ-4 `spec-installer-wizard` (493 líneas hoy)

**Objetivo/Instrucciones.** Contraer primero; extra efectivo persistido (marker en `.tepochcalli/` o
derivado del torch presente; re-sonda si falta o no casa), reuso U5, V-19 anuncia el flip, re-sonda
solo en Install/cambio explícito, `config embedder` solo TOML/marker (nunca sync del venv), uv
0.13.16 en commit separado con re-verificación del quirk. **Aceptación:** `wc -l` <500.
**Verificación:** `just md-lint` + `wc -l`. **Ficheros:** `specs/spec-installer-wizard.md`.

#### T10 — FZ-5 ADR-029 *Proposed*

**Objetivo/Instrucciones.** Crear `docs/adr/adr-029-refresco-pins-beta20.md` con la plantilla del
repo (contexto del diagnóstico §D, tabla destino por superficie, divergencia torch de SP5, cocoindex
condicionado a SP4, huecos OSV/toolchain, triggers); fila *Proposed* en el Decision Index de
`docs/ARCHITECTURE.md`; refina ADR-011/018/020/027/028 sin re-editarlos; ningún pin tocado.
**Verificación:** `just md-lint`. **Ficheros:** el ADR nuevo + `docs/ARCHITECTURE.md` (solo la fila).

**CP-B20-2 ⛔** · `just md-lint` verde · `wc -l` <500 ×4 specs · **pregunta al dueño: ¿acepta
ADR-029 (Proposed→Accepted) y FZ-1…FZ-4?** Sin FTR no hay T11; la aceptación se registra en el ADR
(fecha + FTR) en el commit de cierre de la tanda documental.

#### T11 — maturin 1.16.0 ×3

**Objetivo/Instrucciones.** Pin en los tres sitios (`crates/.../pyproject.toml:9`, `Justfile:463`,
`wheels.yml:69`) en un solo commit; re-probar el shortcut de `Justfile:458-462` dos corridas (anotar
la retirada posterior si ya no falla, no en este commit). **Verificación:** `just rust-wheel-verify` +
`just rust-ci`. **Ficheros:** `crates/tepochcalli/pyproject.toml`, `Justfile`,
`.github/workflows/wheels.yml`.

#### T12 — hub 2.7.0 venv + `HF_PIN`

**Objetivo/Instrucciones.** Vía sentence-transformers 6.3 / transformers 5.27 (constraint
`hub>=2.4,<3` si resolver lo pide), `HF_PIN` de `hf_cli.rs:30` (+ `:4,78`, tests `:337,359,379`) a
2.7.0; re-verificar `snapshot_download`/CLI contra la doc 2.x (Context7 `huggingface_hub`).
**Verificación:** `just python-sync`, `just payload-lock-check`, `just rust-test-filter
model_download`, `just quality`. **Ficheros:** lock del payload, `crates/tepochcalli/src/adapters/
hf_cli.rs`.

#### T13 — ruff 0.17.7 doble pin

**Objetivo/Instrucciones.** `Justfile:47` (uvx) + dev en `pyproject.toml` en el mismo commit; los
hallazgos se corrigen en el commit o se revierte el pin, nunca un pin solo. **Verificación:**
`just python-lint` + `just python-fmt-check`. **Ficheros:** `Justfile`, `pyproject.toml` (dev).

#### T14 — torch divergente según SP5

**Objetivo/Instrucciones.** `cpu`/`rocm714` → 2.15.0, `cu126`/`cu130` quedan 2.14.1, rocm 7.14.1;
solo el extra `cpu` es verificable en esta máquina (hueco declarado en el commit y en ADR-029).
**Verificación:** `just payload-lock` (diff completo inspeccionado), `just python-sync`,
`just bench-smoke`, `just test-engine`. **Ficheros:** lock del payload (extras torch).

#### T15 — litellm 1.113.5 + suelos

**Objetivo/Instrucciones.** litellm `>=1.113.5,<1.114` + suelos `filelock`/`soupsieve>=4`/
`otel>=1.45.2`/`pillow>=13` a las últimas versiones de §D (autorizado por ADR-029 *Accepted*).
**Verificación:** diff de `just payload-lock`, `just python-sync`, `just test-mcp-tools`,
`just test-mcp-wire`. **Ficheros:** lock del payload.

#### T16 — dev: mypy 2.4.1 + pytest/coverage/xdist

**Objetivo/Instrucciones.** `mypy==2.4.1` + pytest/coverage/xdist en sus últimas versiones; si
`--strict` rompe, corregir anotaciones en el mismo commit (sin overrides) o revertir mypy dejando
constancia en ADR-029; nunca relajar el gate. **Verificación:** `just python-typecheck` +
`just python-test-unit`. **Ficheros:** `pyproject.toml` (dev) y, solo si rompe, anotaciones en
`flow/` + `mcp/`.

#### T17 — cocoindex 1.4.0 + markitdown 0.1.10

**Objetivo/Instrucciones.** Rutas de SP4 en `app.py:62-63` si aplica; lancedb/pyarrow transitivos
inspeccionados; mcp 2.3.0 se mantiene; re-correr la micro-medida de SP2 sobre 1.4.0.
**Verificación:** `just quality`, `just test-converter`, `just test-engine`, `just test-mcp-tools`,
`just test-mcp-wire`. **Ficheros:** lock del payload, `app.py` solo si SP4 lo exige.

#### T18 — Rust crate a crate

**Objetivo/Instrucciones.** Un `just rust-update <crate>` por llamada mirando el delta: signal-hook
0.4.6 (test de la ruta SIGINT exit41), sha2 0.11.3 (SHA de uv, elimina el duplicado), sysinfo 0.40.5,
ureq 3.6.0 (+rust-smoke), resto en rango sin tocar `Cargo.toml` (dialoguer/tar/tracing*/flate2/
serde_json/zip); majors en commit propio con test dirigido. **Verificación:** `just rust-ci` por
major + cierre `just rust-ci`, `just rust-smoke`, `just third-party`. **Ficheros:** `Cargo.toml` +
`Cargo.lock` por crate; cada crate revertible sola.

#### T19 — uv 0.13.16 en commit separado

**Objetivo/Instrucciones.** Tras T11–T18 verdes: pin de descarga del wizard + comentarios
`Justfile:23-27,41-42`; re-verificar el quirk `UV_PROJECT_ENVIRONMENT` (retirarlo solo con evidencia,
en el mismo commit). **Verificación:** `just quality`, `just rust-ci`, `just rust-smoke`.
**Ficheros:** pin en el wizard + `Justfile`.

**CP-B20-3** · `just quality` · `just test-converter` · `just test-engine` · `just rust-ci` ·
`just rust-wheel-verify` · `just payload-lock-check` · `just bench-smoke` · `just third-party`
sin diff residual.

#### T20 — S-batch (batch 64 nativo)

**Objetivo/Instrucciones.** En `app_chunks.py:276-277`: lanzar `embed()` sin await inmediato y
cosechar en orden de chunks; breaker previo (`:252-254`), digest (`:280-284`), `_EmbedPhaseError`
(`:297-298` / `app.py:508-523`) y `max_inflight=4` intactos; el breaker cuenta lotes; ventanas de 64
sobre el batcher interno de la op (`max_batch_size=64` fijo, sin parámetro); extraer helper a módulo
nuevo o contraer (no superar 500 sin justificación); local intacto. **Aceptación:** golden
secuencial-vs-batched (fake desordenado) con payloads/orden/digest idénticos + requests del fake =
`ceil(n/64)`; el batcher del pin corre inline el primer `embed` de cada ventana y agrupa el resto
(medición golden `[1,63]` por ventana; 150 chunks ⇒ 6 requests); campo `requests` ≤~160 tokens con
los invariantes de tokens intactos. **Verificación:** `just python-test-file embed` (test nuevo
`test_batch_embed_beta20.py` o extensión de `test_embed_breaker_beta19.py`), `just test-engine`,
`just quality`, `just bench-smoke`. **Ficheros:** `app_chunks.py` (+ módulo nuevo si el helper sale).
**Rollback:** revert del commit.

#### T21 — S-gate429 gate single-shot

**Objetivo/Instrucciones.** En `app.py:249-295`: un 429 al primer intento aborta con
`cause=rate_limited` sin consumir intentos de lentitud; `wait_for` según el veredicto SP2 (si solo
abandona la espera, bound declarado de respuesta y HTTP residual en log, nunca silencio); lentitud,
3 intentos ≤30 s + overhead declarado; fakes obligatorios: en-vuelo 18276 ms y 429 inmediato con 1
intento y 0 ficheros (el fake actual de `test_latency_gate_beta18.py:56-62` es insuficiente);
preferir módulo nuevo `latency_gate.py` (`app.py` tiene 813 líneas). **Aceptación:** `attempts_ms`
nunca supera la cota. **Verificación:** `just python-test-file latency_gate`,
`just test-mcp-tools`, `just test-mcp-wire`, `just quality`. **Ficheros:** `app.py` o el módulo nuevo
`latency_gate.py`.

#### T22 — S-gate429 `search` 3a/3b

**Objetivo/Instrucciones.** 3a: `num_retries=0` passthrough (`embedder.py` / `backend.py:268-273`) si
SP3 lo habilita, y `provider_cause_token` (`config.py:385-399`) mapea `rate_limited`; si no, 3b
directa tipo probe (`__main__.py:464-468` / `embedder_probe.rs:63-90`) con la pérdida de
resiliencia/excepción D59 declarada; sin `E_*` nuevos (`INTERNAL` + `details.cause`).
**Aceptación:** fake 429 ⇒ `rate_limited` en segundos (aserción sobre intentos) y éxito
bit-idéntico. **Verificación:** `just python-test-file search`, `just test-mcp-tools`,
`just test-mcp-wire`, `just quality`. **Ficheros:** `embedder.py`, `backend.py` o la ruta 3b,
`config.py`.

**CP-B20-4** · `just quality` · `just test-engine` · `just test-converter` · `just test-mcp-tools` ·
`just test-mcp-wire` · golden verde · commits T20/T21/T22 separados.

#### T23 — S-update marker del extra efectivo

**Objetivo/Instrucciones.** Módulo nuevo `crates/tepochcalli/src/application/installed_extra.rs`
con el seam profundo `effective_extra(vault)` / `record_sync(vault, extra)`: persiste el extra del
sync del instalador bajo `.tepochcalli/` **o** lo deriva del torch presente; marker ausente o
incoherente ⇒ re-sonda; `update.rs:379` (U5) consume `effective_extra`; Install
(`cli/install_venv_deps.rs:125`) graba el marker; **NO crecer** `installer_venv.rs` (`sync_extra
:84-103` queda como solo llamada). Fixture opcional: reutilizar
`crates/tepochcalli/tests/e2e_desinstall_large_venv.rs` (venv grande/divergente) sin fichero nuevo.
**Aceptación:** Update sin cambio de embedder ⇒ 0 uninstall/install de torch. **Verificación:**
`just rust-test-filter update`, `just rust-ci`, `just rust-smoke`. **Ficheros:** el módulo nuevo,
`update.rs`, `cli/install_venv_deps.rs` (solo la llamada). **Rollback:** borrar el marker ⇒ re-sonda,
o revert del commit.

#### T24 — S-update V-19 flip visible

**Objetivo/Instrucciones.** Si el extra efectivo ≠ deseado, mostrar «cu126 → cpu: se reinstala el
entorno» + coste cualitativo antes de U5 (`update.rs:328-329`, panel `installer_venv.rs:876-898`);
`config embedder` solo TOML/marker (grep: únicos llamantes de `run_deps_sync` = Install y U5);
re-sonda de vendor/CC solo en cambio explícito o marker inválido (`update.rs:332-334,376-378`).
**Aceptación:** test con `Ui` fake que captura el panel (patrón de `:729,847-898`). **Verificación:**
`just rust-test-filter update`, `just rust-ci`. **Ficheros:** `update.rs`, panel en `installer_venv.rs`.

**CP-B20-5** · `just rust-ci` · `just rust-smoke` · aceptación de campo §A (Update en vault divergente
sin cambio de embedder ⇒ 0 flip de torch).

#### T25 — Bump espejo `0.1.0-beta.20`

**Objetivo/Instrucciones.** Lista exacta de `413c5f9` (16 ficheros):
`.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/workflows/release.yml`, `CHANGELOG.md`,
`CONTRIBUTING.md`, `Justfile` (incl. `:564`), `THIRD-PARTY.md` (vía `just third-party`),
`crates/Cargo.lock` (vía `just rust-lock`), `crates/Cargo.toml`,
`crates/installers/install.ps1`, `install.sh`, `src/adapters/embedder_v12.rs`, `ui_progress.rs`,
`src/application/installer_venv.rs` (solo el literal), `tests/e2e_progress_pty.rs`, payload
`pyproject.toml`, `uv.lock` (vía `just payload-lock`). Los históricos de diagnosis no se tocan.
**Aceptación:** `git grep beta.19` solo en históricos. **Verificación:** `just payload-lock-check`.

#### T26 — CHANGELOG §`[0.1.0-beta.20]`

**Objetivo/Instrucciones.** Nueva sección en `CHANGELOG.md`; README solo si CP-B20-6 lo autoriza
expreso (2 inserciones literales de la §Benchmarks del diagnóstico); si no, `[!]` diferida no
bloqueante. **Aceptación:** guard tag == `Cargo.toml` == CHANGELOG sin crear tag. **Verificación:**
`grep` de la sección, `just md-lint`. **Ficheros:** `CHANGELOG.md` y, solo con OK, `README.md`.

#### T27 — Revisión y cierre local

**Objetivo/Instrucciones.** Revisión de `code-reviewer` sin bloqueantes → `just ci` completo local
(20:58–45m49s medidos, primer plano y troceado) → `just coverage` una vez (≥95 %) → `just md-lint` +
`just mermaid-check`. Sin publicar nada.

**CP-B20-6 ⛔** · ci/coverage verdes en local · **preguntas al dueño: ¿autoriza README? ¿OK de
publicación (tag contractual o solo PyPI vía `just pypi-publish-beta`) o entregar sin publicar?**
Sin OK expreso: ni tag, ni Release, ni PyPI, ni `push`.

### Asignación: subagentes, skills y herramientas

Todas las tareas: convenciones de `AGENTS.md` + `docs/CODE_STYLE.md` + specs FZ; recursos externos:
PyPI, crates e índices citados en el diagnóstico §D. «sec» = secuencial; «∥» = en paralelo.

| Tarea | Subagente / modo | Skills clave | Herramientas / recursos |
| --- | --- | --- | --- |
| T00 | `git-workflow-manager` · sec | `git-workflow-and-versioning` | worktrees scratch, `git status --porcelain` |
| T01 | `python-pro` + `test-engineer` ∥ | `debugging-and-error-recovery`, `doubt-driven-development` | Context7 `cocoindex`; `just python-test-file` en scratch |
| T02 | `python-pro` ∥ | `source-driven-development`, `error-handling-patterns` | Context7 `litellm` |
| T03 | `dependency-manager` → `python-pro` ∥ | `dependency-audit` | payload-lock en scratch |
| T04 | `dependency-manager` ∥ | `dependency-audit` | índices PyTorch (`download.pytorch.org`) |
| T05 | EL DUEÑO ∥ asíncrono | — | su clave del gateway; los agentes nunca la ven |
| T06–T09 | `docs-writer` ∥ por spec | `documentation-and-adrs`, `spec-driven-development` | `just md-lint`, `wc -l` |
| T10 | `docs-writer` + `dependency-manager` · sec | `documentation-and-adrs`, `spec-driven-development` | plantilla ADR del repo; Decision Index |
| T11 | `rust-engineer` | `rust-best-practices` | `just rust-wheel-verify`, `just rust-ci` |
| T12 | `dependency-manager` + `rust-engineer` | `source-driven-development` | Context7 `huggingface_hub`; `just payload-lock-check` |
| T13 | `dependency-manager` | `clean-code` | `just python-lint`, `just python-fmt-check` |
| T14 | `dependency-manager` | `dependency-audit` | `just payload-lock` (diff), `just bench-smoke`, `just test-engine` |
| T15 | `dependency-manager` | `dependency-audit`, `security-and-hardening` | diff de `just payload-lock`; `just test-mcp-tools`, `just test-mcp-wire` |
| T16 | `python-pro` | `test-driven-development` | `just python-typecheck`, `just python-test-unit` |
| T17 | `dependency-manager` → `python-pro` | `source-driven-development` | `just test-converter`, `just test-engine`; Context7 `cocoindex` |
| T18 | `rust-engineer` + `test-engineer` (majors) | `rust-best-practices`, `error-handling-patterns` | `just rust-update` una por crate; `just rust-ci`, `just rust-smoke`, `just third-party` |
| T19 | `dependency-manager` / `rust-engineer` | `bash-defensive-patterns` | `just quality`, `just rust-ci`, `just rust-smoke` (commit propio) |
| T20 | `python-pro` + `test-engineer` | `test-driven-development`, `error-handling-patterns`, `observability-and-instrumentation` | `just python-test-file embed`, `just test-engine`, `just bench-smoke` |
| T21 | `python-pro` + `test-engineer` | `test-driven-development`, `doubt-driven-development` | `just python-test-file latency_gate`; `just test-mcp-tools`, `just test-mcp-wire` |
| T22 | `python-pro` | `error-handling-patterns`, `security-and-hardening` | `just python-test-file search`; `just test-mcp-tools`, `just test-mcp-wire` |
| T23 | `rust-engineer` ∥ | `rust-best-practices`, `api-and-interface-design` (seam) | `just rust-test-filter update`, `just rust-ci`, `just rust-smoke` |
| T24 | `rust-engineer` + `test-engineer` | convenciones del repo | `just rust-test-filter update`, `just rust-ci` |
| T25 | `git-workflow-manager` | `git-workflow-and-versioning` | `just payload-lock-check` |
| T26 | `docs-writer` | `changelog-generate` | `just md-lint`, `grep` de la sección |
| T27 | `code-reviewer` → `git-workflow-manager` | `code-review-and-quality` | `just ci`, `just coverage`, `just md-lint`, `just mermaid-check` |

### Riesgos y mitigaciones

| Riesgo | Mitigación en el plan |
| --- | --- |
| El gateway rechaza arrays <64 (SP1 verde medido 64/128: Go acepta 128) | Batch 64 nativo aprobado en CP-B20-2; ante rechazo, fallback nativo de la op y el rechazo es visible, nunca silencioso |
| cocoindex 1.4.0 mueve rutas privadas | SP4 se mide antes del relock (T03); revert por commit en T17 |
| mypy 2 rompe `--strict` | Corregir anotaciones en el mismo commit o revertir el pin con constancia en ADR-029; nunca relajar el gate |
| torch CUDA/ROCm no verificable en esta máquina | SP5 fija versiones por índices; hueco declarado en ADR-029 y en T14 |
| Marker rancio tras un cambio de GPU | Se deriva del torch presente y se re-sonda si falta o no casa (T23) |
| `wait_for` abandona en vez de cancelar | El bound de respuesta queda declarado en FZ-1 según el veredicto SP2 (T01/T21) |
| OSV del árbol relockeado sin verificar | Hueco declarado en ADR-029 §D; no se afirma cobertura OSV que no se midió |

### Seat de interfaz

`installed_extra` es un módulo profundo tras el seam `effective_extra` / `record_sync`, con dos
adapters (marker persistido, derivado del torch presente); el test cruza el mismo interface que
`update.rs` sin abrir `installer_venv.rs`. El batcher de la op es el adapter existente (patrón
Adapter): S-batch cambia cómo se invoca, no crea un transporte nuevo. El gate single-shot (T21/T22)
es la guarda que aborta al primer 429 con `cause=rate_limited`, sin `E_*` nuevo.
