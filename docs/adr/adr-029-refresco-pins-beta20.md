# ADR-029: Refresco total de pins beta.20 (Python + Rust + maturin, torch divergente por extra)

* **Status:** **Accepted** (FTR concedido 2026-12-16)
* **Date:** 2026-12-16
* **Decision Makers:** Fisherk2 (dueño del repo; decisión «subir TODO a últimas», 2026-12-16)
* **Consulted:** [docs/diagnosis/beta19-field-report.md §D](../../docs/diagnosis/beta19-field-report.md) (foto de pins y últimas verificadas, 2026-12-16); sondeos SP3/SP4/SP5 de la fase beta.20; [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.6/D56; [ADR-018](adr-018-refresco-pines-dependencias-payload.md) líneas 71-72 y §4.1; índices PyPI/crates/PyTorch verificados 2026-12-16
* **Informed:** mantenedores de `.tepochcalli/pyproject.toml` y `uv.lock`, del wizard Rust (`crates/tepochcalli/`), de la rueda PyPI (maturin) y de las suites de gates
* **Traceability:** [docs/diagnosis/beta19-field-report.md §D](../../docs/diagnosis/beta19-field-report.md); enmiendas beta.20 de [spec-rag-engine](../../specs/spec-rag-engine.md), [spec-mcp-server](../../specs/spec-mcp-server.md), [spec-embeddings](../../specs/spec-embeddings.md) y [spec-installer-wizard](../../specs/spec-installer-wizard.md); tareas T18/T19 de la fase beta.20 pins-first

> **Nota de alcance:** este ADR **REFINA** la política de pins de
> [ADR-011](adr-011-politica-dependencias-dos-librerias.md),
> [ADR-018](adr-018-refresco-pines-dependencias-payload.md),
> [ADR-020](adr-020-catalogo-embedders-sin-default.md),
> [ADR-027](adr-027-torch-por-compute-capability.md) y
> [ADR-028](adr-028-rocm-amd.md) — **no los reemplaza ni los re-edita**: sus cuerpos quedan
> byte-idénticos. ADR-018:71-72 exige un ADR nuevo al cambiar el rango de `litellm`, y su
> revisit trigger («publicación estable de `litellm 1.111+`») está disparado: este ADR es ese ADR.
> La dieta de dos librerías (`cocoindex` + `markitdown`), el mecanismo de
> `constraint-dependencies` (ADR-011 D56), los rangos de compute capability de ADR-027 y el
> extra ROCm `rocm714` de ADR-028 siguen intactos.

## 1. Context and Problem Statement

El diagnóstico de campo beta.19 ([beta19-field-report.md §D](../../docs/diagnosis/beta19-field-report.md))
fotografía pins atrasados en las tres superficies del producto: el payload Python
(`.tepochcalli/pyproject.toml` + `uv.lock`), el wizard Rust (`crates/tepochcalli/Cargo.toml` +
`Cargo.lock`) y la cadena de build/host (maturin, `uv`). Ninguno de esos atrasos es un
advisory abierto de la gravedad de los que motivaron ADR-018, pero el árbol queda anclado a
series antiguas (`cocoindex 1.0.x`, `huggingface-hub 1.33.0`, majors Rust sin recoger) y cada
relock futuro hereda esa deriva.

El dueño decidió (2026-12-16) **subir TODO (Python + Rust + maturin) a últimas**, con una
salvedad medida en el sondeo SP5: **no existe un pin único de torch** — los índices por
extra publican versiones distintas (ver §4.1), así que «últimas» se aplica por superficie y,
en torch, por extra. Cada major que toque un borde sensible (mypy, cocoindex,
huggingface-hub, signal-hook) lleva una verificación dirigida y, si rompe, una reversión
documentada en este mismo ADR (ver §8) — nunca una relajación silenciosa del gate.

Pregunta: ¿cómo llevar las tres superficies a sus últimas verificadas sin reabrir las
decisiones D1-D8, sin pin único falso de torch y sin que un major roto se cuele en silencio?

## 2. Decision Drivers

* **Decisión explícita del dueño:** subir TODO a últimas (Python + Rust + maturin) en beta.20,
  con torch divergente por extra porque ningún pin único existe (SP5 medido).
* **ADR-018:71-72 cumplido:** cambiar el rango de `litellm` exige ADR nuevo; su trigger
  `1.111+` está disparado. Este ADR lo satisface sin re-editar ADR-018.
* **Cero librería nueva:** todo el refresco ocurre dentro del árbol ya resuelto o vía los
  rangos declarados en `Cargo.toml`/`pyproject.toml`; la dieta de dos librerías (ADR-011) no cambia.
* **Majors solo con verificación dirigida:** cada salto de major (mypy 2, cocoindex 1.4,
  huggingface-hub 2, signal-hook 0.4, sha2 0.11, sysinfo 0.40) se prueba en su superficie
  antes de cerrar su commit; si obliga a shim o rompe un gate, se revierte el pin y se anota.
* **Gates intactos:** `--strict` de mypy se mantiene; ningún gate se relaja para que un pin nuevo pase.
* **Reproducibilidad por diff:** el relock se inspecciona completo (`uv.lock` entero) y cada
  major entra en su propio commit atómico revertible (T18/T19).

## 3. Considered Options

* **Option A (elegida):** refresco total a últimas verificadas 2026-12-16 en las tres
  superficies, con torch divergente por extra (2.15.0 en cpu/rocm714; 2.14.1 en cu126/cu130)
  y majors con verificación dirigida por superficie.
* **Option B — Solo el payload Python:** rechazada por el dueño: deja Rust y maturin atrás y
  la foto §D volvería a abrirse en la siguiente release.
* **Option C — Pin único de torch a la última global:** rechazada por imposible (SP5): las
  últimas de los índices cu126/cu130 son 2.14.1; forzar 2.15.0 ahí no resuelve.
* **Option D — Conservar los pins actuales:** rechazada por el dueño: contradice la orden
  «subir TODO» y perpetúa la deriva fotografiada en §D.

## 4. Decision Outcome

**Chosen option: Option A**, porque cumple la orden del dueño en las tres superficies con
versiones verificadas a 2026-12-16 (PyPI, crates.io e índices PyTorch citados en el
diagnóstico §D), conserva el mecanismo de ADR-011 D56 y los rangos de ADR-027/028, y acota
cada major con su verificación dirigida y su reversión posible por commit.

### 4.1 Tabla destino — payload Python (verificado 2026-12-16)

| Paquete | Hoy | Destino beta.20 | Fuente / verificación |
| --- | --- | --- | --- |
| `cocoindex` | 1.0.25 | 1.4.0 | SP4 medido en scratch: imports privados (`DeadlineExceededError`, `default_env_loop`) intactos, sin shim; arrastra `watchdog 6.0.0 → 7.1.1` forzado |
| `markitdown` | 0.1.9 | 0.1.10 | PyPI; gate `test-converter` |
| `litellm` (constraint) | `>=1.110.4,<1.111` | `>=1.113.5,<1.114` | SP3: ni 1.110.4 ni 1.113.5 hacen emerger el 429 vía `num_retries`/`max_retries` ⇒ `search` forma 3b en spec-mcp-server; rango nuevo por ADR-018:71-72 |
| `torch` extras `cpu`/`rocm714` | 2.14.1 | **2.15.0** | Meta rocm `7.14.* → 7.14.1`, `triton-rocm ~=3.9`, `requires_python>=3.11` sin impacto en cp312 (SP5) |
| `torch` extras `cu126`/`cu130` | 2.14.1 | **2.14.1 (se queda)** | Última en sus índices; rangos CC de ADR-027 intactos. Divergencia por extra: no existe pin único (SP5) |
| `sentence-transformers` | — | 6.3.0 | Transitivo; fuerza `huggingface-hub>=2.4,<3` |
| `transformers` | — | 5.27.1 | Transitivo; fuerza `huggingface-hub>=2.4,<3` |
| `huggingface-hub` | 1.33.0 | 2.7.0 | Alineado venv + `HF_PIN` (`hf_cli.rs:30`, subprocess `uvx`); re-verificar `snapshot_download`/CLI doc 2.x en S-pins |
| `mcp` | 2.3.0 | 2.3.0 (se mantiene) | Ya última |
| Suelos `constraint-dependencies` | ADR-018 | Últimas verificadas | `filelock`/`pillow 13.0.0` (ya última)/`soupsieve`/`opentelemetry-api` a sus últimas verificadas al relockear |

### 4.2 Tabla destino — desarrollo (dev)

| Herramienta | Hoy | Destino beta.20 | Fuente / verificación |
| --- | --- | --- | --- |
| `mypy` | 1.20.2 | 2.4.1 (major) | `--strict` intacto; si rompe, reversión documentada en §8 — nunca relajar el gate |
| `ruff` | 0.17.1 | 0.17.7 | Doble pin: dev + `Justfile` (`uvx`) |
| `pytest` / `coverage` / `pytest-xdist` | actuales | Últimas al relockear | Fijando fuente PyPI en el commit del relock |

### 4.3 Tabla destino — Rust (`Cargo.toml`, rangos) y build/host

| Crate / herramienta | Hoy | Destino beta.20 | Verificación dirigida |
| --- | --- | --- | --- |
| `signal-hook` | 0.3 | 0.4.6 (major) | SIGINT / exit 41 |
| `sha2` | 0.10 | 0.11.3 (major) | Verificación SHA-256 de `uv` |
| `sysinfo` | 0.36 | 0.40.5 (major) | Sonda de host |
| `ureq` | — | 3.6.0 | `rust-smoke` |
| En rango, sin tocar `Cargo.toml` | — | `dialoguer 0.12.1`, `tar 0.4.47`, `tracing`/`tracing-appender`/`tracing-subscriber`, `zip 9.9.0`, `flate2`, `serde_json` | Relock dentro del rango declarado |
| Ya últimas (sin cambio) | — | `indicatif`, `libc`, `thiserror`, `tempfile`, `setuptools` | — |
| `maturin` (build) | 1.15.0 | 1.16.0 en 3 sitios | `crates/pyproject.toml:9`, `Justfile:463`, `.github/workflows/wheels.yml:69`; re-probar el shortcut de `Justfile:458-462` |
| `uv` (host) | 0.12.9 | 0.13.16 | Commit separado; re-verificar el quirk `UV_PROJECT_ENVIRONMENT` |

### 4.4 Procedimiento (solo recetas `just`)

1. **Payload:** relock vía la receta de lock del payload inspeccionando el diff completo de
   `uv.lock` (ninguna línea del diff sin explicar); `python-sync` y gates por superficie:
   `quality`, `test-converter`, `test-engine`, `test-mcp-tools`, `test-mcp-wire`, `acceptance`,
   `bench-smoke`, `third-party`.
2. **Rust:** `rust-update` una crate por llamada (los majors de §4.3, uno a uno); `rust-ci`
   por superficie y `rust-wheel-verify` al cerrar la rueda.
3. **Cierre:** `just ci` completo en local (nunca en CI, regla del dueño) antes de integrar.
4. **Atomicidad:** cada major entra en su propio commit atómico (T18/T19), revertible sin
   arrastrar al resto.

### 4.5 Confirmation

* El diff de `uv.lock`/`Cargo.lock` se inspecciona entero en cada relock; el crecimiento del
  lock se mide por ese diff (no se promete delta alguno).
* `mypy --strict` verde con 2.4.1, o reversión anotada en §8 — el gate no se toca.
* `cocoindex 1.4.0` sin shim (SP4) y `watchdog 7.1.1` ejercitado al menos por `test-engine`;
  el live-watch en vivo queda como hueco declarado (§6).
* `litellm >=1.113.5,<1.114` resuelto en el lock y `search` en forma 3b (spec-mcp-server).

## 5. Pros and Cons of the Options

### Option A — Refresco total con torch divergente (elegida)

* ✅ **Pros:** las tres superficies quedan a las últimas verificadas 2026-12-16; se cumple
  ADR-018:71-72 con ADR nuevo; cada major es revertible por su propio commit; la divergencia
  de torch queda escrita en vez de descubierta en el siguiente relock.
* ⚠️ **Cons:** cinco majors con superficie de rotura real (mypy 2, cocoindex 1.4,
  huggingface-hub 2, signal-hook 0.4, sha2 0.11/sysinfo 0.40); el lock crece en un delta aún
  sin medir; tres huecos de verificación quedan abiertos (§6).
* ⚖️ **Neutral:** ningún pin reduce la superficie de torch (mismo perfil de satélites por
  extra); el Update lento **no** se arregla subiendo pins — lo arregla S-update
  (spec-installer-wizard); este ADR solo deja el árbol actual y reproducible.

### Option B — Solo payload Python

* ✅ **Pros:** menor superficie de cambio inmediata.
* ⚠️ **Cons:** Rust y maturin siguen atrás; la foto §D se reabre en la siguiente release.
* ⚖️ **Neutral:** contradice la orden explícita del dueño.

### Option C — Pin único de torch

* ✅ **Pros:** un solo número que recordar.
* ⚠️ **Cons:** imposible hoy (SP5): cu126/cu130 topan en 2.14.1 en sus índices.
* ⚖️ **Neutral:** —.

### Option D — Conservar los pins

* ✅ **Pros:** cero relock, cero riesgo inmediato.
* ⚠️ **Cons:** deriva permanente frente a las últimas; el trigger de ADR-018 queda disparado
  sin atender.
* ⚖️ **Neutral:** —.

## 6. Consequences

* ✅ **Positives:** árbol reproducible y a la última en las tres superficies; el rango de
  `litellm` sale de la serie `1.110.x` verificada en SP3; `huggingface-hub 1.33.0 → 2.7.0`
  alineado entre venv y `HF_PIN` cierra la doble fuente de verdad.
* ⚠️ **Negatives / Risks — huecos declarados (no verificados en esta decisión):**
  * **Auditoría OSV/CVE del árbol relockeado: pendiente.** Sin receta existente; precedente
    ADR-018 §4.1. Incluye el re-check de `litellm 1.113.5` en S-pins.
  * **Cobertura gfx de `torch 2.15.0+rocm7.14.1` y `triton-rocm ~=3.9`: sin verificar** (G1/SP5).
  * **Toolchain Rust y GitHub Actions pineadas: sin verificar a última.**
  * **CUDA/ROCm no medibles en esta máquina** (esta máquina no tiene GPU NVIDIA/AMD para
    ejercitar cu126/cu130/rocm714; los índices sí están verificados).
  * **`watchdog 7` sin ejercitar en live-watch** (solo vía suites).
* ⚠️ **Rollback de pins:** restaurar `pyproject.toml`/`uv.lock`/`Cargo.toml`/`Cargo.lock`/
  `HF_PIN` desde `413c5f9` (preparación de beta.19) y dejar `python-sync` + `quality` +
  `rust-ci` en verde; por-crate revertible gracias a los commits atómicos T18/T19.
* ⚖️ **Neutral:** sin librería nueva, sin cambio de contrato MCP, sin cambio de canal `uvx`
  (ADR-014) ni de topología de cuatro capas. El Update lento no se arregla aquí (S-update).

## 7. Related Decisions

* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) §4.6/D56 — **refinado** (mismo
  mecanismo de `constraint-dependencies`, suelos nuevos a últimas verificadas).
