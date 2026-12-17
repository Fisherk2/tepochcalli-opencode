# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Publicaciones PyPI confirmadas** (hechos exclusivos del eliminado `docs/BACKLOG.md` §8): `0.1.0b6` (rueda 6.180.208 B, 836 ficheros de payload), `0.1.0b12` (14.027.278 B, `upload_time` 2026-12-10T22:44:45), `0.1.0b13` (14.040.504 B, 2026-12-11T03:00:00), `0.1.0b14` (14.065.386 B, 2026-12-11T09:38:29) y `0.1.0b15` (14.067.949 B, 2026-12-11T21:59:55). Todas con `just pypi-publish-beta` EXIT 0 (`CONFIRMADO: 0.1.0bN con 1 fichero(s)`) y el primer probe `uvx --refresh --from` fallado por propagación del índice, corregido en el reintento (EXIT 0); **sin tag, sin push, sin GitHub Release** en ninguna. Las de b12–b15 vinieron de preparaciones locales sin publicar (`ca35616`, `bbbe1c5`, `fd247f0`, `9fc9e74`) con bump one-version y sección propia en este CHANGELOG.
- **Ruedas locales y gates de preparación** (§8): b12 14.027.280 B (12 tramos secuenciales en primer plano, todos EXIT 0: `payload-lock-check` 163 paquetes, `md-lint` 0/84, `python-sync`, `quality` 792, `test-mcp-tools` 82, `test-mcp-wire` 33, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ1071 ms, `rust-ci`, `rust-wheel-verify`) · b13 14.027.494 B y 14.040.501 B tras el corrector visual (9 tramos: `quality` 794, `rust-ci` 748/4 ignored, `test-mcp-wire` 33, `test-mcp-tools` 82, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ896 ms, `md-lint` 0/84) · b14 14.049.432 B y 14.065.386 B tras ROCm (10 tramos: `quality` 800, `rust-ci` 755, `payload-lock-check` 180→210 paquetes/1.055.228 B, `test-mcp-wire` 33, `test-mcp-tools` 82, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ970 ms; re-gate 9 tramos `quality` 804, `rust-ci` 759) · b15 14.067.950 B (9 tramos: `quality` 806, `rust-ci` 762, `payload-lock-check` 210, `test-mcp-wire` 33, `test-mcp-tools` 82, `test-engine` 80, `test-converter` 12, `test-acceptance` 10, `bench-smoke` Δ1401 ms). Las cuatro con 952 ficheros de payload = `git ls-files -- obsidian-workspace`, margen bajo el techo de 20 MiB y probe `uvx --from <rueda>` → versión; `test-mcp-*` y `test-engine` exceden el tope blando de 600 s (**TD-38**, informativo).
- **Suite completa local de 2026-12-10** (§8, árbol `9ea0381`): `python-sync` 22 s · `quality` 790 (672 s) · `test-mcp-tools` 82 (1.725 s) · `test-mcp-wire` 33 (828 s) · `test-engine` 80 (1.882 s; el primer intento falló por ejecutarlo en paralelo y agotar `VERIFY_TIMEOUT_S = 900`, repetido solo en 30:29) · `test-converter` 12 · `test-acceptance` 10 · `bench-smoke` EXIT 0 · `rust-ci` EXIT 0 · `md-lint` 0/83 · `rust-wheel-verify` EXIT 0.
- **Recuentos de deuda del registro migrado** (§8): TD-91 (poda de logs sin test automatizado) ⇒ 58 pendientes / 34 completadas; TD-92 (`cu130`/`cu126`/ROCm sin corrida real en GPU) ⇒ 59/34 y después 60/34; TD-93 (`HF_HOME` contado como `LocalModel`) ⇒ 60/34. El veredicto F1 sobre la primera indexación en frío **no se duplica**: ya está en la sección beta.15.

### Changed

- **Limpieza documental (2026-12-11, orden del dueño):** cuatro ADR superados movidos a `docs/adr/deprecated/` (003→014, 006→020, 013→014, 026→027/028) con **cuerpos congelados byte a byte** e índice en `deprecated/README.md`; eliminada la afirmación «MCP-first» de `AGENTS.md` (no era regla del vault); consolidación de deuda técnica; receta de publicación alpha **solo como propuesta futura de TD**, no implementada; `SPEC.md` 205→181, `AGENTS.md` 123→124 (la regla de autorización sustituye a la de §8), `docs/BACKLOG.md` 189→112 y supresión de su `## 8. Change log`, migrando la evidencia a este `## [Unreleased]`; `wizard-cli-vistas.md` 591→499 y `wizard-cli-flujo-consola.md` 507→494. Sin código, commit, tag, Release ni PyPI.

## [0.1.0-beta.22] - 2026-12-17

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Publicado solo en PyPI** (2026-12-17, por orden del dueño, canal `just pypi-publish-beta`): rueda `tepochcalli-0.1.0b22-py3-none-manylinux_2_39_x86_64.whl` (14.950.285 B, `upload_time` 2026-12-17T09:04:18.709955Z, sha256 `5528a2a8272bee8fc24a8bb41cb0f15cb80c5cd15a17549d749dfd829294c11d`); sin tag, sin GitHub Release y sin push; probe `uvx --refresh --from tepochcalli==0.1.0b22 tepochcalli --version` → `tepochcalli 0.1.0-beta.22` en el 2.º intento tras 20 s (el 1.º falló por propagación del índice); `just ci` completo y `just coverage` omitidos por decisión expresa del dueño.
- **V-19 muestra solo el delta de dependencias (`d862c2e`):** NEW/UPDATE/DELETE por nombre en vez de la lista completa; Update salta la pantalla y el sync si el delta es vacío con extra/venv verificados.
- **Update migra el `tepochcalli.toml` real en U2 (`2021df6`, ADR-031):** rename `api_key_env`→`env_name_api_key` conservando el valor, bloque `[extraction]` comentado añadido, negativos conservadores, backup U1 + escritura `600`; C3/D3 preservan `[extraction]`.
- **`rag_status` expone `config.extraction` efectivo (`95bf4d3`, ADR-030):** el techo sube de 220 a 250 medido.
- **Justfile 880→520 líneas (`ae2a0cd`):** 14 recetas bash complejas extraídas a `scripts/*.sh` (mismos nombres, `just --list` idéntico) y corrección de `third-party` (escribía fuera del repo).
- **Test del pin de maturin re-apuntado (`0a940c2`):** el pin se verifica ahora contra `scripts/rust-wheel.sh`.
- **Poda conservadora de comentarios (`c80cbcb`):** −82 líneas netas; el grueso (por-qué/trazas) se conserva.

**Estado:** publicado solo en PyPI (ver el primer bullet); sin tag, sin GitHub Release y sin push. El bump es el espejo one-version de `44aaa97` (beta.21), con los locks regenerados vía `just` (`rust-lock-refresh`, `payload-lock`, `third-party`).

## [0.1.0-beta.21] - 2026-12-16

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Hotfix de campo sobre `0.1.0-beta.20`, publicado solo en PyPI** (2026-12-16, por orden del dueño, canal `just pypi-publish-beta`): rueda `tepochcalli-0.1.0b21-py3-none-manylinux_2_39_x86_64.whl` (14.930.820 B, `upload_time` 2026-12-17T03:57:05Z, sha256 `cc5db8b57bff7df2402ae57035adc207b5792e7d9990012d6b5e24c130086cfc`); sin tag, sin GitHub Release y sin push; el bump es el espejo one-version habitual (15 ficheros más esta sección y los locks generados). Regresión de origen: el pin `markitdown` 0.1.10 —`PdfLimits` con `max_total_chars=2_000_000` por defecto (≈1M de caracteres de salida en dos pasadas)— dejó de indexar PDFs válidos de 952 y 1313 páginas indexables antes de beta.20, envueltos como «documento corrupto».
- **Límites de extracción configurables y sanitizados (sobre el fix base `a1c74c2`):** nueva sección `[extraction]` en `tepochcalli.toml` con defaults 100 MiB de peso, 20M de glifos y 10M de caracteres de salida, aceptados solo dentro de rangos acotados (fuera de rango: warning + default en la carga) y un solo número para el corte por peso y `PdfLimits.max_input_bytes`; `[chunking]` queda acotado (tamaño 256–32768, overlap 0–32767 y pareja `overlap < size`, o ambos vuelven a defaults).
- **Feedback honesto de límites efectivos:** `index_refresh` devuelve en `files[]` el límite que falló (`size_bytes`/`limit_bytes` si es peso; `limit_kind`/`limit_chars` si es el límite PDF, sin inventar un consumo que markitdown no expone) y el conversor responde `VALIDATION_ERROR` con `details` en vez del genérico de fichero inaccesible.
- **Rename sin alias en `[embedding]`:** la clave `api_key_env` pasa a llamarse `env_name_api_key`, sin alias de compatibilidad (un toml con la clave vieja personalizada emite warning y usa el default; hay que renombrar a mano); el README documenta los límites por documento («Per-document extraction limits») con las equivalencias de campo de 952/1313 páginas.

## [0.1.0-beta.20] - 2026-12-16

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Hotfix de campo sobre `0.1.0-beta.19`, publicado solo en PyPI** (2026-12-16, por orden del dueño, canal `just pypi-publish-beta`): rueda `tepochcalli-0.1.0b20-py3-none-manylinux_2_39_x86_64.whl` (14.924.359 B, `upload_time` 2026-12-16T22:38:31Z, sha256 `7037f830…f55fb45e05`); sin tag, sin GitHub Release y sin push; el bump es el espejo one-version habitual (15 ficheros más esta sección y los locks generados).
- **Refresco total de pins (ADR-029 *Accepted*, FTR 2026-12-16; refina ADR-011/018/020/027/028):** Python del payload — `cocoindex` 1.0.25→1.4.0 (imports privados `DeadlineExceededError`/`default_env_loop` intactos en la misma ruta; `watchdog` 6→7.1.1), `markitdown` 0.1.9→0.1.10 (gate `test-converter`), constraint `litellm` `>=1.110.4,<1.111`→`>=1.113.5,<1.114`, **`torch` divergente por extra** (`cpu`/`rocm714`→2.15.0 con `triton-rocm` 3.9; `cu126`/`cu130` se quedan en 2.14.1 porque no existe 2.15 en esos índices de PyTorch; rangos CC de ADR-027 intactos), `sentence-transformers` 6.3.0/`transformers` 5.27.1 y `huggingface-hub` 2.7.0 alineado venv+`HF_PIN`, suelos `constraint-dependencies` a últimas, dev `mypy` 2.4.1 (`--strict` verde sin cambios de código)/`ruff` 0.17.7 doble pin/`pytest`-`coverage`-`xdist` a últimas · Rust `maturin` 1.16.0 ×3, `signal-hook` 0.4.6, `sha2` 0.11.3 (elimina el duplicado del lock; hex manual en `fetch`), `sysinfo` 0.40.5, `ureq` 3.6.0 y resto en rango · `uv` 0.13.16 en commit separado con quirk `UV_PROJECT_ENVIRONMENT` re-verificado empíricamente (sigue vigente) · `THIRD-PARTY.md` regenerado. Huecos declarados en ADR-029: auditoría OSV del árbol relockeado, gfx de torch 2.15+rocm7.14 y cobertura CUDA/ROCm no medibles en esta máquina.
- **Chunking de `cocoindex` 1.4.0 (nota beta.20):** el `RecursiveSplitter` de 1.4.0 hace empezar cada chunk en la línea ATX (doc oficial) y corta limpio en headings con solape solo dentro de prosa; la derivación de `heading` incluye el ATX que abre `char_start` (`HeadingScanner.heading_for_chunk`, `heading_before` intacto) y un documento extraído con `## Sheet` cita `Sheet` — **reindex completo requerido al actualizar**.
- **Gate de latencia single-shot con 429 honesto (§Enmienda beta.20 FZ-1; módulo nuevo `latency_gate.py`, `app.py` 812→712):** cada intento es una llamada directa única a `litellm.aembedding` sin la op de cocoindex (SP3 falsó `num_retries=0`/`max_retries=0` sobre la op) acotada con `asyncio.wait_for(threshold)` duro (SP2: bound de ejecución, cancelación al transporte; anomalía 18276 ms no reproducida en dobles, declarada), con timeout interno del proveedor con margen de 1 s sobre el umbral y pre-import de `litellm` fuera del cronómetro; `wait_for` decide el intento lento; un 429 al primer intento aborta en 1 intento con `E_PROVIDER_LATENCY` y `details.cause="rate_limited"` (`details.cause ∈ {latency_gate, rate_limited}`, `attempts=1`, `attempts_ms=[elapsed]`), solo la lentitud consume los 3 intentos (3 lentos ⇒ `latency_gate`, suma ≤30 s + overhead declarado), precedencia `locked > 429 > lentitud` y demás errores conservan su clasificación vigente.
- **`search` en forma 3b (§Enmienda beta.20 FZ-1; excepción consciente a D59):** el corte de lectura API usa una op directa single-shot (`_DirectLiteLLMOp` en `backend`, `litellm.aembedding(..., timeout=120, max_retries=0)`, sin la capa de reintentos de cocoindex; loop serializado y `api_cut` intactos); el primer 429 emerge y clasifica `INTERNAL` + `details.cause="rate_limited"` en segundos, sin agotar los 120 s. Coste aceptado: se pierde la resiliencia ante un 429 transitorio por-minuto.
- **Embeddings por lotes en la escritura (§Enmienda beta.20 FZ-2; módulo nuevo `embed_batch.py`):** `_extract_and_embed` lanza los `embed()` del documento en ventanas de 64 sobre el batcher interno de la op (`max_batch_size=64` fijo en `ops/litellm.py`) y cosecha en orden; un lote en vuelo por documento (concurrencia serializada preservada), `max_inflight=4` entre ficheros intacto, breaker W=3 por lote, digest/orden/payloads idénticos (golden secuencial-vs-batched) y errores de ventana sin tareas colgadas. Medición del pin: el batcher corre inline el primer `embed` de cada ventana y agrupa el resto (`[1,63]` por ventana; 150 chunks ⇒ 6 requests); tokens y coste invariantes (mismo texto).
- **Update sin flip de `extra` diferido y observabilidad U4/U5 (§Enmienda beta.20 FZ-4; `installed_extra.rs` nuevo, `installer_venv.rs` intacto en 1226):** el wizard persiste el extra efectivo en `.tepochcalli/.installed-extra` y/o lo deriva del `torch-*.dist-info` del venv; U5 lo reutiliza (con provider API/`device=None` conserva el instalado —caso de campo venv cu126 ⇒ 0 uninstall/install de torch—; con device local reutiliza el marker si casa con el torch y solo re-sonda vendor/CC si falta/no casa); si el extra efectivo difiere del deseado, la puerta V-19 anuncia el flip (`cpu → cu126`: se reinstala el entorno + coste) antes de cobrarlo —el flip anunciado en V-19 fuerza el sync de U5 aunque `uv.lock` no cambie e I5 esté hecho, y el anuncio vive dentro de la pantalla V-19 (sobrevive al clear)—; `config embedder` solo actualiza TOML+marker y nunca sincroniza el venv (únicos llamantes de `run_deps_sync`: Install y U5); U4/U5 registran `elapsed_ms` de etapa en el log INFO.

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Benchmarks de campo API beta.19 en el README:** nueva fila en §Performance (OpenCode AI `text-embedding-3-small`, 1536 dims: 5 PDFs / 3060 páginas, 4983 filas nuevas 1315→6298, 43m28s, 5327 requests, 2.0M input tokens, $0.04) más nota de campo honesta (probe persistido 461 ms; primer intento del gate en corrida 1313 ms; extracción NTFS 19,7–520,9 s concurrente, no comparable con btrfs/NVMe; ≈1 request por chunk ≈401 tokens reportados).

