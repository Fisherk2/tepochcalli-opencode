# ADR-028: Ejecución ROCm para GPU AMD (rocm7.14 TheRock)

* **Status:** Accepted, 2026-12-11 — decisiones del dueño vía question en sesión 2026-12-11 (AMD completo ahora en beta.14; variante rocm7.14 TheRock; badges por vendor; vendor equivocado bloqueado)
* **Date:** 2026-12-11
* **Decision Makers:** Fisherk2 (dueño)
* **Consulted:** [ADR-026](deprecated/adr-026-torch-por-device.md) (variante por device) · [ADR-027](adr-027-torch-por-compute-capability.md) (cu126 por CC; este ADR extiende su mapeo, no lo toca) · [ADR-015](adr-015-dispositivo-inferencia-wizard.md) (device explícito) · docs de PyTorch sobre HIP (`torch.device('cuda')` es el device HIP) · índices PyTorch/AMD verificados 2026-12-11
* **Informed:** mantenedores de `pyproject.toml`/`uv.lock` del payload, de la sonda de host y de las filas V-08/V-10
* **Traceability:** lock regenerado 2026-12-11: 180 → 210 paquetes (+30), 977 770 → 1 055 228 bytes, con `torch 2.14.1+rocm7.14`, 25× `rocm-sdk-device-gfx*` y `triton-rocm 3.8.0`; diff del lock = solo adiciones (cero churn en el resto)

## 1. Context and Problem Statement

El wizard solo ofrecía ejecución en GPU NVIDIA (filas CUDA con ruedas cu126/cu130, ADR-026/027): un host con GPU AMD veía filas CUDA que no podían correr en su hardware, o ninguna fila GPU. El dueño decidió (2026-12-11) implementar ROCm completo en beta.14, con dos guardas de UX: cada fila GPU lleva el badge de su vendor (`[NVIDIA]`/`[AMD]`) para elegir por marca, y la opción del vendor equivocado queda **bloqueada** — AMD detectada ⇒ CUDA bloqueada, con probabilidad cero de elegir mal (precedente: las razones `[Blocked option]` del menú principal/V-07, visibles en el cuerpo y nunca en el `Select`).

## 2. Decision Drivers

* **Cero probabilidad de elegir el vendor equivocado:** las filas se ofrecen por vendor detectado; el otro vendor se anuncia bloqueado, nunca seleccionable.
* **Torch ya habla HIP con device `cuda`:** en PyTorch, `torch.device('cuda')` ES el device HIP y `rocm`/`hip` no son device strings válidos. La fila ROCm persiste `device = "cuda"`/`"cuda:N"` en el TOML igual que CUDA; solo cambia la rueda instalada. Nada de migración de TOML.
* **Cobertura gfx completa aceptando el coste:** el dueño eligió la variante **rocm7.14 TheRock** (`device-all`: las 25 arquitecturas gfx del índice) sobre la clásica rocm7.2, cuyas ruedas dejan fuera RDNA1/RDNA2 de consumo. El coste es el subárbol completo en el lock (~30 paquetes).
* **Linux-only en v1:** `torch 2.14.1+rocm7.14` publica 8 wheels cp312 solo-Linux (0 de Windows). En Windows/macOS la opción AMD no puede existir: filas bloqueadas + CPU.
* **La elección en memoria manda sobre la sonda:** en Install/Change el vendor de la fila elegida viaja en el plan/reporte (solo memoria); sin elección (Update/resume), vendor por precedencia de sonda NVIDIA > AMD (atajo declarado §6).

## 3. Considered Options

* **Option A (elegida):** cuarto extra `rocm714` en conflicto por pares con los otros tres (6 grupos), fila `LocalRocm` con badges `[AMD]` y bloqueo del vendor equivocado, sonda por vendor (ambas herramientas, sin retorno temprano), mapeo `sync_extra(device, vendor, cc)`.
* **Option B:** rocm7.2 clásico (meta-paquetes `rocm-hip-runtime`/`rccl`/`rocblas`…, +~3 paquetes) — **rechazada por el dueño**: huecos de cobertura RDNA1/RDNA2-consumer frente al `device-all` de TheRock.
* **Option C:** device persistido `"rocm"` — rechazada: torch lo rechaza como device string (HIP se pide como `cuda`); obligaría a ramas por vendor en el flow/MCP para nada.

