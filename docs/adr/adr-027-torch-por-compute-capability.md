# ADR-027: Variante de torch según el compute capability de la GPU

* **Status:** Accepted, 2026-12-11 — FTR del dueño: cu126 automático elegido vía question en sesión 2026-12-11
* **Date:** 2026-12-11
* **Decision Makers:** Fisherk2 (dueño; decisión en sesión 2026-12-11: GPU con CC <7.5 → extra `cu126` auto-seleccionado por el CC sonda)
* **Consulted:** [ADR-026](deprecated/adr-026-torch-por-device.md) (variante por device; este ADR **supersede** solo su mapeo device→extra, el resto sigue vigente) · [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (device explícito) · fuente primaria PyTorch `torch/cuda/__init__.py` v2.14.1 (`PYTORCH_RELEASES_CODE_CC`) · índices PyTorch verificados 2026-12-11
* **Informed:** mantenedores de `pyproject.toml`/`uv.lock` del payload y del wizard (`installer_venv`, sonda de host)
* **Traceability:** fallo de campo beta.13 (GTX 1050, sm_61: la rueda `+cu130` no compila su arquitectura y el gate `embed-check` muere al cargar el modelo); lock regenerado 2026-12-11: 163 → 180 paquetes, 914 181 → 977 770 bytes, con `torch 2.14.1+cu126` presente (linux+win)

## 1. Context and Problem Statement

ADR-026 mapea todo device CUDA a la única rueda `cu130`. Pero PyTorch compila cada rueda CUDA para un conjunto cerrado de arquitecturas: según `PYTORCH_RELEASES_CODE_CC` (fuente primaria `torch/cuda/__init__.py` v2.14.1), la rueda cu126 cubre los códigos {50, 60, 70, 75, 80, 86, 90} y la cu130 {75, 80, 86, 90, 100, 120}. Una GPU con compute capability <7.5 (p. ej. la GTX 1050 sm_61 del fallo beta.13) recibe una rueda que no puede ejecutar su arquitectura: el sync «funciona» y el gate muere al construir el modelo en CUDA. La sonda de host solo devolvía el nombre de la GPU; el CC ni se preguntaba.

## 2. Decision Drivers

* **La rueda debe corresponder a la arquitectura real:** el mapeo device→extra necesita el CC sonda, no solo el device persistido.
* **Un solo lock universal:** las tres variantes (`cpu`, `cu126`, `cu130`) conviven en el mismo `uv.lock`; la elección se hace en tiempo de sync (mismo principio que ADR-026), con conflictos por pares entre los tres extras.
* **Sin CC conocido se conserva el comportamiento ADR-026** (CUDA → cu130): la sonda puede fallar y eso nunca debe tumbar la instalación.
* **CC <5.0 no lo compila ninguna rueda** (cu126 empieza en el código 50): se mapea a cu130 y el gate tipado explica el remedio (ver §6).
* **El pin no cambia:** `torch==2.14.1` sigue siendo el pin (ADR-018); solo se añade un tercer extra con su index explícito.

## 3. Considered Options

* **Option A (elegida):** tercer extra `cu126` (`torch==2.14.1` desde `https://download.pytorch.org/whl/cu126`, index explícito) + conflictos por pares `cpu↔cu126`, `cpu↔cu130`, `cu126↔cu130`; la sonda pregunta `compute_cap` además del nombre y `sync_extra(device, cc)` elige: CUDA con 5.0 ≤ CC < 7.5 → `cu126`; resto de CUDA (CC ≥7.5, desconocido, <5.0) → `cu130`; no-CUDA → `cpu`.
* **Option B:** detectar el CC solo para avisar (sin cambiar la rueda) — rechazada: el aviso no evita el fallo de campo; el dueño eligió el automático vía question (2026-12-11).
* **Option C:** bajar el pin de torch a una versión con rueda que cubra CC <7.5 y ≥7.5 a la vez — no existe tal rueda única en los índices verificados (las ruedas son por versión de CUDA con sets de arch disjuntos en el borde 7.5); tocaría ADR-018 sin necesidad.

## 4. Decision Outcome

**Chosen option:** Option A, porque `torch==2.14.1+cu126` existe en el índice cu126 (24 wheels cp312 linux/win, verificado 2026-12-11), el patrón es el mismo de ADR-026 extendido a tres extras, y el CC es un dato que `nvidia-smi` ya expone en la misma consulta del nombre.

* `pyproject.toml`: extra `cu126 = ["torch==2.14.1"]`, source `{ index = "pytorch-cu126", extra = "cu126" }` e index explícito `https://download.pytorch.org/whl/cu126`; `conflicts` pasa a tres grupos por pares (uv no admite un grupo triple mutuo).
* Sonda: `nvidia-smi --query-gpu=name,compute_cap --format=csv,noheader`; la primera línea se parte por la ÚLTIMA coma (un nombre con coma no rompe el CC), `6.1` → `(6, 1)`; fallo de parseo o vía rocm ⇒ `compute_capability: None` (la GPU existe, el CC no se sabe). Solo la primera GPU manda: con GPUs heterogéneas el CC es el de la primera (atajo declarado).
* Wizard: `sync_extra(device, cc)` según la tabla de Option A; el CC llega a `sync_args`, `locked_packages`, `v19_gate` y `run_deps_sync` desde el snapshot memoizado de la sonda en Install (`SysHostProbe`) y en Update (`UpdateDeps.host`). Las etiquetas CUDA de V-10/V-08 muestran el CC medido y, bajo 7.5, la mención `cu126 wheel`.
* Filtro del lock (V-19) generalizado a tres forks desde el lock regenerado: torch por sufijo `+cpu/+cu126/+cu130`; `nvidia-*-cu12` → cu126; `nvidia-*-cu13` y los `nvidia-*` pelones (ruedas cu13 sin sufijo en este lock) → cu130; `cuda-toolkit`/`cuda-bindings` comparten nombre entre forks y se discriminan por versión (`12.*` vs `13.*`).

### 4.1 Confirmation

* `just payload-lock` EXIT 0 (2026-12-11): «Resolved 180 packages», `torch v2.14.1+cu126` presente junto a `+cpu`/`+cu130`; el fork cu12 entra con `cuda-toolkit 12.6.3`, `cuda-bindings 12.9.11` y los `nvidia-*-cu12` (cublas, cupti, nvrtc, runtime, cudnn, cufft, cufile, curand, cusolver, cusparse, cusparselt, nccl, nvjitlink, nvshmem, nvtx).
* Tests Rust fijan la matriz device+CC→extra (incl. `<5.0` → cu130 y CC desconocido → cu130) y el filtro de tres forks sobre un lock sintético con ambas ramas de `cuda-toolkit`/`cuda-bindings`.
* `just payload-lock-check` y `just rust-ci` verdes tras regenerar (slice 1, 2026-12-11).

## 5. Pros and Cons of the Options

### Option A — tercer extra cu126 por CC sonda

* ✅ **Pros:** las GPU 5.0–7.4 instalan una rueda que sí compila su arquitectura; el pin `2.14.1` se conserva en las tres variantes; sin CC se conserva el comportamiento ADR-026.
* ⚠️ **Cons:** el lock crece (163 → 180 paquetes; +63 KiB en disco del lock y la pila cu12 completa en el índice del resolver); tres grupos de conflicto por pares en vez de uno.
* ⚖️ **Neutral:** Update re-sincroniza por el mismo mapeo (sin migración de TOML: el device persistido no cambia, cambia la rueda que el mismo device+CC elige); el filtro V-19 sigue siendo una aproximación sin resolver markers (declarado en su `shortcut:`), ahora con `triton`/`cuda-pathfinder` en ambas listas CUDA.

### Option B — avisar sin cambiar la rueda

* ✅ **Pros:** cero crecimiento del lock.
* ⚠️ **Cons:** el fallo de campo beta.13 se repetiría con mejor mensaje; rechazada por el dueño (cu126 automático).

### Option C — cambiar el pin de torch

* ✅ **Pros:** un solo extra CUDA.
* ⚠️ **Cons:** no hay rueda única que cubra ambos lados del borde 7.5 en 2.14.1; reabriría la política de pines (ADR-018) para resolver lo que Option A resuelve con un extra más.

## 6. Consequences

* ✅ **Positives:** una GTX 1050 (sm_61) instala `torch+cu126` y el gate corre en su GPU; el nombre solo ya no decide la rueda en silencio (V-10/V-08 muestran el CC).
* ⚠️ **Negatives / Risks:** el lock universal es más pesado y el resolver tarda más en frío; GPUs con CC <5.0 siguen sin rueda válida (→ cu130 por la tabla, con el gate tipado como explicación); una sonda que devuelva un CC erróneo elegiría la rueda equivocada (el parseo es estricto y falla a `None` ⇒ cu130, el comportamiento anterior).
* ⚖️ **Neutral / Paradigm Shifts:** `sync_extra` pasa a recibir el CC (todo caller lo hila desde su sonda: Install y Update incluidos); ningún `tepochcalli.toml` migra — el device persistido se conserva tal cual.
* ⚖️ **Gate tipado y reintento CPU (mismo slice, 2026-12-11):** `embed-check` lleva un precheck que replica la regla de arch de torch (`DEVICE_REQUIREMENT`) y falla con `E_DEVICE_UNSUPPORTED` antes de construir el modelo si la rueda no tiene kernels para la GPU. En Install, un fallo del gate con device CUDA pregunta explícitamente si reintentar en CPU (aceptar persiste `device = "cpu"` y completa sin re-descargar; declinar o un segundo fallo conserva la semántica fatal V-18/exit 45 con el snapshot preservado). Change (C2) no ofrece reintento: aborta sin aplicar, intacto.

## 7. Related Decisions

* [ADR-026](deprecated/adr-026-torch-por-device.md) — variante por device: **este ADR supersede únicamente su mapeo device→extra** (`cuda`→`cu130` pasa a `cuda+CC<7.5`→`cu126`); el resto de ADR-026 (extras en conflicto, `--no-dev`, `UV_LINK_MODE=copy`, gate con `--device`) sigue vigente intacto.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — device explícito: el CC no autoselecciona device alguno; solo elige la rueda dentro del device ya elegido.
* [ADR-018](adr-018-refresco-pines-dependencias-payload.md) — política de pines: el pin `torch==2.14.1` no cambia.

## 8. Compliance and Review

* **Success metrics:** una instalación con GPU CC <7.5 contiene `torch+cu126`; con CC ≥7.5 o desconocido, `torch+cu130`; con `cpu`, `torch+cpu`; `just payload-lock-check` verde.
* **Next review date:** 2027-06-11
* **Revisit triggers:** que el pin de torch deje de publicar build `+cu126` o `+cu130` en su índice; que PyTorch unifique los sets de arch por rueda; que aparezca otro borde de CC que exija un cuarto extra.