## [0.1.0-beta.19] - 2026-12-16

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Hotfix de campo sobre `0.1.0-beta.18`, publicado solo en PyPI** (2026-12-16, por orden del dueño, canal `just pypi-publish-beta`): sin tag, sin GitHub Release y sin push en esta preparación; el bump es el espejo one-version habitual (15 ficheros más esta sección y los locks generados).
- **Gate de latencia de hasta 3 intentos en `index_refresh` (solo provider API; cambia el gate de 1 llamada de beta.18):** la op del gate se construye una vez por refresh y se reutiliza en hasta 3 intentos secuenciales de la misma medición que el probe del wizard (`embed("test")` con `perf_counter`, sin esperas propias), cada uno acotado al umbral de 10000 ms (timeout de construcción del gate = umbral; vencerlo —incluido `DeadlineExceededError`— cuenta como intento lento y acota los reintentos internos de la op); corte al primer intento `<=10000` ms y aborto solo si los 3 superan el umbral, con `E_PROVIDER_LATENCY` y `details` aditivo `{attempts_ms, attempts: 3}` (+ `latency_ms` del último intento). Fallo no-deadline ⇒ clasificación vigente, nunca el código del gate; en local/`none`, cero llamadas extra, y el refresh interno de `add_source` sigue exento (`latency_gate=False`).
- **Deadline de embed acotado a 120 s en escritura/lectura (adenda D-ATTEMPTS; cambia el default de 600 s de la op):** la op del lifespan de escritura y la op de lectura se construyen con `timeout=120` (constante única existente) ⇒ máx. 8 intentos de capa por llamada frente a 24 a 600 s; el gate conserva su deadline propio de 10 s por intento y `cause:"timeout"` sigue saliendo de la tabla vigente para muertes por deadline.

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **`files[]` distingue `embed_failed` de `extraction_failed` (hotfix de campo sobre `0.1.0-beta.18`):** nuevo token estable para fallos del embedder en el núcleo (429/timeout/5xx/auth…), con campo aditivo `cause` del vocabulario cerrado (`auth`, `not_found`, `bad_request`, `rate_limited`, `timeout`, `network`; `null` si no clasifica) solo en entradas `error`; `ms` mide extracción+chunking+embed (núcleo) + sellado, hasta el fallo. `extraction_failed` queda solo para fallos de extracción honestos (markitdown corrupto/sin capa, UTF-8, `OSError` de lectura, TOCTOU de hash) —ya no disfraza un rate-limit de «PDF corrupto».
- **Circuit-breaker W=3 por refresh en la adenda D-ATTEMPTS (hotfix de campo sobre `0.1.0-beta.18`):** tras 3 fallos embed consecutivos en núcleos, el breaker se latchea y los núcleos pendientes salen `embed_failed` (con la última `cause` del vocabulario cerrado) sin extracción ni llamada al embedder; un éxito resetea el conteo, los núcleos en vuelo no se cancelan y el refresh devuelve su `RefreshReport` normal, sin código nuevo de tool.

## [0.1.0-beta.18] - 2026-12-15

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Hotfix de campo sobre `0.1.0-beta.17`, publicado solo en PyPI** (2026-12-15, por orden del dueño, canal `just pypi-publish-beta` de las betas b11–b15): sin tag, sin GitHub Release y sin push en esta preparación; el bump es el espejo one-version habitual (14 ficheros más esta sección y los locks generados).
- **Sanitización V-12 con re-pedido (cambio de comportamiento):** la base sigue las reglas vigentes de `validated_api_base`; el ID se acepta sin whitespace/control interior, sin `://`, comillas, backslash ni backtick, sin `-` inicial y con longitud ≤512, y la clave se registra con `note_secrets` antes del probe sin aparecer en ningún error. ID o clave vacíos ya no abortan en silencio: se re-pide el mismo prompt con ⚠️ estática sin eco (Esc sigue saliendo); el loader de TOML editado a mano no se endurece más en beta.18 salvo paridad evidenciada.

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Gate de latencia en `index_refresh` (solo provider API):** tras el lock y antes de caminar ningún fichero, exactamente 1 llamada probe `test` por la misma construcción del embedder; si tarda >10000 ms aborta sin indexar nada con el nuevo `E_PROVIDER_LATENCY` (`details.cause="latency_gate"`, `latency_ms` medido, `threshold_ms: 10000`; constante `LATENCY_GATE_THRESHOLD_MS = 10_000`) y si la llamada falla manda la clasificación vigente. En local/`none`, cero llamadas extra; el refresh interno de `add_source` pasa `latency_gate=False` (exento: el fichero recién escrito se indexa siempre, sin probe extra) y `search`/conversión quedan sin gate.
- **Benchmarks de rendimiento y coste API en el README:** nueva subsección en §Performance con el campo beta.17 — Go `qwen3-embedding-8b` (refresh A 351 págs, 1472.24 s, 97 requests y < $0.01 según el dashboard; refresh B 444 págs, 617.66 s) y OpenRouter free (795 págs, 190.29 s, $0) — con regla de tres DERIVADA etiquetada (coste sobre tokens reportados, tiempo sobre páginas/chars medidos) y la bandera de que los 31.0k tokens reportados no casan con chars/4, sin afirmar causa.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **V-12: un prompt por campo, sin duplicar:** la pantalla ya no pinta etiquetas de campo ni líneas falsas «▶️ Type…» —el cuerpo queda en los ficheros a tocar y el aviso de clave (mode `600`/gitignored)—; cada campo se pide una sola vez, en orden base→ID→clave, con etiqueta+ejemplo+ayuda en el prompt único de `dialoguer` (p. ej. `https://openrouter.ai/api/v1/` sin `/embeddings` y `nvidia/nemotron-3.5-embed-8b:free`).
- **Probe manual con pantalla de progreso estilo V-13:** «Probar modelo» ya no deja la vista muda hasta 8,3 s: corre dentro de una operación `ui.run_stages` (vista limpia, spinner+barra, stage «Testing embedded model», línea de log inicial solo-host `POST {host}/embeddings — 1 call`, sin clave, userinfo ni cuerpo) y, al salir, el panel de resultado (Embedding OK dims/latency o ⚠️ por causa retenida) se repinta limpio antes de Accept/Cancel; en no-TTY sigue en línea sin ANSI.

## [0.1.0-beta.17] - 2026-12-15

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Hotfix de campo sobre `0.1.0-beta.16`, publicado solo en PyPI** (2026-12-15, por orden del dueño, canal `just pypi-publish-beta` de las betas b11–b15): sin tag, sin GitHub Release y sin push en esta preparación; el bump es el espejo one-version habitual (14 ficheros más esta sección y los locks generados).

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **`api_base`/`api_version` con construcción única y probe manual en V-12:** `[embedding]` gana `api_base` aditivo (excepción Azure acotada a su ruta vía `api_version`); write y read comparten una sola construcción de la op API y los fallos de proveedor se clasifican sin código nuevo con `details.cause`. El wizard pide la base como campo libre opcional (sin presets) y puede probar el modelo con exactamente una llamada real: el éxito no escribe nada por sí solo y el fallo no guarda configuración.
- **`last_probe` persistido tras probe OK:** el resumen del último probe manual exitoso (dimensiones + latencia) queda en `rag_status.embedder.last_probe`; sin probe con éxito, el campo está ausente.
- **Reporting aditivo de refresh y estado:** `index_refresh.files` lista solo documentos binarios y ficheros con problema (omitido si no hay detalle, claves congeladas intactas) y `rag_status` gana, omitidos si ausentes, el host de `api_base`, la bandera de conversión en curso y el último probe.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Conversión síncrona cancelable a 1 h en subproceso sin huérfanos:** `convert_document`/`convert_base64`/`add_source` ya no abandonan el parse a los 120 s; el handler espera en subproceso acotado por `timeout.execution` = 3600000 ms en el payload y, al vencer o cancelar, el parse termina antes de responder (solo se escribe `.md` si terminó dentro del bound).
- **Supervivencia del transporte MCP tras cierre del pipe y log persistente:** `__main__` captura el cierre del pipe stdio del cliente y sale limpio sin traceback, y el server escribe un log persistente rotado 5 MB × 3 bajo `.tepochcalli/logs/` (secretos redactados), con `stdout` exclusivo para JSON-RPC.
- **Embed de lectura serializado en un loop dedicado:** fuera el `asyncio.run` por llamada en el camino caliente; un único hilo con loop persistente y candado de inferencia serializa el embed de lectura (la primera carga ocurre una vez, bajo candado).
- **Headings derivados solo donde el extracto trae ATX:** el `heading` se deriva con el scanner real también en documentos extraídos (Office emite `#`); donde no hay ATX —el PDF de markitdown no los trae— sigue `null` honesto, sin heurística inventada.
- **Memo por contenido con re-sellado de ruta:** la parte cara de `index_file` se memoiza por sha256 del contenido + config (no por ruta): renombrar o mover un fichero ya no re-extrae ni re-embede, y la capa fina re-sella la ruta actual al upsertar para que las citas nunca lleven la ruta vieja.

## [0.1.0-beta.16] - 2026-12-11

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Publicación formal por tag — primera beta por el canal contractual** (CONTRIBUTING §6): el tag `tepochcalli-v0.1.0-beta.16` dispara `publish.yml` (rueda PyPI) y `release.yml` (tar del payload + sha256 como prerelease); las betas b11–b15 salieron solo a PyPI sin tag. Rueda construida y verificada en local (`rust-wheel-verify`: `uvx OK`, payload 952 ficheros = `git ls-files`) por orden del dueño (2026-12-11).
- **Progreso visible con `TERM` dumb o ausente** (commit `ddb0938`, clase producto): `has_tty()` exige ahora también `!console::is_dumb()` —el mismo predicado que indicatif— y `repaint_header()` se gatea con `clears_on_screen()`. Antes la barra nacía oculta (`ProgressDrawTarget::hidden()` bajo `TERM=dumb`) y el wizard no pintaba NADA de progreso; reproducción byte a byte en CI con `TERM=dumb`, origen de los 2 tests PTY en rojo.
- **Compilación Windows restaurada** (commit `d7db2f1`): `SigintGuard::new` partida por `cfg` (en Windows devuelve `None`, contrato documentado) y `kill_group(&mut Child)` en ambos targets; cierra E0433/E0596 de `std_proc.rs`, destapados al arreglar el staging de `wheels`. Hueco conocido: Ctrl+C en prompt no se convierte en `UserAborted` en Windows.
- **Gate CI endurecido** (commit `f799ca1`): allowlist de gitleaks con 4 regexes exactas de fixtures de test verificados (sin desactivar reglas) y staging de `wheel-data/` en `wheels.yml` vía `git archive` (maturin moría con «No such data directory»; los 5 targets construyen).
- **Depuración documental incluida** (commits `faf61d1`, `a2f2827`): ADR-003/006/013/026 → `docs/adr/deprecated/` con índice `deprecated/README.md`; `## 8. Change log` eliminada de `docs/BACKLOG.md` con su evidencia única migrada a `## [Unreleased]`; `docs/TECH_DEBT.md` reescrito (60 pendientes / 31 completadas; cinco temas del dueño; TD-94 propuesta alpha no implementada); 15 punteros `BACKLOG §8` en ADRs activos → `CHANGELOG.md`; `wizard-cli-vistas.md` 591→489 y `spec-embeddings.md` 556→497. Estos dos commits sí fueron solo documentación: no tocaron `crates/` ni `obsidian-workspace/`.