## 4. Decision Outcome

**Chosen option:** Option A, porque `torch==2.14.1+rocm7.14` existe en `https://download.pytorch.org/whl/rocm7.14` (8 wheels cp312 Linux, verificado 2026-12-11), su METADATA arrastra `rocm[device-all,libraries]==7.14.*` y `triton-rocm~=3.8.0`, y el patrón de extras en conflicto de ADR-026/027 ya estaba probado por el resolver.

* `pyproject.toml`: `rocm714 = ["torch==2.14.1", "rocm[device-all,libraries]==7.14.*"]` — la dependencia directa del meta-paquete `rocm` es obligada: uv ignora los sources sobre transitivas (uv#9446) y en PyPI `rocm` es otro paquete (0.1.0) sin la 7.14. Source de torch por extra al index `pytorch-rocm714`, **no explícito**, con `index-strategy = "unsafe-best-match"`: los `rocm-sdk-*` transitivos solo viven en ese índice (repo.amd.com vía el índice de PyTorch). Probado: sin líneas source para `rocm`/`triton-rocm` el lock resuelve igual — no se declaran. Seis grupos de conflictos por pares.
* Sonda: ambas herramientas sin retorno temprano (`nvidia-smi` csv `name,compute_cap`; `rocm-smi --showproduct` con nombre + `GFX Version: gfxNNNN`, fallback `--showproductname`); `HostFacts.gpus: Vec<GpuInfo>` con `vendor` y `gfx_arch` por entrada (máx. una por vendor, la primera GPU de cada herramienta). Sin `amd-smi` en v1.
* Filas: `EmbedderChoice::LocalRocm` (persiste `cuda`/`cuda:N` vía HIP). Badges tras el token en V-10/V-08 (`CUDA [NVIDIA]`, `ROCm [AMD]`, `cuda:N [NVIDIA]`, `rocm:N [AMD]`); el vendor no detectado se anuncia `[Blocked option]` en el cuerpo de la pantalla (nombres del precedente del menú) y **nunca** entra en las opciones del `Select` (invariante pinada por tests en ambas pantallas).
* Sync: `sync_extra(device, vendor, cc)` — `cuda`/`cuda:N` + AMD → `rocm714` (el vendor gana al CC); NVIDIA/desconocido conserva ADR-027. El filtro V-19 discrimina cuatro forks desde el lock real (`rocm`/`rocm-sdk-*`/`triton-rocm` → rocm714).
* Gate (§ precheck HIP, commit 2): con build HIP detectado por `torch.version.hip`, la compatibilidad es por **pertenencia gfx** (`gcnArchName` ∈ `get_arch_list()` normalizados por `:`), no por la regla sm_ de ADR-027; sin pertenencia ⇒ `E_DEVICE_UNSUPPORTED` antes de construir. El reintento CPU de Install ya cubre cualquier fallo con device `cuda`, AMD incluida, sin cambio Rust.

### 4.1 Confirmation

* `just payload-lock` EXIT 0 (2026-12-11): «Resolved 210 packages»; entradas nuevas = 28× `7.14.1` (rocm + core + libraries + 25 device-gfx) + `triton-rocm 3.8.0` + `torch 2.14.1+rocm7.14`; cero cambios de versión en el resto (medido por diff).
* `just payload-lock-check`, `just rust-ci`, `just md-lint` verdes tras regenerar (commit 1).
* Tests Rust fijan la matriz de filas/opciones por vendor (ninguno/NVIDIA/AMD/ambos), la invariante bloqueada-nunca-seleccionable, la matriz device+vendor+CC→extra y el filtro de cuatro forks.
* **Sin verificación en hardware AMD real** (pendiente de campo): la evidencia es lock + índices + tests con fakes.

## 5. Pros and Cons of the Options

### Option A — rocm714 TheRock `device-all` con bloqueo por vendor

* ✅ **Pros:** las GPU AMD Linux instalan una rueda que cubre su gfx (incl. RDNA1/2); device persistido idéntico a CUDA (cero migración); el usuario no puede elegir el vendor equivocado.
* ⚠️ **Cons:** el lock crece en ~30 paquetes y la pila ROCm completa viaja en el resolver aunque solo se use una gfx; solo Linux (Windows AMD ⇒ CPU forzado con la fila bloqueada visible).
* ⚖️ **Neutral:** Update/resume sin elección en memoria resuelven el vendor por precedencia NVIDIA > AMD (con ambas GPU, Update sincroniza la rueda NVIDIA aunque el usuario hubiera elegido ROCm en Install — acotado: solo afecta al *refresh* de deps, nunca al device persistido).

### Option B — rocm7.2 clásico

* ✅ **Pros:** +~3 paquetes en el lock.
* ⚠️ **Cons:** huecos RDNA1/RDNA2-consumer — el dueño los rechazó explícitamente a favor de cobertura completa.

### Option C — device `"rocm"` persistido

* ✅ **Pros:** el TOML nombraría el vendor.
* ⚠️ **Cons:** torch no acepta `"rocm"` como device (hip/cuda es el HIP device); rompería el contrato del flow sin beneficio.

## 6. Consequences

* ✅ **Positives:** un host con GPU AMD Linux instala `torch+rocm7.14` y el gate corre en su GPU vía HIP; la elección por marca es a prueba de error (bloqueo visible, cero selección posible); `device` en el TOML no cambia de contrato.
* ⚠️ **Negatives / Risks:** el lock universal es aún más pesado (210 paquetes) y el índice AMD se consulta en cada resolución (`unsafe-best-match` sobre dos índices); en macOS/Windows el extra rocm714 no tiene wheels (el lock universal lo resuelve solo para Linux vía markers de torch — verificado por `payload-lock-check`, no por un sync Windows real); una sonda `rocm-smi` con formato distinto del parseado deja `gfx_arch: None` (la fila sigue ofreciéndose, el gate HIP decide).
* ⚖️ **Neutral / Paradigm Shifts:** la sonda pasa a colección por vendor (`gpus: Vec<_>`, máx. una por vendor); `sync_extra` recibe el vendor elegido en memoria (plan/reporte) o la precedencia de sonda; V-19 es preview (en I4 la lista usa precedencia de sonda; en dual-vendor con fila ROCm elegida, la lista previa puede diferir del sync real — el sync de I5 manda).

## 7. Related Decisions

* [ADR-026](deprecated/adr-026-torch-por-device.md) / [ADR-027](adr-027-torch-por-compute-capability.md) — variante por device y por CC: este ADR les añade el cuarto extra y la dimensión vendor al mapeo; el resto sigue vigente.
* [ADR-015](adr-015-dispositivo-inferencia-wizard.md) — device explícito sin autoselección: se mantiene (el vendor no autoselecciona device; solo bloquea filas imposibles).

## 8. Compliance and Review

* **Success metrics:** instalación con GPU AMD en Linux contiene `torch+rocm7.14` y su `embed-check` corre con `--device cuda` vía HIP; con NVIDIA, `cu126`/`cu130` como en ADR-027; `just payload-lock-check` verde.
* **Next review date:** 2027-06-11
* **Revisit triggers:** que el coste `device-all` muerda (extras por gfx o por familia RDNA); que PyTorch publique ruedas ROCm oficiales para Windows; que la clásica rocm7.2 cierre sus huecos RDNA1/2 (re-evaluar Option B); que `unsafe-best-match` introduzca un paquete equivocado por colisión de nombre entre índices.
