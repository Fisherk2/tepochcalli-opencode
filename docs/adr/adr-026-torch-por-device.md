# ADR-026: Variante de torch según el device elegido

* **Status:** Accepted 2026-12-10 — decisión del dueño (sesión 2026-12-10, slice S3/D2)
* **Date:** 2026-12-10
* **Decision Makers:** Fisherk2 (dueño; decisión D2 + exclusión de dev deps en el venv de usuario)
* **Consulted:** [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (device explícito; su trigger de revisión invita a extender los backends de torch bajo el mismo contrato) · [ADR-018](adr-018-refresco-pines-dependencias-payload.md) (política de pines; el pin no cambia) · guía oficial de uv `guides/integration/pytorch` (Context7 `/astral-sh/uv`, 2026-12-10) · índices PyTorch medidos 2026-12-10
* **Informed:** mantenedores de `pyproject.toml`/`uv.lock` del payload, del wizard (`installer_venv`, `flow_contract`) y del repo dev (Justfile/CI)
* **Traceability:** evidencia de índice 2026-12-10: `torch-2.14.1+cu130` publicado en <https://download.pytorch.org/whl/cu130/torch/> (24 wheels); `cu126` también publica 2.14.1 (24), `cu128`/`cu129` ninguno (0); `2.14.1+cpu` en <https://download.pytorch.org/whl/cpu/torch/>

## 1. Context and Problem Statement

El pin CPU incondicional de `torch==2.14.1` (2026-10-21, vía fuente a `pytorch-cpu`) es anterior a ADR-015 (device explícito, 2026-11-19): el wizard persiste `device` y el flow lo honra en runtime, pero el `uv sync` del wizard nunca lo veía — toda instalación resolvía ruedas solo-CPU aunque el usuario hubiera elegido CUDA. Además, el gate `embed-check` cargaba el modelo sin `device=`. Y el sync de usuario instalaba el grupo `dev` (pytest/mypy/ruff…), que es del repo, no del vault.

## 2. Decision Drivers

* **El device elegido manda también en disco:** si el usuario elige CUDA, el venv debe contener la variante CUDA; si elige CPU, la CPU — nunca ambas (extras en conflicto).
* **Un solo lock universal:** un `uv.lock` que contenga ambas variantes; la elección se hace en tiempo de sync, no en tiempo de lock.
* **Preservar la intención uv#9446:** uv ignora los source-pins sobre deps transitivas; el pin directo de torch debe seguir existiendo por variante para rutear cada extra a su index.
* **El venv de usuario no lleva herramientas de desarrollo** (decisión del dueño en esta sesión).

## 3. Considered Options

* **Option A (elegida):** extras `cpu`/`cu130` en conflicto (`[tool.uv] conflicts`), cada uno con `torch==2.14.1` y source a su index explícito; el wizard pasa `--extra` según el device persistido.
* **Option B:** subir el pin de torch a una versión presente en ambos índices — innecesaria: 2.14.1 ya publica `+cpu` y `+cu130` (evidencia arriba); tocaría ADR-018 sin necesidad.
* **Option C:** `default-extras = ["cpu"]` en vez de `--extra` explícito por invocación — no adoptada: la interacción default+explícito frente a `conflicts` dejaría el sync CUDA del wizard dependiente de una semántica no verificada; el patrón explícito por invocación es el de la guía oficial.

## 4. Decision Outcome

**Chosen option:** Option A, porque es el patrón oficial de uv para PyTorch por extra, mantiene un único lock y hace efectiva en disco la elección de device de ADR-015.

* `pyproject.toml`: torch sale de `[project] dependencies` a `[project.optional-dependencies]` (`cpu`, `cu130`), con `conflicts = [[{extra="cpu"}, {extra="cu130"}]]` y `[tool.uv.sources]` por extra a los indexes explícitos `pytorch-cpu`/`pytorch-cu130`.
* Wizard: `uv sync --frozen --no-dev --extra <extra>` (`cuda`/`cuda:N` → `cu130`; resto, incluidos api/none, → `cpu` por forma de venv uniforme) con `UV_LINK_MODE=copy` (N0: sin fallback de hardlink entre filesystems; en NTFS/fuseblk el sync frío medía 400,1 s con copia completa).
* Gate: el wizard pasa `--device <persistido>` a `embed-check` y el flow lo entrega a `SentenceTransformer(device=...)`; si la rueda instalada no soporta el device, el fallo sube como fallo del gate — nunca fallback silencioso a CPU.
* Repo dev: `just python-sync` y cada `uv run` del Justfile llevan `--extra cpu` (medido: sin el extra, `uv run` instalaba la pila `cu130` —20 paquetes— sobre la variante CPU); el sync de CI igual.

### 4.1 Confirmation

* `just payload-lock-check` verde y el lock contiene `2.14.1+cpu` y `2.14.1+cu130`.
* Tests Rust fijan la matriz device→extra (`sync_args`) y `--no-dev`/`UV_LINK_MODE=copy`; el fake Python fija que `--device` llega a los kwargs del constructor.
* `just python-sync`, `just rust-ci`, lint/fmt/tipos Python y `test_flow_cli` verdes (2026-12-10).

## 5. Pros and Cons of the Options

### Option A — extras en conflicto + `--extra` por device

* ✅ **Pros:** el device elegido se materializa en disco; un solo lock; patrón oficial uv.
* ⚠️ **Cons:** elegir CUDA descarga la pila completa (~5 GB frente a ~1–2 GB de la variante CPU).
* ⚖️ **Neutral:** el sync exige exactamente un extra; ningún `uv sync`/`uv run` del repo puede ser «bare».

### Option B — subir el pin de torch

* ✅ **Pros:** elegiría versión con cu builds garantizados.
* ⚠️ **Cons:** innecesario (2.14.1 ya está en ambos índices) y reabre la política de pines de ADR-018.

### Option C — `default-extras`

* ✅ **Pros:** ningún invocador necesitaría `--extra`.
* ⚠️ **Cons:** riesgo de conflicto default+explícito en el sync CUDA; semántica no verificada.

## 6. Consequences

* ✅ **Positives:** instalar con GPU deja de ser CPU-only en silencio; el gate mide el modelo en el device real; el venv de usuario deja de arrastrar el grupo `dev`.
* ⚠️ **Negatives / Risks:** ~5 GB extra cuando se elige CUDA; en NTFS el tiempo de copia sigue siendo el coste dominante (`UV_LINK_MODE=copy` lo hace explícito, no gratis); la variante `cu130` solo existe si PyTorch publica ese wheel para el pin (caveat de disponibilidad de índice: si una versión pineada no tuviera build CUDA, toca Option B); en macOS la variante CUDA no instala (la guía de uv lo advierte) — el wizard mapea `mps`/`auto` a `cpu`.
* ⚖️ **Neutral / Paradigm Shifts:** todo `uv sync`/`uv run` del repo declara `--extra cpu`; un venv de desarrollo fresco necesita `just python-sync` antes de la primera corrida (los `uv run` posteriores conservan la variante instalada).

## 7. Related Decisions

* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — device explícito; este ADR ejerce su trigger de revisión sobre backends de torch sin tocar su contrato.
* [ADR-018](adr-018-refresco-pines-dependencias-payload.md) — política de pines: el pin `torch==2.14.1` no cambia, solo cambia dónde vive.
* [ADR-011](adr-011-politica-dependencias-dos-librerias.md) — dos librerías: se mantiene; torch sigue siendo transitivo vía `sentence-transformers`, pineado directo por variante.

## 8. Compliance and Review

* **Success metrics:** una instalación con `device = "cuda"` contiene `torch+cu130` y su `embed-check` corre con `--device cuda…`; una con `cpu`, `torch+cpu`; `just payload-lock-check` verde.
* **Next review date:** 2027-06-10
* **Revisit triggers:** que el pin de torch deje de publicar build CUDA o CPU en su índice; que aparezca un backend nuevo (otro `cuXXX`/`mps`) que el wizard deba ofrecer; que `default-extras` demuestre semántica segura frente a `conflicts`.