## [0.1.0-beta.15] - 2026-12-11

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Sección `[chunking]` generada por defecto** (`de650ef`): los builders del wizard
  emiten `[chunking]` con 1536/192 bytes y los comentarios de `.example`;
  `with_trust_remote_code` inserta antes de `[chunking]`. Change C3 y Delete D3
  preservan verbatim un `[chunking]` personalizado por splice, y Update sigue sin
  tocar el toml (ADR-024).
- **`index.configured_roots` aditivo en `rag_status`** (`f6be31c`): expone las raíces
  configuradas desde el seam de `INDEXER_DIR`; `available_roots`,
  `last_refresh_roots` y D67 quedan intactos. Tool, skill del payload y spec quedan
  aclarados sobre qué es cada conjunto de raíces (estimación de presupuesto en el
  caso peor ≈ 214 < 220, ADR-025).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Concurrencia del embedder** (`f6be31c`): el server protege `_backend` y
  `_config_snapshot` con un único `RLock` (llamadas anidadas confirmadas sin riesgo),
  el backend serializa la construcción del lector, y el embedder local registra el
  detalle del corte y reintenta una vez antes de mapear el error como hasta ahora
  (sin códigos nuevos) — desaparece la carrera transitoria de las lecturas.
- **Primera indexación en frío documentada como normal (F1, sin cambio de código)**:
  251 s la primera vs 13 s en caliente es coste inherente al arranque en proceso
  (lifespan de CocoIndex una vez por proceso, carga lazy de SentenceTransformer +
  import de torch/CUDA y primera creación de LMDB/tabla dentro del primer refresh;
  snapshot local, sin descarga). Que write y read carguen por separado queda como
  mejora futura opcional, no corregida en esta versión.

## [0.1.0-beta.14] - 2026-12-11

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **UI completa en inglés** (`fbe03ea`): filas 1-12 de la auditoría visual — V-19/V-20,
  el gate, el estado `degraded` y los alias quedan en inglés — y eliminada la línea
  `[Logs del instalador]` de las pantallas de operación.
- **Torch por compute capability** (`f16aa7f`, [ADR-027](docs/adr/adr-027-torch-por-compute-capability.md)):
  la sonda devuelve `name,compute_cap` y el wizard mapea el device con esa sonda —
  CUDA con 5.0 ≤ CC < 7.5 sincroniza el extra `cu126`; el resto de CUDA (≥ 7.5,
  desconocido, < 5.0) usa `cu130`. El payload gana el extra `cu126` con conflictos por
  pares `cpu`/`cu126`/`cu130` en un único lock (180 paquetes).
- **Reintento CPU tras fallo del gate** (`558bcb3`): si el gate de Install falla, se
  ofrece un prompt explícito de reintento en CPU — sin re-descarga, persiste
  `device = cpu` — o rollback si se aborta; la decisión es del usuario, nunca un
  fallback silencioso.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Precheck de device no soportado** (`558bcb3`): `embed-check` responde con el error
  tipado `E_DEVICE_UNSUPPORTED` cuando la GPU no puede ejecutar la variante elegida,
  en vez de morir con el fallo genérico del gate tras descargar e instalar.

## [0.1.0-beta.13] - 2026-12-10

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **UI híbrida** (`7539c89`, `3f17568`): vistas limpias entre pantallas, pausa real de
  la barra de progreso en los prompts, V-19/V-20 a pantalla completa (`Screen`), paneles
  internos al log, fuera los `*complete` duplicados, `clear` desacoplado de `NO_COLOR` y
  trail `[INFO C]` en el cierre de operación.
- **ChangeEmbedder** (`1133fbe`, `f464096`): el gate de verificación ya no re-descarga el
  modelo (snapshot local con `HF_HUB_OFFLINE` + `verify`), `Summary` informa el embedder
  correcto tras el cambio y el escaneo C1 ignora el junk de `HF_HOME`.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **ChangeEmbedder cancelable** (`1133fbe`): el camino de cambio usa `CancelAwareProc`,
  así que la cancelación del usuario detiene también los procesos lanzados desde Change,
  no solo los de Install.
- **MCP `protocol: legacy`** (`0bbe2d8`): la entrada gestionada de `tepochcalli-rag` fija
  `"protocol": "legacy"`; `Update` repara los vaults ya creados con la beta.12, que
  quedaron sin esa clave.
- **Solo local**: bump one-version `0.1.0-beta.12` → `0.1.0-beta.13` en los carriers
  vivos (`0.1.0b13` en `uv.lock`), incluido el ejemplo diferido de
  `.github/workflows/release.yml`; preparación **sin publicar** por decisión del dueño:
  sin tag, sin Release, sin PyPI y sin push.

## [0.1.0-beta.12] - 2026-12-10

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Torch por device** (S3 `c3d16de`, [ADR-026](docs/adr/deprecated/adr-026-torch-por-device.md)
  `3d94717`): `torch` sale de las dependencias directas a extras en conflicto `cpu`/`cu130`
  en un único lock universal, con `[tool.uv.sources]` por extra; el wizard sincroniza con
  `--frozen --no-dev --extra` según el `device` persistido (`cuda`/`cuda:N` ⇒ `cu130`) y
  `UV_LINK_MODE=copy`, y el gate `embed-check` recibe `--device` hasta
  `SentenceTransformer(device=...)`, sin fallback silencioso. El venv de desarrollo fija
  `--extra cpu` (sin él la resolución por defecto instalaba la pila cu130 sobre la CPU:
  medido, 20 paquetes y ~4 min de copia en NTFS).
- **V-19 con lista filtrada** (S4 `cf70c51`): antes del consentimiento se listan los
  paquetes bloqueados del `uv.lock` filtrados por el extra elegido (`cpu` excluye la
  entrada `+cu130` y el subárbol `nvidia-*`/`triton`/`cuda-*`; `cu130` excluye `+cpu`);
  lock ilegible ⇒ cuerpo genérico y `--non-interactive` avisa solo el conteo.
- **V-20 opt-in** (S4 `cf70c51`): puerta antes de `embed-check` en Install I5 y en
  Change-Embedder (saltar es la opción por defecto; la duración anunciada sale de
  `gate_timeout()`); saltar no es fallo — Install sigue con `dims` nulos y `verify` corre,
  Change aplica la config sin verificar y ambos cierres avisan de modelo sin verificar;
  no interactivo omite con el hito de log `gate omitted: non-interactive` y `Esc` propaga
  `UserAborted` al rollback. Update no lleva V-20.
- **Una barra con etapa visible** (S4 `75cbb33`): seam de suspensión
  (`LiveOutput::set_suspended`/`suspended_print`) para que prompts y paneles no peleen con
  `indicatif` en stderr; cabecera persistente (`ProgressSpec`: vault, ficheros/dirs, aviso
  ESC y zona de logs) en los cinco sitios de operación; nomenclatura de etapa
  (`Stage::name` + `ui_label`) fijada antes de cada subpaso I1–I5 y C/D; la línea `tqdm`
  del hijo es sufijo del mensaje compuesto (etapa · hecho · transcurrido · ETA) y el
  `stdout` del hijo drena en vivo como `stderr`; la escritura en operación pasa por
  `ports::emit_log`.
- **Log fiel y gate observable** (S2 `24f17ab`): la línea completa del hijo viaja al
  archivo (`log_full`) y la pantalla conserva el corte de 100 columnas; el `stdout`
  recogido se vuelca al log acotado a 200 líneas con marcador; cada spawn deja un `DEBUG`
  con programa/`argv`/`cwd` y solo claves del entorno (nunca valores); el anuncio de
  rollback V-18 se espeja al log de la corrida; cada sub-hito del gate deja su línea
  `gate substep started` y el monitor emite heartbeat si no cambia en >60 s.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Presupuesto del gate**: 900 s → 1800 s con override `TEPOCHCALLI_GATE_TIMEOUT_SECS`
  (inválido/`0` ⇒ default); evidencia: corrida fría en NTFS muerta a 900 s sin progreso.
  El arranque de `embed-check` ya no importa `cocoindex` ni el conector `lancedb`
  (`resolve_vault_root` a `config.py`; `__main__` sin `.app`).
- **V-18 en vivo y retorno al menú** (S4 `cf70c51`): `InstallSnapshot::restore_plan`
  predice la lista de restauración y la pantalla de rollback se pinta antes de compensar,
  bajo su propia barra con progreso por bloque; en el flujo de menú todo fallo compensado
  vuelve al menú guardando `pending_exit`, que se entrega al elegir Exit (los
  subcomandos directos conservan sus códigos inmediatos 41/42/130).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Verificación del venv editable y purga de residuo** (S1 `6d5d535`): I5 exigía el
  directorio físico `tepochcalli_mcp` en `site-packages`, pero `uv sync --frozen` instala
  el payload editable (dist-info + finder `__editable__`); la verificación acepta ambas
  formas y el detalle de fallo nombra rutas buscadas, entradas y lo esperado. La
  compensación purga además `__pycache__`/`*.egg-info` generados y el `db/` creado en
  esa corrida (conserva uno preexistente con contenido); los snapshots de modelo
  completos se conservan por diseño ([ADR-023](docs/adr/adr-023-instalacion-por-etapas.md)
  §4.6).
- **Riesgos abiertos** (sin maquillar): la sincronización `cu130` **no se ha ejercitado
  de extremo a extremo en hardware GPU** (solo resolución del lock: `torch
  2.14.1+cu130` publicado en el índice; el gate con `--device` queda cubierto por tests
  con fakes); una instalación limpia en frío sobre NTFS puede superar los 15 min incluso
  saltando el gate V-20 (descarga del modelo + copia de dependencias); el gate es ahora
  opt-in por defecto-salto, así que el camino de modelo sin verificar (aviso en el
  cierre) queda como ruta habitual, no excepcional. Residuales menores de esta ola:
  `Esc` en el menú sale con 41 en vez de devolver `pending_exit`, el aviso de modelo
  sin verificar de Install viaja en línea de log y no en la pantalla V-17, y la
  descarga I2 comparte la constante elevada de 1800 s.
- **Solo local**: bump one-version `0.1.0-beta.11` → `0.1.0-beta.12` en los 10 ficheros
  canónicos (`0.1.0b12` en `uv.lock`) + default `pypi-publish-beta` (el ejemplo de
  `.github/workflows/release.yml` no se toca: sin edición de workflows en esta
  preparación); **sin tag, sin Release, sin PyPI, sin push** — la publicación sigue
  pendiente de orden expresa del dueño.

## [0.1.0-beta.11] - 2026-12-08

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Install por etapas I1–I5** (S3 `f93556a`): enum `Stage` por operación, unión de árboles
  payload-gana + merge `mcp.servers.tepochcalli-rag` (I1), downloader S2 omitida con «Set up
  later» (I2), solo `tepochcalli.toml` (I3), puerta V-19 (I4: `--non-interactive` ⇒ YES+WARN),
  `uv` pineado + `venv` + `uv sync` + gate `test-embed` + `index-meta.json` con `revision` (I5);
  `--skip-model`, `--resume` por etapa y `.install-state` legacy b10 mapeado.
- **Update U1–U5** (S4 `cb82042`): backup `.tepochcalli-backup-<UTC>/` con exactamente 2 ficheros
  (dir 700, ficheros 600), refresh que conserva `[embedding]`/`api_key`, alcance solo a los 3
  gestionados (`AGENTS.md` y `MODEL_DIR` intocables), rollback byte-a-byte + purga staging.
- **Change/Delete C1–C3/D1–D3** (S5 `e7fb0ae`): 4 módulos <500, acumulación sin re-descarga del
  HEAD, aviso «índice obsoleto hasta `index_refresh`»; `swap.rs` (925) y `embedder_gc.rs` (139)
  borrados, `--keep-previous` muerto.
- **Remove R1–R4** (S6 `4d145ab`): orden P6 (harness → `MODEL_DIR` → `.tepochcalli/`), V-18 honesto
  sin restore, «Finish removal» tras SIGINT, V-17 borrado/conservado.
- **Log por niveles + CUDA visible** (S7 `15c2612`): `tracing` 0.1.44 + `subscriber` 0.3.23 +
  `appender` 0.2.5, `run-<pid>.log` en `state_dir()`, trail `[HH:MM:SS.mmm LEVEL etapa]`,
  beta⇒DEBUG / estable⇒WARN, precedencia `TEPOCHCALLI_LOG`>`RUST_LOG`; scrub `hf_`/`sk-` en
  archivo y trail con unit del redactor; selector CPU/CUDA/`cuda:N` en V-08/V-10/V-14.