* [ADR-018](adr-018-refresco-pines-dependencias-payload.md) líneas 71-72 y §4.1 — **refinado**:
  el techo `<1.111` de `litellm` sube a `<1.114` con el suelo `>=1.113.5`; su trigger `1.111+`
  queda atendido por este ADR.
* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — **refinado** en su pin de
  `huggingface_hub 1.33.0 → 2.7.0` (venv + `HF_PIN` alineados); el resto (sin default, gate
  `test-embed`, `%` con total real) intacto.
* [ADR-027](adr-027-torch-por-compute-capability.md) — **refinado** solo en versión: los
  rangos CC no cambian; cu126/cu130 se quedan en 2.14.1.
* [ADR-028](adr-028-rocm-amd.md) — **refinado** solo en versión: `rocm714` sube a torch
  2.15.0 (meta rocm 7.14.1, `triton-rocm ~=3.9`); badges, bloqueo por vendor y `device = "cuda"`
  intactos.
* [ADR-001](adr-001-motor-rag-cocoindex.md) — el motor sigue siendo CocoIndex; solo sube de
  serie (1.0.25 → 1.4.0, SP4 sin shim).

## 8. Compliance and Review

* **Success metrics:** `uv.lock` resuelve la tabla §4.1 con diff inspeccionado;
  `huggingface-hub 2.7.0` alineado (venv + `HF_PIN`); cada major de §4.3 con su test dirigido
  verde; `just ci` completo verde en local al cierre; cada major en su commit atómico.