- **Downloader por CLI de HF** (S2 `f279382`): `uvx --from "huggingface_hub==1.33.0" hf download
  --revision <sha>` con cwd `state_dir()`, SHA vía `hf models info --format json`, total por
  `--dry-run` (None sin red, sin `%` inventado), tqdm stderr→barra, SIGINT killpg + purga solo
  parciales.
- **Pin aislado `test_mcp_server.py:329`**: `rag_status.config` gana `model_dir` (relativa corta)
  y el assert del contrato la exige en orden.
- **Skill `latex-document-skill`** (`197d534`): 40ª skill del payload — LaTeX a PDF (curriculum,
  papers, tesis, posters, formularios, mail-merge, diff, gráficas) con 116 ficheros (8,2 MB); los
  81 previews de `examples/` se retiran en `8f298a9` porque no son runtime y dejaban la rueda por
  encima de su techo de 20 MiB.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **`MODEL_DIR` canónico plural** (S1 `eb20fcb`): `config.py` resuelve desde la env `MODEL_DIR`,
  default `.tepochcalli/models`; frontera B′ (`..`/symlink ⇒ `VALIDATION_ERROR`); `rag_status`
  publica `config.model_dir`; `opencode.json` + espejo `wheel-data` + `.gitignore` (staging/backup)
  y deny `edit` sobre staging.
- **[ADR-025](docs/adr/adr-025-techo-rag-status-220.md)** Accepted 2026-12-08: techo `rag_status`
  200→220 por `config.model_dir` — medido sano 157 · `none` 167 · mismatch 157 · 3 raíces 174 ·
  diagnóstico 205<220; forma relativa corta (margen 15).
- **Spec dividida** (S3, TD-82/TD-83 cerradas): `spec-installer-wizard.md` 365 + historial 375
  (ambas <500); 323 tests reescritos con `Stage`; `grep F[1-8]` solo histórico comentado.
- **Gates CP-8 verdes**: `just quality` (771 unit) · `test-mcp-wire` 28 · `test-acceptance` 10 ·
  `rust-ci` · `test-engine` 80 · `test-converter` 12 · `coverage` 96 % (983 passed) · `md-lint`
  0/83 · `mermaid-check` · revisión `code-reviewer` GO con menores (M-1/M-2 aplicados).
- **Payload gana en las gestionadas**: Install pasa a unión de árboles con el payload ganando en
  `.opencode/`/`.tepochcalli/` y merge por clave de `opencode.json` (ADR-024, `5b32eff`).
- **Lector de `MODEL_DIR`** (`07d71c3`): el wizard resuelve y obedece `MODEL_DIR` del
  `opencode.json` en vez del default fijo.
- **Rendimiento de `search`** (`63069d8`): evita proyectar el índice entero en cada búsqueda.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Snapshot parcial** (`a5e643f`): reutilizar un snapshot exige config y pesos reales; un
  directorio a medias deja de pasar por modelo instalado (P0).
- **Install repara lo gestionado** (`5b32eff`): re-instalar vuelve a publicar `.opencode/`,
  `.tepochcalli/` y el merge de `opencode.json`; antes un árbol incompleto quedaba sin reparar (P0).
- **`remove` exige vault** (`39c39ce`): sin vault válido no borra entradas gestionadas.
- **`api_key` en el backup** (`01ced38`): el `.tepochcalli-backup-<UTC>/` se ignora antes de copiar
  y no acaba versionado ni en el staging.
- **`publish.yml` sin staging del payload** (hueco preexistente): en un checkout limpio
  `wheel-data/` está gitignored y maturin 1.15 aborta con «No such data directory»; el job
  instala `just` 1.59.0 pineado y corre `just rust-wheel-verify` (staging desde `git ls-files`,
  techo, contenido y `--version`) antes de publicar. Rueda beta.11 medida: 13,3 MiB.
- **URL con credenciales** (`5eafec7`): el `userinfo` de las URLs que anuncia `install` se redacta.
- **Fallback del log** (`f8fb96c`): la pantalla redacta secretos aunque no haya subscriber.
- **argv de HF** (`efb7e08`): valida id y revisión y aísla el argv del hijo con `--`.
- **`config.valid`** (`fcb6953`): un aviso de `MODEL_DIR` aceptado no invalida la configuración.
- **Symlink del default** (`84d33c4`): se acepta el default canónico de `MODEL_DIR` con
  `models` symlink.
- **Ruta absoluta en el error** (`6f2c502`): el fallo de `MODEL_DIR` no filtra la ruta del vault.
- **Orden D2/D3** (`ec700bb`): se escribe `none` antes de borrar el snapshot del embedder.
- **Cabecera `adapters/logging.rs`**: tramo 501–700 → 701–1000 con advertencia de refactorizar
  ASAP (mide 720; un solo seam cohesivo, sin partir el fichero en este commit).
- **Riesgos abiertos** (no bloquean; van como `shortcut:` en el código donde aplica):
  probe de exclusiones grueso en I2 — `shortcut: posible find *.onnx con red real, verificar
  con descarga real`; token `trust_remote_code` no migrado — `shortcut: migrar el token al
  downloader CLI`; C2 sin `%` en vivo — `shortcut: solo hitos, sin porcentaje`; C2 sin gate
  `test-embed` — `shortcut: el corrupto se detecta en index_refresh`; heurístico de staging con
  posible título impreciso — `shortcut: solo borra staging, nunca el vault`; smoke I5 no
  verificado como preexistente; `logging.rs` con poco margen + `shortcut:` en ports (texto plano
  fuera de `run_stages`).
- **Solo local**: bump one-version `0.1.0-beta.10` → `0.1.0-beta.11` en los 11 ficheros canónicos
  (`0.1.0b11` en `uv.lock`) + default `pypi-publish-beta`; **sin tag, sin Release, sin PyPI,
  sin push** — publicación solo con orden expresa del dueño.

## [0.1.0-beta.10] - 2026-12-04

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Aviso de re-indexado al cambiar de modelo**: F6 (y el swap de `config embedder`) avisa de que
  el índice debe reconstruirse con el embedder nuevo (`039bd3f`).
- **Log incremental `install-<pid>.log`** desde el arranque del wizard, no solo desde la fase que
  lo abre (`7a98d14`).
- **Progreso de compensación**: `rollback: removing … n/total · N%` con la causa por ruta
  (`54712d0`).

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **El install ya no construye el índice**: F7 solo escribe `index-meta.json` y el build del
  índice se aplaza al harness (`index_refresh` del MCP, idempotente y reconstruible desde cero);
  `index-meta.json` pasa a significar «embedder configurado» (`039bd3f`).
- **Verificación F8 estructural en Rust**, sin arrancar Python: entrada MCP, intérprete,
  `tepochcalli_mcp` en `site-packages`, `provider` e `index-meta.json` — **1,1 s** medidos frente
  a los **>300 s** del probe `rag_status` (`ab18b0b`).
- La **primera búsqueda** del harness paga el import del stack ML (~250 s medidos): el install ya
  no lo paga, el primer `search` sí. F5 sigue copiando **2,1 GB** por install, sin `--resume`.
  **Solo local**: sin tag, Release ni PyPI.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- El **panel de fallo muestra `status:` y `detail:` reales** (stderr, exit o señal), en pantalla y
  en el log (`8cb53dc`).
- El **Summary solo celebra con exit 0**; ya no informa de éxito tras una compensación (`4d63990`).
- **`(compensated)` no se afirma antes de tiempo**: `PhaseFailed` se reporta sin ese sufijo hasta
  que la compensación termina (`8cb53dc`).

## [0.1.0-beta.9] - 2026-12-04

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Interfaz completa en inglés** —pantallas, menús, prompts, progreso, errores y `--help`— con la
  documentación del repositorio en español (`73f2dc2`, `3d9a3af`, `32f4bd9`).
- **`Esc` en las cajas de texto** (V-11 ID, V-12 API key) vuelve al menú principal sin cancelar la
  instalación; `Ctrl+C` sigue siendo la cancelación global (exit 41 en prompt, V-18 en fases que
  escriben o descargan).
- **Cabecera con modelo y device instalados** en el menú y las pantallas, y más feedback/logs en
  Update, Remove y la descarga (`1b35105`).
- **Peso real de descarga antes de confirmar**: bytes de `dry_run=True` filtrados por
  `allow_patterns`, derivados del modelo + revisión elegidos, con el espacio libre necesario
  (staging ≈2×) y `unknown (offline)` si la sonda falla — nunca un valor inventado ni un modelo
  por defecto.
- **stderr en vivo**: stdout y stderr del hijo se drenan en hilos paralelos; la línea `tqdm`
  (`\r`, ANSI fuera, 100 columnas) actualiza la barra y el resto va como log encima; sin TTY las
  mismas líneas salen en texto plano, una por segundo como mucho (`b91947a`).
- **Sub-hitos con tiempo real** en F5 (venv, paquetes, imports), F6 (ML stack, descarga, carga,
  escritura) y F7 (índice), en H7 (scope a scope) y en H8 (lotes de 512 entradas, ≤4 informes/s,
  `%` solo con el total del recorrido previo) (`b91947a`, `67ad351`).
- **`TEPOCHCALLI_PROBE_TIMEOUT_SECS`**: default 120 s en producción; solo el test F8 lo sube para
  el probe `rag_status` sobre fuseblk (>300 s medidos), que ponía el gate rojo por latencia y no
  por cableado (`f06cba1`).

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Descarga filtrada por peso**: `openvino_model.*` queda fuera de los patrones junto a
  `onnx`/`tf`/`pytorch`, así que el peso mostrado y el descargado coinciden. Medición puntual de
  referencia: **1.905 GB → 0.658 GB** — cifra medida, no requisito ni constante de código.
  La barra se fuerza en stderr cuando no hay TTY y la caché hub se borra tras publicar el
  snapshot estable (`075d639`).
- **Staging atómico** (ADR-022): el contenido nuevo se materializa y valida en
  `.tepochcalli-staging/` y se publica por `rename` por entrada; **sin journal ni backup**. Remove
  borra directo (renombra al staging y lo elimina) y su cancelación deja el staging para borrar
  (`df08222`).

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- La barra `tqdm` ya no queda muda en pipe: se dibuja en stderr cuando no hay TTY (`075d639`).
- Flake del gate F8 en fuseblk por el timeout fijo de 120 s del probe (ahora configurable por
  entorno, default intacto en producción) (`f06cba1`).

### Limitations

- En Windows la publicación por `rename` usa `Replace`, que no es atómica; el staging queda
  escrito pero la sustitución puede no serlo.
- `remove` sigue borrando ~45.000 ficheros: los lotes informan el avance, no aceleran el borrado.
- El **venv permanece dentro del vault** (decisión del dueño 2026-12-04): se evaluó moverlo a
  `state_dir()` para evitar ~45.000 inodos en NTFS y se rechazó; el coste de F5/H8 en fuseblk
  queda declarado.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- [ADR-022](docs/adr/adr-022-instalacion-staging-atomico.md) Accepted 2026-12-04 (sustituye el
  journal + backup de ADR-016) y enmiendas in place de ADR-019 (`Esc`→menú, UI inglesa) y
  `spec-installer-wizard`; `docs/BACKLOG.md` §8 registra descarga filtrada, progreso y la
  decisión del venv.
- Bump one-version `0.1.0-beta.8` → `0.1.0-beta.9` en los 11 ficheros canónicos (`0.1.0b9` en
  `uv.lock`) y en el default de `pypi-publish-beta` del Justfile. **Solo local**: sin tag,
  Release ni PyPI; `0.1.0b8` publicada no se retira.

## [0.1.0-beta.8] - 2026-12-04

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Grafo del wizard como dato puro**: las 6 rutas del flujo (Install, Change Embedder ×3, Update,
  Remove) se pintan desde una única fuente y el menú las recorre antes de despachar; V-07…V-17
  comparten cabecera, separador, ayuda, `📂` y pie con el resto de pantallas.
- **Selector `->` visible en V-01/V-05** y en cada pantalla; V-05 muestra `Si`/`No` de forma
  explícita y V-18 nombra los ficheros restaurados.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Pantallas limpias (orden del dueño 2026-12-04)**: cada transición V-* borra la anterior con
  `\x1b[H\x1b[2J\x1b[3J` sobre la misma terminal, sin alternate-screen; no-op en pipe o con
  `NO_COLOR`. Deroga «scroll natural / sin Clear; la salida anterior queda visible»
  ([ADR-019](docs/adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-04, Accepted).
- **V-14 detrás de la confirmación**: las respuestas de V-11/V-12 viajan al buzón en memoria antes
  de V-05, así que la pantalla de ficheros/hardware ya no se pinta bajo la barra; V-18 entra con el
  bloque común y, tras un 41, vuelve al menú según el estado restaurado.
- **Limitaciones declaradas** (sin TD nuevo): las entradas directas a `install`/`update`/
  `remove`/`config embedder` siguen con `stage_header` simple y no pintan el bloque común; V-09
  reutiliza el swap con `provider=none` + GC; el retorno a menú tras V-18 por un 41 está cubierto
  por rama de código, no por PTY.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- Corrección de UI entregada en 6 commits (`df0a502`, `3da5616`, `c5833a8`, `6ece9eb`, `81a522c`,
  `198a3f8`) sobre la rueda `0.1.0-beta.7` que probó el dueño: pantallas acumuladas como un log,
  selector invisible, V-14 antes de la confirmación y V-18 sin bloque común ni retorno al menú.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- [ADR-019](docs/adr/adr-019-asistente-cli-consola.md) enmendada in place con
  `## Enmienda 2026-12-04 (Accepted)` (texto Accepted original intacto); `docs/BACKLOG.md` §8,
  `docs/WORKFLOW.md`, `docs/backlog/wizard-cli-flujo-consola.md`, `decisiones.md`, `APPFLOW.md`,
  `ARCHITECTURE.md` y `spec-installer-wizard.md` alineados. La instantánea del dueño sigue
  byte-idéntica: es guía visual, no inventario literal — se conserva `Configurar después (sin
  índice, RAG degraded)` en V-10/V-14 aunque el pegado muestre solo 4 filas.
- Bump one-version `0.1.0-beta.7` → `0.1.0-beta.8` en los 11 ficheros canónicos (`0.1.0b8` en
  `uv.lock`) y en el default de `pypi-publish-beta` del Justfile. **Solo local**: sin tag,
  Release ni PyPI; la rueda `0.1.0b7` publicada no se retira.

<!-- markdownlint-disable-next-line MD024 -->
### Security

- Sin credenciales nuevas ni cambios de permisos: la limpieza emite ANSI solo en TTY con color y
  es no-op en pipe/`NO_COLOR`, así que la salida redirigida sigue siendo texto plano y parseable.

## [0.1.0-beta.7] - 2026-12-03

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Wizard CLI de consola ([ADR-019](docs/adr/adr-019-asistente-cli-consola.md))**: la TUI
  full-screen se retira (`ratatui 0.30`/`crossterm 0.29`) y el asistente pasa a bloques de consola
  con `dialoguer 0.12` + `indicatif`. Siete tajadas S1–S7 y 71 tests UI con menú V-01…V-18,
  `remove` canónico (`uninstall`/`desinstall` quedan como alias deprecados que caducan en `0.1.0`
  estable), Ctrl+C por alcance y V-18 que avisa antes de compensar y admite salida forzada (130).
- **Embedders sin default ([ADR-020](docs/adr/adr-020-catalogo-embedders-sin-default.md))**: no hay
  modelo default ni preseleccionado. V-10 pregunta **cómo ejecutar** (CPU, CUDA solo si hay GPU,
  API Key, Configurar después o Cancelar) y el ID de HuggingFace se teclea en V-11/V-12, saneado a
  etiquetas de embedding y verificado por el gate `test-embed`; sin modelo, RAG `degraded` con
  `provider none` y `E_NO_EMBEDDER`.
- **Badge ✅/⚠️/⛔ sobre el ID tecleado**: la clasificación contra el hardware del host usa metadatos
  reales de HF — `ram_mb` desde `safetensors.parameters.total`, `disk_mb` desde `siblings[].size`
  con `?blobs=true` y, sin `safetensors`, estimación por peso de ficheros — y se muestra en la
  confirmación previa al gate; sin dato el badge es `Unknown`, nunca una cifra inventada.
- **`install --non-interactive --model <id> --revision <sha40>`**: el modo headless vuelve a poder
  instalar un modelo; los cuatro usos inválidos salen 2 antes de tocar red o TTY.
- **Payload embebido en la rueda**: `[tool.maturin] data = "wheel-data"` con el árbol en
  `wheel-data/data/obsidian-workspace/`; resolución `TEPOCHCALLI_PAYLOAD_DIR` →
  `current_exe().canonicalize()/../..` → `CARGO_MANIFEST_DIR/../../obsidian-workspace` (fallback de
  desarrollo) y `PayloadCorrupt` si falta alguna pieza. `--payload-url`/`--payload-sha256` e
  `installers/install.sh` quedan solo como compatibilidad con releases antiguas.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Config en `.tepochcalli/tepochcalli.toml`** (raíz del runtime,
  [ADR-021](docs/adr/adr-021-config-tepochcalli-toml.md)): gitignore por fichero, `api_key` en claro
  con permisos `600` y regla global `deny` para los agentes, con excepción del `.example`.
- **`rag_status`** gana el campo aditivo `trust_remote_code` (bool); shape y taxonomía `E_*` no
  cambian.
- **Progreso honesto**: el `%` solo aparece con el total real de `snapshot_download(dry_run=True)`;
  sin total se muestra texto de estado, nunca un porcentaje inventado.
- **Un solo camino por concepto** (refactor de cierre): un walker de payload (`walk_tree` +
  `EntryPolicy`, cierra TD-67), una costura de cancelación (`run_phases_stages` 371→263 líneas), una
  política de id libre, un `gate_and_report` y un medidor de tokens.
- El wizard deja de honrar `TEPOCHCALLI_RELEASE_BASE_URL` y se retira el clúster de resolución por
  sidecar/tag de GitHub Releases (19 símbolos sin caller de producción); `release.yml` sigue
  publicando el tar + sha256 como artefacto de compatibilidad.

### Removed

- El catálogo embebido de presets (`presets.toml`, `Preset`, `catalog_rows`, `parse_presets` y
  `EmbedderChoice::{PresetDefault, PresetLarge}`): sin catálogo no hay SHA de reserva y un pick local
  sin `revision` SHA-40 ya no escribe `provider = "local"` — el error es tipado.
- El código muerto de la TUI y del canal de GitHub Releases.

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- Un config ilegible ya no se borra al abortar un swap: `read_optional` solo devuelve `None` en
  `NotFound` y el resto se propaga.
- Esc dentro de F6 compensa si F3–F5 escribieron (`should_compensate` decide por evidencia de
  escritura) y Ctrl+C llega por igual a `swap`, `remove`, `update` y `reindex`.
- El `.tmp` del config nace `0600` en vez de `0644` con la API key dentro, y la plantilla documenta
  `install -m 600` en lugar de un `cp` que dejaba el fichero legible por todos.
- `install --non-interactive` sin modelo ya no escribe `model = ""` con exit 0: el swap materializa
  con el gate antes de escribir la config.

<!-- markdownlint-disable-next-line MD024 -->
### Security

- **La descarga no hereda `trust_remote_code`**: solo lo recibe por parámetro explícito, así que un
  `index_refresh` no puede descargar y ejecutar el `.py` de un repo sin consentimiento por corrida;
  la carga de un snapshot ya materializado sí honra el flag registrado (ADR-020 §4.4).
- `publish.yml` fija `astral-sh/setup-uv` con la misma revisión que `ci.yml` en el job que maneja
  `PYPI_API_TOKEN`.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- [ADR-019](docs/adr/adr-019-asistente-cli-consola.md)/
  [020](docs/adr/adr-020-catalogo-embedders-sin-default.md)/
  [021](docs/adr/adr-021-config-tepochcalli-toml.md) **Accepted 2026-12-01**, con enmiendas in place
  del 2026-12-02 y 2026-12-03, y cinco specs enmendadas. `docs/APPFLOW.md` con la tabla V↔F y las 18
  pantallas; BACKLOG dividido en índice + 6 ficheros (`docs/backlog/`, D-011/D-012/D-013) con la
  instantánea del dueño congelada íntegra. `TECH_DEBT` reetiqueta TD-61, da de alta TD-74 a TD-80 y
  cierra TD-81 sin rename.
- Bump one-version `0.1.0-beta.6` → `0.1.0-beta.7` en los 11 ficheros canónicos y en el default de
  `pypi-publish-beta` del Justfile. **Sin publicar**: sin tag, Release ni PyPI.

## [0.1.0-beta.6] - 2026-11-30

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **A1 — ruta del vault visible y banner único.** `MenuView`/`HomeView` transportan la ruta
  resuelta; la franja inferior muestra `📂 <ruta>` y el header `sin instalar`. Se retiran el
  banner duplicado y el placeholder «directorio listo para instalar» (Fase B de 6.11).
- **A2 — navegación solo con flechas/Tab.** `k`/`j` salen de la leyenda, del menú, de
  `dialog_key` y de la documentación del puerto; siguen aceptándose como texto en los inputs.
- **B1 — preflight status-aware antes del primer write.** `network_preflight` usa `probe_asset`
  (HEAD con presupuesto de 8 s) sobre el sidecar de F3: un 404 produce salida **20** con
  `no existe el asset para esta versión: <url>`, sin entrar en F3 ni en rollback. Corrige la
  causa del fallo, no su disponibilidad: Install seguirá fallando hasta que exista el asset.
- **B2 — cierre del diálogo sin espera de tecla.** `Notice` responde `Cancel ⇒ Aborted`; el
  watcher resuelve el aviso también con SIGINT; el cuerpo multi-línea se pinta fila por fila
  con `Clear` previo y H11 ya no espera tecla en fallo/cancelación. Resolución del diálogo
  medida tras fallo: **300,7 ms**. «15 s» sigue siendo la mediana de rollback de beta.5, no un
  SLA.

### Changed (beta.6)

- Bump one-version `0.1.0-beta.5` → `0.1.0-beta.6` en los 11 ficheros canónicos y en el default
  de `pypi-publish-beta` del Justfile. Gate: `just rust-ci` verde (565 tests). **Sin publicar,
  sin tag, sin GitHub Release** (no se crea el Release que falta); `uv publish` y
  `just pypi-publish-beta` no se ejecutan. Verificado HTTP 404 para el `.tar.gz` y el `.sha256`
  de beta.5: no hay asset para esta versión, así que Install termina con mensaje explícito
  hasta que se publique el artefacto correspondiente. Sin ADR nuevo (ADR-016 sigue cubriendo
  la resiliencia; D1-D8 y la topología intactas).

## [0.1.0-beta.5] - 2026-11-27

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: timeout de gate tipado y causal.** El plazo pasa de 300 s a 900 s y el agotamiento
  produce `WizardError::Timeout` con código de salida **46** y el stderr real del gate, en lugar de
  aplanarse a `install phase failed (compensated)`; el panel y el log muestran el contexto.
- **Wizard: cancelación cooperativa de extremo a extremo.** Un único `CancelToken` se comparte en
  F3/F4/F5/F7 y en `spawn_refresh`; el watcher sigue dibujando «Cancelación registrada — aplicando
  compensación…» y `is_cancelled()` se consulta entre fases, de modo que Esc en F5/F7 compensate.
- **Wizard: SIGINT y muerte del grupo de procesos.** Ctrl+C llega como señal en modo raw y se
  enlaza al token compartido; en Unix, `process_group(0)` + `kill(-pid)` evita huérfanos `uv`.
  `signal-hook` y `libc` pasan a dependencias directas autorizadas, sin ADR nuevo.
- **Wizard: caché HF reanudable.** Bajo `.tepochcalli/models/.cache/` se conservan los parciales
  tras cancelar: sin `*.incomplete` huérfanos al terminar ni descarga empezada de cero.
- **Wizard: rollback paralelo y visible.** Reutiliza la primitiva de `desinstall`, registra
  `install: rollback elapsed_ms=<N>` y muestra «instalación revertida tras cancelar — inspecciona
  `<vault>`»; la detección y la semántica de compensación no cambian.
- **Wizard: causa real del gate vencido.** El stderr se drena después de `kill_group`+`wait()`, de
  modo que el panel muestra la causa y no el genérico `cause: : gate timeout…`.
- **Wizard: restos y abortos falsos al cancelar.** `.cache/` no cuenta como resto en `verify()`
  (resume+cancel ⇒ 41 sin `leftovers`) y un SIGINT durante el rollback ya no convierte un timeout
  46 en aborto 41: el motivo se captura antes.
- **Wizard: token HF fuera del panel y del log.** `redact()` cubre el patrón `hf_…` con mínimo 16
  caracteres para no borrar `hf_xet`; el token del gate deja de filtrarse.
- **Wizard: aviso de cancelación legible y operable.** El `Notice` dice «Enter = continuar» y lleva
  `.wrap(Wrap { trim: true })`, legible a 40 columnas; errores de compensación con clave propia y
  comentarios del frame corregidos.

### Changed (beta.5)

- Bump one-version `0.1.0-beta.4` → `0.1.0-beta.5` en los 11 ficheros canónicos (Cargo.toml y su
  lock, pyproject.toml y su uv.lock, installers, plantilla de issue, workflow de release,
  CONTRIBUTING, THIRD-PARTY y este CHANGELOG), sin tocar el banner ni el mensaje de versión del
  código. Sin tag, GitHub Release ni PyPI: **no hay publicación todavía**.

### Known limitations (beta.5)

- **Rollback: riesgo ACEPTADO por el dueño.** El borrado paralelo de 101.505 entradas midió
  **12.203 / 15.285 / 15.007 ms → mediana 15,0 s**, NO <5 s. Hay mensaje visible al terminar, pero
  no hay progreso por entrada y la compensación corre fuera de `work()`. Cifra publicada sin
  maquillar en spec, BACKLOG, WORKFLOW y `docs/diagnosis/fix05-regresiones-wizard-beta4.md`.
- Descarga de HuggingFace real **no demostrada**: la evidencia es una demo con dobles de
  `CommandRunner`; no se afirma porcentaje de bytes y el progreso con `%` queda para 6.11.
- Sin sondeo de socket: una conexión que no envía bytes aguanta hasta 60 s. El sidecar SHA de F3
  no honra el token de cancelación; en Windows el kill alcanza solo al hijo directo; el handler de
  SIGINT se registra únicamente en `install`.
- Fase B de UI/detección diferida a 6.11: banner, `k`/`j`, `📂` y el panel de Change Embedder
  siguen como estaban. Sin ADR nuevo: D1-D8, ADR-005/014/016/017 y D25 intactos.

## [0.1.0-beta.4] - 2026-11-25

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: un dueño de la pantalla en F6.** El watcher del TUI posee el frame y atiende la
  selección, la entrada y el panel; `Ui::select` conserva su firma, sin segundo `try_init()` y con
  cancelación compartida que compensa por el journal existente.
- **Wizard: TUI de tres zonas y ETA a la derecha.** Arriba banner/progreso/spinner y ETA en columna
  propia (`Layout::horizontal`), centro mensajes/opciones/confirmaciones/selección y abajo menú H5
  y contacto; wrap/elipsis y cota mínima para Cancelar a 80×24, 40×12, 30×8 y 20×6.
- **Wizard: banner con semántica.** «listo para instalar» sin instalación previa y versión instalada
  cuando existe `.tepochcalli/pyproject.toml`, reutilizando `READY_NOTICE`.
- **Wizard: Install elige embedder antes de F3.** La selección ocurre dentro de `run_stages`,
  antes de F3; el gate test-embed sigue detrás del venv (F5) y el título muestra el destino
  `<vault>/.tepochcalli/models/`.
- **Tests: ruta TTY cubierta.** PTY vía `script(1)` sin dependencias nuevas (5/5), con la ruta
  no-TTY blindada y aserciones posicionales del layout.

### Added (Phase 6.9 — métrica de comentarios)

- **Justfile: receta `comment-density`.** Mide la densidad de comentarios del codebase versionado
  sin compactar: 7,60 % global (banda 10–15 %, sin acción).

## [0.1.0-beta.3] - 2026-11-25

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: causas del `embed-check` ya no se aplanan.** El gate distingue repo no-embedding
  (`E_MODEL_INVALID`), fallo de red/descarga (`E_MODEL_DOWNLOAD_FAILED`) y carga/dispositivo
  (`E_MODEL_LOAD_FAILED`, también fallback de causa desconocida), con el `detail` real (≤300 chars).
  El consumer Rust mapea todo código desconocido o ausente a `ModelLoadFailed`, nunca a
  `ModelInvalid` (reservado al pre-filtro de tags de HuggingFace). La respuesta de éxito no cambia.
- **Wizard: fallo del gate en F6 visible.** El panel y el log muestran la causa real y el checklist
  de reentrada, manteniendo la degradación exit 0 con `provider = "none"` de ADR-016.
- **Wizard: desinstall acotado del venv.** El borrado en Unix es bottom-up y paralelo (N=8,
  std-only): no sigue symlinks, comprueba la cancelación por entrada y deja notas, PDFs y
  `.obsidian/` intactos; Windows conserva la primitiva estándar.
- **UX: barra de progreso real.** Avance monótono 0→100 por hito en install (7), swap (6),
  desinstall (`present.len()+1`) y update (1), en lugar de la barra indeterminada.
- **UX: spinner y cronómetro honestos.** Frames ASCII `|/-\` en fila propia alimentados por el
  watcher existente, `mm:ss` y `ETA —` cuando no hay estimación declarada (los MB de
  `presets.toml` nunca se convierten en segundos).
- **UX: progreso en los cuatro flujos.** `ProgressSpec`/`Progress`/`run_stages` se añaden de forma
  aditiva al puerto `Ui`; `run_cancellable` y sus call sites y fakes no cambian.

## [0.1.0-beta.2] - 2026-11-24

<!-- markdownlint-disable-next-line MD024 -->
### Fixed

- **Wizard: destino por defecto sin preguntar.** `resolve_vault_dir` usa el directorio corriente
  (`current_dir()`) cuando no hay `--vault` o llega en blanco; `--vault <dir>` sigue ganando.
- **Wizard: instalación en NTFS-3G.** El `uv` verificado se descarga, se comprueba por SHA-256, se
  hace ejecutable y se ejecuta desde el state dir del SO; `<vault>/.tepochcalli/bin/uv` es un
  symlink Unix (Windows conserva la copia `.exe`). El state root se crea o verifica privado
  (`0700`) y un directorio legacy `0755` de beta.1 se repara a `0700` —no se rechaza—; un symlink o
  un directorio no chmodeable falla de forma tipada. Corrige el `Permission denied (os error 13)`
  del montaje fuseblk/NTFS-3G ([ADR-017](docs/adr/adr-017-instalacion-filesystem-agnostica.md)).
- **Wizard: cancelación honesta por fase.** Al cancelar F3/F4/F5/F7, la pantalla de progreso de esa
  fase muestra «Cancelado — deshaciendo los cambios aplicados…» en lugar de un fallo genérico.
- **Wizard: diagnósticos de cwd y payload.** El reporte de fallo muestra el directorio corriente y
  el payload usado.

<!-- markdownlint-disable-next-line MD024 -->
### Changed

- **Restricciones de dependencias del payload** ([ADR-018](docs/adr/adr-018-refresco-pines-dependencias-payload.md)):
  `pillow>=13.0.0` (5 CVEs CRITICAL corregidos), `litellm>=1.110.4,<1.111` (por encima de
  `GHSA-92x9-889m-jgmw`), `filelock>=4.2.1` (resuelve `4.3.1`; 13 advisories corregidos),
  `soupsieve>=4.0.0` y `opentelemetry-api>=1.45.2` (un advisory cada uno). Verificado contra OSV
  el 2026-11-24.

<!-- markdownlint-disable-next-line MD024 -->
### Docs

- **README en inglés** con tarjetas de agentes y procedencia de los benchmarks.

## [0.1.0-beta.1] - 2026-11-23

<!-- markdownlint-disable-next-line MD024 -->
### Added

- **Phase 6.6 — resiliencia offline del wizard (ADR-016, 2026-11-20):** preflight de red antes del
  primer escrito (sin red ⇒ cancelación tipada con rollback, nunca instalación parcial),
  cancelación de la descarga del modelo desde el TUI y con Ctrl+C con purga de artefactos
  parciales, rollback de la instalación fallida o cancelada (backup + journal) y pantalla de
  descarga cancelable. Sin dependencias nuevas.

### Added (Phase 6.5 — flujo destino materializado, 2026-11-19)

- **FTR del dueño firmado:** [ADR-014](docs/adr/adr-014-distribucion-uvx-pypi.md) y
  [ADR-015](docs/adr/adr-015-dispositivo-inferencia-wizard.md) pasan de *Proposed* a
  **Accepted**; las enmiendas «2026-11-18 — flujo destino» de `spec-installer-wizard` y
  `spec-embeddings` también. Versión alineada a **`0.1.0`** (`Cargo.toml` + `Cargo.lock` detrás
  de la canónica `.tepochcalli/pyproject.toml`, TD-45) y Phase 6.5 desbloqueada y cerrada.
- **Canal `uvx` preparado y verificado — sin publicar:** rueda
  `tepochcalli-0.1.0-py3-none-manylinux_2_39_x86_64.whl` (**2 401 134 B**) ejecutada con
  `uvx --from <rueda local> tepochcalli --version` ⇒ `tepochcalli 0.1.0` (Linux, glibc 2.39).
  **Nada se publicó:** 0 workflow runs, 0 releases y `https://pypi.org/pypi/tepochcalli/json` ⇒
  HTTP 404; en `.github/workflows/` solo hay 2 líneas sobre publicación a un **registro de
  paquetes**, ambas comentarios de no-publicación (`wheels.yml:1` y `:4`); el `publish:` de
  `release.yml` sube assets a un GitHub Release (backend heredado, TD-51), no a PyPI.
- **TUI full-screen con menú H5** (`ratatui` 0.30 + `crossterm` 0.29, sustituye `dialoguer`):
  cabecera con versión del wizard, instalada y estado del embedder; 5 botones
  (Install/Update/Change Embedder/Desinstall/Exit) con bloqueo = botón deshabilitado + razón
  visible. Verificado en **TTY real** (`script -qec`, 80×24):
  `Tepochcalli 0.1.0 · instalada: — · embedder: sin configurar`.
- **`device` electivo (H9)** en wizard y re-entrada (`cpu`/`cuda`/`cuda:N`), escrito en
  `[embedding].device` y **preservado** por `config embedder`; la autoselección en runtime sigue
  rechazada. Guarda anti-exfiltración de `model` con test (`tests/unit/test_config.py:412`).
- **`update` (H7) y `desinstall` (H8)** con backup y advertencia. Medido: update **0,293 s**
  (2 ficheros + 2 `.bak`; `venv/` de 2,0 GB y `00-resources/` intactos) y **0,081 s** en la
  segunda pasada con 0 entradas modificadas; desinstall **1,44 s**, `AGENTS.md` y
  `00-resources/` intactos, backup `.tepochcalli-backup-<ts>/` con permisos `drwx------` y
  segundo uninstall no-op.
- **Gates de la fase:** `just quality` **707 tests Python** · suite Rust **386 tests** ·
  `just ci` **exit 0 en 45m49s** · `just md-lint` **0 issues**.
- **Salvedades declaradas (no medidas):** Change Embedder e2e (solo integración con fakes;
  exige descargar ~470 MB y reindexar), Windows/TTY ⇒ TD-52, `uvx` desde PyPI o VM limpia
  (imposible sin publicar) e install con el payload del checkout (TD-53: `--payload` arrastra
  el `venv/` gitignored de 2,1 GB, 19m10s).

### Added (flujo destino del wizard — documentación, 2026-11-18) (superseded 2026-11-19)

- **ADR-014 (Proposed)** — [canal de distribución `uvx` + PyPI](docs/adr/adr-014-distribucion-uvx-pypi.md):
  wheel vía maturin (`bindings = "bin"`), instalación `uvx tepochcalli` y refresco
  `uvx --refresh tepochcalli`. Sustituye el **canal** de ADR-013 y **declara** el retiro del
  backend de ADR-003 (`dist.toml` + `release.yml`) como decisión del dueño — la materialización
  del retiro queda como tarea futura. ADR-004 intacto. Versión canónica =
  `.tepochcalli/pyproject.toml` (0.1.0) frente a `Cargo.toml` (0.1.0-beta.1) → alineación
  one-version pendiente; deps maturin/PyPI pendientes de visto bueno del dueño.
- **ADR-015 (Proposed)** — [elección explícita de device en wizard y re-entrada](docs/adr/adr-015-dispositivo-inferencia-wizard.md):
  campo `device` en `Preset`, el wizard escribe `[embedding].device` (destino
  `cpu`/`cuda`/`cuda:N` — BACKLOG.md §2 / US-H9 —; los valores sin soporte fallan al cargar el modelo, no al
  configurar; `mps` queda como trigger futuro ADR-015 §8) y la re-entrada `config embedder`
  **preserva** el valor (drift futuro a corregir en `presets.rs`,
  `embedder_config.rs:42`, `swap.rs:422`). **Refina** ADR-007/008 sin sustituirlos; la
  autoselección en runtime sigue rechazada; GPU sin sonda = botón deshabilitado con razón.
- **Enmiendas a las specs**: `specs/spec-installer-wizard.md` y `specs/spec-embeddings.md`
  reciben la sección "Enmienda 2026-11-18 — flujo destino (Proposed)".
- **`docs/CODE_STYLE.md`**: excepción del dueño (2026-11-18) a la regla byte-a-byte — Update
  (H7) y Desinstall (H8) sobrescriben/remueven `opencode.json` y `AGENTS.md` del vault con
  **backup obligatorio + advertencia visible**; primera Install y re-entradas `config` siguen
  con merge conservador.
- **`docs/WORKFLOW.md`**: nueva **Phase 6.5 — Wizard flujo destino (H5-H11)**, no ejecutable
  (precondiciones: ADR-014/015 Accepted + deps aprobadas + one-version alineada +
  enmiendas Accepted); ola **D68** registrada en §8.

  *Documentación solo — cero implementación, cero ADR Accepted.* Contexto: 0 tags publicados y
  M6 abierto (`cargo binstall` nunca corrió en producción) ⇒ no hay usuarios que migrar.

### Changed (canal de instalación `cargo binstall`, 2026-11-13)

- **El canal recomendado de instalación del wizard pasa a `cargo binstall tepochcalli`**
  (decisión del dueño, 2026-11-13; [ADR-013](docs/adr/deprecated/adr-013-distribucion-cargo-binstall.md)),
  con `shell`/`powershell` conservados como **fallback sin toolchain**: el usuario objetivo no
  debe ejecutar un `.sh` como primer paso, y el dueño acepta `cargo` como dependencia del host.
  Reemplaza el **canal** de ADR-003 (que no se re-edita); cargo-dist sigue siendo el backend de
  release. La instalación son **dos pasos** (`cargo binstall` instala el binario y termina;
  `tepochcalli install --vault <ruta>` configura el vault) porque **binstall no reenvía flags**
  al binario — a diferencia de `bunx`. Requisito del host: `cargo` + `cargo-binstall`; assets
  solo para los 5 targets de `dist.toml`; el namespace `tepochcalli-v<ver>` exige
  `[package.metadata.binstall]` con `pkg-url`; orden de release tag → assets → `cargo publish`;
  `tepochcalli uninstall` no borra el binario; las versiones de crates.io no se borran (solo
  `cargo yank`). npm/homebrew/msi quedan fuera de v1 (activarlos exige token, no ADR nuevo).
  Propagado a `SPEC.md`, `specs/spec-installer-wizard.md` (§Enmienda canal), `docs/APPFLOW.md`
  §5, `docs/PRD.md` F6 y `docs/ARCHITECTURE.md`. Evidencia `declarado`: `cargo binstall` nunca
  se ejecutó contra un release (M6 abierto). Sin cambio de código.

### Changed (soporte de Windows en v1, 2026-11-13)

- **Windows está soportado con verificación pendiente** (decisión firmada por el dueño el
  2026-11-13, etiqueta `declarado`). En el repo existen el target `x86_64-pc-windows-msvc`
  (`dist.toml` y `release.yml`), el `install.ps1`, el layout `Scripts/` con
  `venv/Scripts/python.exe` (D20) y las ramas `cfg!(windows)` del wizard; **nada de ese camino se
  ejecutó nunca en Windows**: ni el instalador, ni el smoke path-5, ni la matriz CI (ubuntu+macos;
  `release.yml` jamás ha corrido — M6). Consecuencia para el usuario: puede instalar en Windows
  por ese camino, pero nadie ha verificado que funcione; si falla, no hay soporte comprometido.
  La coletilla «verificación pendiente» cae con un smoke path-5 (`--non-interactive --skip-model`)
  en un runner `windows-latest` sobre una release real, el layout `Scripts/` verificado, la
  evidencia archivada y una fila de Windows en la matriz CI. Propagado a `docs/TRD.md` §2,
  `specs/spec-installer-wizard.md` (§Enmienda D-b y Testing Strategy), `docs/APPFLOW.md` §5 y
  `docs/TECH_DEBT.md` §D-b (deuda cerrada y firmada). Sin cambio de código.

### Fixed (2026-11-13)

- **La carpeta de entrada del usuario pasa a `00-resources/` (minúsculas) en las tres capas** — el
  wizard creaba `00-Resources/` (y anunciaba «Escribe tus notas en `00-Resources/`») mientras el
  payload declaraba `INDEXER_DIR="00-resources"` y el flow usaba
  `citation.RESOURCES_DIR = "00-Resources"`: en un FS sensible a mayúsculas el vault quedaba con
  **dos** carpetas y el material que el usuario escribía en la carpeta anunciada **no se indexaba**
  (hermano de TD-8, `01-Tasks/` → `01-tasks/`). Se alinea el literal en `citation.py`,
  `installer.rs` y el payload, se renombran los directorios reales (fixtures) y se añade el gate
  cross-capa `tests/unit/test_resources_dir_canonical.py`, que cae si una sola capa se separa.
  Enmienda: `specs/spec-vault-structure.md` §Enmienda 2026-11-13. Sin cambio de contrato.

### Added (guardrails de esquema OpenCode V2, 2026-11-09)

- **Tests de forma, no de contenido** — `tests/unit/test_frontmatter_schema.py` (170 agentes vs
  `Config.AgentEncoded`, 9 comandos vs `CommandEncoded` sin `template`, 40 skills con `name` +
  `description` no vacíos) y `tests/unit/test_opencode_config_schema.py` (`opencode.json` vs el
  esquema oficial vendorizado en `tests/fixtures/opencode-config.schema.json`). 11 controles
  negativos prueban que el portero rechaza instancias mutadas; fuentes: docs oficiales de agents,
  commands y skills de OpenCode V2 + `https://opencode.ai/config.json` (descargado 2026-11-09).

### Removed (2026-11-09, decisión del dueño)

- **Tests de contenido sobre `obsidian-workspace/.opencode/`** —
  `tests/unit/test_payload_contract.py` (hash de las 40 skills, presupuestos de líneas, idioma,
  citas) y `tests/unit/test_opencode_skill_catalogue.py` (cuerpo de la skill `tepochcalli-mcp` vs
  el servidor). El alcance de tests sobre el payload queda en **frontmatters + esquema de
  `opencode.json`**; la puerta 42/42 de `test_payload_permissions.py` (permisos = frontmatter de
  agentes) se conserva.

### Fixed (2026-11-10)

- **Loopback real de F8 en el gate (`int_phase_f8_mcp_merge`)** — el probe colgaba >120 s en
  I/O FUSE (el venv de 2.1 GB vive en `fuseblk`/NTFS-3g; el hijo pasaba bloqueado en
  `fuse_chan_send`/`folio_wait_bit_common` con 7 s de CPU en 40 s de vida) y `PROBE_TIMEOUT` lo
  mataba: 2 corridas de `just ci` en rojo. Fix en el test (no en el producto): warm-up de la
  importación con el mismo hijo/cwd/env antes de cronometrar. RED documentado; `just ci` verde.

### Added (Phase 5 — payload materializado, 2026-11-09)

- **Payload materializado** — 15 artefactos de texto en `obsidian-workspace/`: **5 agentes**
  (`kukulkan`, `nezahualcoyotl`, `pochteca`, `chilam`, `tlacuilo`; cuerpos de 55/53/57/57/55 líneas,
  ≤60), **9 comandos** (24-30 líneas, ≤35, byte-idénticos a `spec-payload-commands.md`) y el
  **`AGENTS.md` del vault** (7 secciones, 74 líneas) con la regla MCP-first, la de cita y la de
  no-contaminación de bandejas.
- **Permisos por agente en forma de bloque** (16/18/17/18/27 reglas) con 30 denies de secretos
  (5 agentes × 6 rutas), 5 `subagent * deny` y 0 reglas muertas; 0 campos legacy, 0 `model` repetido.
- **40 skills congeladas** (D-P5-1): 40 dirs / 687 ficheros, hash del árbol
  `169fe2c9…17fc398` **idéntico al baseline T0** — 0 altas, 0 bajas, 0 ediciones; contrato estático
  nombre a nombre con hash.
- **Scaffold canónico:** las 6 bandejas (`01-tasks/` con `research/`, `02-drafts/`, `03-citations/`,
  `04-review/`, `05-outputs/`, `00-Resources/`) con `.gitkeep`, y **`.gitignore` del vault** con las
  5 rutas de `spec-vault-structure`.
- **Gate estático del payload (`tests/unit/test_payload_permissions.py` +
  `test_payload_contract.py`):** 42/42 probes del intérprete last-match-wins, 0 nombres de skill
  inexistentes y presupuestos de líneas assertados.

### Changed (Phase 5 — payload materializado)

- **`opencode.json` del payload sin el array global de 313 reglas `permissions`** (D-P5-4): la
  política efectiva de cada agente es su bloque. `instructions` pasa a 4 rutas **vault-relative**
  resolubles; `default_agent: kukulkan`; `mcp.servers` y `references` intactos.
- **`01-Tasks/` renombrada a `01-tasks/`** (TD-8: renombrar, nunca crear) y sus 3 ficheros de 0
  bytes eliminados.
- **El fixture del merge conservador se sustituye por un merge sintético** (D-P5-9): el test ya no
  compara el payload consigo mismo; fabrica servers de usuario y demuestra que el merge los preserva.
- **La enmienda fechada D-P5-2** sustituye las 8 skills inexistentes que citaban `/transform` y
  Tlacuilo por las reales del inventario de 40; `.opencode/skills/` queda intacto.

### Fixed (Phase 5 — payload materializado)

- **La segunda instalación fallaba en F5**: `uv venv` sobre un venv ya existente devolvía error y la
  compensación borraba el venv (dejando el vault sin runtime). Ahora F5 usa `uv venv --clear` sobre
  el venv derivado; test RED→GREEN en `int_install_f4_f5.rs`, y el e2e de dos instalaciones deja el
  digest del árbol idéntico (`ffa4db0e…eac0151`, 875 ficheros) con 0 duplicados y 0 `.bak`.

### Not verified (Phase 5 — payload materializado)

- **Corrida D9 (methodology e2e de los 9 comandos)**: **diferida al QA de cierre de proyecto**
  (D-P5-10). Se entrega el runbook `tests/phase5-methodology-runbook.md`; la deuda queda como TD-31
  y el gate Phase 5→6 se firma con esa salvedad, **no** como verde.
- GitHub Actions **nunca ha corrido** (M6); Windows/PowerShell, release/cargo-dist y la suite `slow`
  tampoco se ejecutaron.

### Added (Phase 4 — blueprint del payload, 2026-11-04)

- **Cinco specs del payload** (<500 líneas cada una): `spec-payload-vault` (spec padre: reglas de
  formato OpenCode V2, blueprint del `AGENTS.md` del vault, testing ejecutable y decisiones D-P4-*),
  `spec-payload-skills`, `spec-payload-permissions`, `spec-payload-agents` y
  `spec-payload-commands`. Las cinco quedan en **Proposed**: el gate BLUEPRINT APPROVED es del
  usuario y todavía no ha ocurrido (Phase 5 no arranca).
- **Inventario real verificado** contra `obsidian-workspace/.opencode/`: **209 skills · 170 agentes
  · 9 comandos**; matriz de **17 filas** que cubre el 100 % del recuento, sin skills ni
  subagentes inventados. Base estricta resultante: **60 skills** — el objetivo <60 falla por 1; no se corta: el dueño revisará cada skill manualmente.
- **5 bloques `permissions` re-verificados contra la documentación OpenCode V2 v2.1.2** y reescritos
  en **forma de bloque** (no array suelto), con la nota de fusión de **D-P4-2**: las reglas globales
  se concatenan **antes** de las del agente y no se sustituyen, así que el array global de **313
  reglas** se elimina en Phase 5 en lugar de convivir con los bloques.
- **5 system prompts de agente (56/54/58/58/56 líneas) y 9 cuerpos de comando (24-30 líneas)
  congelados en inglés** (D-P4-6), con el contrato de referencia en español conservado en la
  spec; el blueprint del **`AGENTS.md` del vault** (67 líneas, inglés) fija la regla MCP-first, la de
  cita y la de no-contaminación de bandejas.
- **Decisiones registradas:** D-P4-6 (artefactos del payload en inglés; prosa del repo en español);
  **D-P4-7 revocada** (las muestras del instalador se quedan como están, en español); **D-P4-11**
  (los permisos se extraen a una 5.ª spec para respetar <500 líneas); **D-P4-10 retirada** (sin
  corte de skills: el dueño revisará manualmente cada una).
- **Hallazgos honestos** (registrados, no ejecutados): `doom_loop` y `lsp` **no** son acciones core
  de V2 — `doom_loop` queda reservada sin uso y `lsp` se conserva como acción de casa ampliable por
  plugin; las familias que anticipaba la fila 15 de la matriz **no existían** en el inventario y el
  barrido las sustituyó por un recuento real (**109 out-of-domain medidos**); `gen_ejemplo_pdf.py`
  **no existe** en el repo aunque un comentario del instalador lo cite; y las muestras del payload
  son **artefactos de instalación** (las crea el wizard), no ficheros versionados en el blueprint;
  por decisión del dueño (2026-11-04) conservan su nombre y su contenido en español.

### Added (config por entorno, 2026-11-03)

- **`INDEXER_DIR`** (`opencode.json` → `mcp.servers.tepochcalli-rag.environment`): conjunto de
  raíces que indexa `index_refresh()` (la tool no acepta argumentos). Multi-valor separado
  por **comas** (`"00-Resources,03-Citations"`), `strip` y vacíos descartados; rutas relativas al
  vault (una absoluta solo si cae dentro), dedup de solapadas y raíz-fichero. Fallback
  `00-Resources` si está ausente o vacía. Reemplaza el default, no lo suma (ADR-010 §4.1,
  enmendado).
- **`TEPOCHCALLI_TOP_K`**: default de `top_k` en `search` (5), sobreescribible por llamada; rango
  útil 1–8 y un valor no entero o fuera de `[1,20]` cae a 5. Se lee al arrancar el MCP.
- **Diagnóstico de configuración en `rag_status`**: el bloque `config` gana `problems` (raíz de
  `INDEXER_DIR` inexistente o fuera del vault, `TEPOCHCALLI_ROOT` mal, `TEPOCHCALLI_TOP_K`
  inválido) y `unknown_env` (nombres que parecen nuestros y no lo son: `INDEXER_DRI`,
  `TEPOCHALLI_ROOT`…). `config.valid` pasa a `false` cuando hay problemas, así que un error de
  configuración se ve en la **primera** llamada, sin indexar. No añade códigos `E_*` ni degrada
  `health`.

### Changed (config por entorno)

- **`index_refresh` ya no acepta `directories`**: el conjunto de raíces es exclusivamente
  `INDEXER_DIR` y el MCP no puede añadir ni quitar raíces. Una pasada declara el estado completo
  del índice, así que un subconjunto purgaría las filas de las demás raíces; el delta memoizado
  hace que re-escanear el conjunto completo cueste solo lo que cambió. Un agente que pase el
  argumento no cambia nada: el SDK valida por firma y descarta las claves desconocidas, así que la
  tool indexa el conjunto configurado (sin error — fijado por test; ADR-010 §4.1, rev. 2 — ADR
  editado en sitio por orden del dueño).
- La sección **`[search]` de `tepochcalli.toml` queda jubilada**: `top_k` se declara en
  `environment`. Un toml viejo que la traiga solo recibe el aviso de sección desconocida — el
  loader no lanza y el valor se ignora. El server relee el toml en cada llamada (sin caché), así
  que un swap de modelo no exige reiniciar el MCP.

### Fixed (config por entorno)

- **`TEPOCHCALLI_TOP_K` fuera de `[1,20]` ya no rompe `search`**: antes un valor como `21` hacía el
  `default` del schema igual a 21, `effective_top_k` lanzaba `ValueError` y **toda** `search` sin
  argumento devolvía `VALIDATION_ERROR`, mientras `problems` no lo señalaba (solo chequeaba >0).
  Ahora cae a 5 igual que el resto de envs inválidas y aparece en `config.problems` (spec §tabla).
- **`add_source` rechaza** con `VALIDATION_ERROR` si `00-Resources` no está declarada** en
  `INDEXER_DIR` (`details: {requested, allowed, hint}`), **antes de escribir**: antes la añadía a
  la unión del refresh de esa llamada, y con el conjunto fijado en la variable eso solo podía
  hacerse modificando raíces. Escribir un fichero que el índice no va a ver era una promesa falsa.
- **F8 del wizard borraba `environment` del usuario al reinstalar**: ahora conserva las claves que
  no gestiona e impone solo `TEPOCHCALLI_ROOT`, así que las ediciones de `INDEXER_DIR` y
  `TEPOCHCALLI_TOP_K` sobreviven a una reinstalación.

### Changed (estados, 2026-11-03)

- **ADR-009/010/011 pasan a *Accepted*** (FTR 2026-11-03): las cuatro specs enmendadas
  (`spec-mcp-server`, `spec-markitdown`, `spec-rag-engine`, `spec-vault-structure`) quedan
  definitivas — la última promovida a *Approved* — y Phase 4 (blueprint) queda desbloqueada.

### Added (Phase 3.5, 2026-11-03)

- **Tres tools del conversor en `tepochcalli-rag`** — `convert_document`, `convert_base64` y
  `list_formats` —: markitdown **en proceso**, escritura atómica dentro del vault y respuesta
  **summary-only** (5 claves: `written_to`, `source_uri`, `bytes`, `chars`, `preview` ≤500
  chars). El cuerpo convertido nunca viaja al LLM (ADR-009). El server pasa de **4 a 7 tools**.
- **Índice multi-raíz**: `index_refresh()` indexa el conjunto de raíces que declara `INDEXER_DIR`,
  recursivo a cualquier profundidad; una raíz puede ser un fichero suelto; las solapadas se
  deduplican; `source_path` es **relativo al vault** y `rag_status` publica
  `last_refresh_roots`/`available_roots` (ADR-010).
- **RAG de documentos nativo**: `.pdf/.docx/.pptx/.xlsx/.xls` se indexan en su forma original
  (markitdown), con `doc_kind` propio y `offsets_ref="extract"` — sin convertirlos antes a `.md`
  (D49/D51). El PDF pierde `heading` y se declara (D54).
- **Skill `tepochcalli-mcp`** en el payload (`.opencode/skills/tepochcalli-mcp/SKILL.md`):
  catálogo único de decisión de las 7 tools, defaults, errores y fallback `anydoc`.
- Contract tests e2e de las 7 tools, negativos de la frontera B′ y e2e bulk de 1 000 páginas
  (test `slow`).

### Changed (Phase 3.5)

- **Dieta de dependencias (ADR-011):** `markitdown[docx,pptx,xlsx,xls,pdf]==0.1.9` en proceso y
  `cocoindex[lancedb,sentence-transformers,litellm]`; `litellm` deja de ser dependencia directa
  (pin por `[tool.uv] constraint-dependencies`). Venv medido: **1,921 GiB** y **135 paquetes**
  (antes 184); lock **193 → 140** entradas.
- **Extracción de documentos con markitdown** en el motor (antes Docling): Δ de texto p95
  **4 299 ms** (n=20, nearest-rank; Phase 1: 5 385/5 466/5 952 ms), RSS `VmHWM` **1 486 MiB**
  (texto) / **1 601 MiB** (documentos) frente a 2 048–2 189 MiB con Docling.
- Una sola implementación de embedder (write y read sobre el mismo path del snapshot) y
  `@coco.fn` en los helpers para que editar el parser invalide el memo (D58/D59).
- Frontera **B′** documentada en `docs/SECURITY.md`: entrada **y** salida dentro del vault,
  validación de raíces (existencia y tipo) y symlinks acotados al vault.

### Removed (Phase 3.5)

- `mcp.servers.markitdown` del payload: el server standalone ya no existe; la conversión es una
  librería en proceso de `tepochcalli-rag`.
- `docling`, `torchvision` y `markitdown-mcp` del venv (ADR-011).

### Fixed (Phase 3.5)

- Reintentos con backoff en el embedder remoto: llegan con `LiteLLMEmbedder` (**TD-16
  cerrada**), conservando `E_API_AUTH` y el scrub de la clave.
- Write y read resuelven **el mismo path pineado** del snapshot (bug de espacio vectorial
  desalineado: el índice se construía con «main» y la query con un SHA). `require_local_model`
  sigue comprobando solo que el directorio no esté vacío — deuda TD-29.
- `spec-rag-engine` §Target corregida: `offsets_ref` **no** es columna persistida; se deriva de
  `doc_kind` al leer.

**No verificado en esta fase:** GitHub Actions nunca ha corrido (M6); los 3 tests `slow`
(incluye el bulk) van aparte; el coste de un PDF de 30 páginas con markitdown **no se midió**;
Windows sigue sin probar. Detalle en `docs/WORKFLOW.md` §Phase 3.5.

### Added (Phase 3, 2026-10-28)

- **Wizard de instalación `tepochcalli`**: crate Rust
  (`crates/tepochcalli/`) con las 8 fases atómicas F1-F8 — prereqs, directorio del
  vault, extracción del payload con merge sin sobreescribir (+ `.install-intent`,
  `00-Resources/` con 2 placeholders), bootstrap de `uv` verificado por SHA-256,
  `uv venv` + `uv sync --frozen`, menú "Embedding provider" (5 salidas, default
  `paraphrase-multilingual-MiniLM-L12-v2` preseleccionado, badges con etiqueta
  `medido`/`estimado`/`declarado`, gate test-embed con RSS pico medido por
  `python -m tepochcalli_flow`), indexación inicial y merge conservador de
  `mcp.servers` (con `.bak`, comando portable por SO, sin registrar `markitdown`).
- Post-instalación: `--resume` (artefactos + marker `.install-state`), `--offline`
  (`E_OFFLINE_NO_CACHE`, exit 21), idempotencia install×2, UX de fallo con panel +
  log fuera del vault, swap atómico `tepochcalli config embedder` (`--confirm`
  obligatorio, índice viejo servible, auto-GC con `--keep-previous`), `tepochcalli
  reindex --confirm` (cierra TD-3) y `tepochcalli uninstall` (solo `.tepochcalli/`).
- Distribución: `dist.toml` (5 targets, installers shell+powershell), workflows
  de release y matriz CI (ubuntu+macos; Windows fuera de la matriz — deuda M6/D-b),
  installers de referencia en `crates/tepochcalli/installers/`, regla one-version
  (el binario instala siempre el payload de su propia versión, verificado por SHA-256).
  **No verificado**: ningún workflow ha corrido, no hay release publicada, Windows
  sin probar (ver FTR Phase 3→4 en `docs/WORKFLOW.md` §4).

### Changed (Phase 3)

- Nuevas recipes en el `Justfile`: `rust-fmt`, `rust-lint`, `rust-test`, `rust-ci`,
  `wizard-smoke` — nada de `cargo` crudo (CODE_STYLE).

### Fixed (Phase 3)

- **R6 cerrada** (T9): `pyproject.toml` del payload declara `tepochcalli_mcp.tools` —
  un wheel construido ya no perdería el subpaquete; verificado con
  `import tepochcalli_mcp.tools.search` en el venv del vault.

### Added (Phase 2, 2026-10-27)

- **Servidor MCP `tepochcalli-rag`**: paquete `tepochcalli_mcp`
  (stdio local) con las 4 tools del contrato congelado — `search`, `index_refresh`,
  `add_source`, `rag_status` — registrado en `opencode.json` del payload e invocado con
  `python -m tepochcalli_mcp` (D17).
- Dialecto de errores `E_*` (5 códigos con precedencia fija) y proveedor de embeddings
  `none | litellm` además de `local` (D15), con fábrica única de embedders.
- `add_source`: conversión con markitdown **en proceso**, escritura atómica dentro de
  `00-Resources/` y reindex en una llamada; **rechazo de `file:` fuera del vault** (D16) —
  ver docs/SECURITY.md.
- Contract tests D7.3 (`tests/e2e/test_mcp_contract.py`), e2e «pregunta → tool-call →
  JSON citado» con fixture golden grabada (`tests/fixtures/golden_vault/`) y bench
  `tests/benchmarks/bench_search.py` (p95 = 52 ms medido, n=20 nearest-rank, cota <500 ms).
- `markitdown-mcp` como segundo server local del payload: `markitdown[all]`, **+142 MB y
  49 paquetes** medidos (D18, coste registrado en TD-12).

### Changed (Phase 2)

- Superficie tipada de mypy estricto: `flow/` → **`flow/` + `mcp/`**
  (`files = ["flow", "mcp"]`).
- Docs de fase cerrados con métricas **medidas**: `docs/WORKFLOW.md` (Phase 2 + §8 D15-D18),
  `docs/ARCHITECTURE.md` (inventario y diagrama de la capa MCP), `docs/TECH_DEBT.md`
  (TD-1 pagada, TD-3 pagada, TD-12 nueva y deuda de Phase 2), `docs/CODE_STYLE.md`,
  `docs/SECURITY.md` (límite `file:` + clave de API).

### Fixed (Phase 2)

- **PDFs que nunca se indexaban en producción** (bug de Phase 1, F-T7-2): `app.index_file`
  leía el PDF como UTF-8 y absorbía el `UnicodeDecodeError` en `skipped` con `rc=0` —
  ahora delega la lectura en `extract_text` (Docling), con guardia TOCTOU preservada y
  offsets F1 byte-idénticos para md/txt.

### Changed (versión y README del beta, 2026-11-23)

- **Versión del árbol a `0.1.0-beta.1`** en `crates/tepochcalli/Cargo.toml` + `Cargo.lock`,
  `.tepochcalli/pyproject.toml` del payload y `__version__` del MCP; `uv.lock` normalizado por uv
  a `0.1.0b1`. `just rust-wheel-verify` verde ⇒ `uvx OK: tepochcalli 0.1.0-beta.1`.
- **`README.md`:** nueva sección «Instalación (beta 0.1.0-beta.1)» con el canal real (desde el
  código fuente) y el estado del canal `uvx`.

### Fixed (segunda revisión de Phase 6.5/6.6, 2026-11-23)

- **Rollback completo y medido** sobre todo lo que escribe el instalador (`.opencode/`,
  `10-templates/`, `AGENTS.md`, `.gitignore`, `opencode.json`), con journal antes del `fs::copy` y
  `compensate_phase3` que poda directorios vacíos.
- **Guardas de estado:** `run_menu` con `try_init` (sin panic fuera de TTY), frontera
  `application→adapters` cerrada moviendo `rollback_overwrite` al puerto, `config embedder` sin
  `--confirm` ⇒ exit 2 y `update` exige un workspace instalado.
- **Seguridad de ficheros:** symlinks rechazados en `.bak`, raíz del vault y miembros del tar;
  `ENOSPC` mapeado a `DiskFull` (exit 30).

<!-- markdownlint-disable-next-line MD024 -->
### Security

- **`zip` 2.6.1 → 9.8.2** por `CVE-2026-115905` (CVSS4 crítico, corregido en 9.0.5) y 8 advisories
  más (verificado contra OSV el 2026-11-23). El único uso es `extract_zip`, con
  `validate_member` y extracción en dos fases.

### Known limitations

- **Sin rueda en PyPI ni binarios en el release:** `uvx tepochcalli` (canal objetivo de ADR-014)
  todavía no funciona; la instalación es **desde el código fuente** y el `install.sh` del repo
  solo sirve cuando existan assets de binario.
- **6 plugins npm del payload en `@latest`:** riesgo de supply-chain aceptado por el dueño.
- **Windows y TTY real:** declarados, no medidos.
- **C3 y C6:** benchmarks manuales, fuera del gate.

---

### Contributing to the CHANGELOG

When contributing to this project:

1. **Add entries** to the `[Unreleased]` section
2. **Follow semantic versioning** for breaking changes
3. **Use appropriate categories** (Added, Changed, Deprecated, Removed, Fixed, Security)
4. **Include dates** in `YYYY-MM-DD` format
5. **Provide clear descriptions** explaining the impact of changes
6. **Group by phase** (Define, Plan, Build, Verify, Review, Ship)
7. **Reference related issues** or pull requests when applicable

### Why This CHANGELOG Matters

This CHANGELOG serves as living documentation that:

- **Tracks the evolution** of the AI-assisted development template
- **Communicates changes** to users and contributors
- **Provides update guidance** for future releases
- **Documents architectural decisions** and their rationale
- **Enables automated release processes** with structured change tracking