* **Next review date:** 2027-06-16 (o antes si salta un trigger).
* **Revisit triggers:**
  * Si un major (mypy 2, cocoindex 1.4, hub 2, signal-hook 0.4) obliga a shim o a reversión,
    se enmienda **este** ADR con nota fechada en §9 — no se edita el cuerpo de la decisión en
    silencio.
  * Publicación de torch 2.15+ para cu126/cu130 reabre la divergencia de §4.1.
  * Nuevo advisory dentro de los rangos nuevos (incl. el re-check OSV de `litellm 1.113.5`
    pendiente en S-pins).

## 9. Notas de enmienda

* FTR del dueño concedido 2026-12-16 en CP-B20-2; el lote por defecto de S-batch queda en el batcher interno de la op (64), con SP1 aceptando 128 en gateway GO.
* Nota 2026-12-16: el pin `huggingface_hub==2.7.0` de este ADR supera también la mención `1.33.0` del cuerpo congelado de ADR-023 (sin re-editarlo); la auditoría OSV 2026-12-16 sobre `uv.lock` (213 paquetes) y `Cargo.lock` (180 crates) devolvió 0 advisories (control `pillow 12.3.0`=62), cerrando el hueco OSV declarado en §6.

*Sin notas de reversión al aceptar el ADR (2026-12-16). Toda reversión o shim que fuerce un major
se anota aquí con fecha y motivo, según §8.*

---
*Formato basado en [MADR v4.0](https://adr.github.io/madr/), igual que [adr-template.md](adr-template.md).*
