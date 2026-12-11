# Technical Debt Register — Tepochcalli v1

**Date:** 2026-10-21 | **Author:** Arquitecto (entrevista /spec) | **Status:** Active.

Deuda conocida y aceptada al diseñar el sistema. Cada entrada: descripción, por qué existe, coste si se ignora, y acción/oráculo para pagarla.

> Estado a 2026-12-03: **28 completadas** y **53 pendientes** (recuento medido sobre las tablas de
> este fichero; el lote wizard CLI dio las altas TD-74–77: caché HF, GAP de permisos del vault,
> carga `custom_code`, rueda en Windows). La tabla de pendientes está ordenada de mayor a menor
> complejidad (L → M → S); se considera pendiente toda deuda marcada «Acotada» o parcialmente
> pagada. **Actualizado 2026-12-07:** altas TD-83–85 (ola «etapas por operación»,
> [ADR-023](adr/adr-023-instalacion-por-etapas.md)/[ADR-024](adr/adr-024-update-backup-merge.md)
> Accepted 2026-12-07) ⇒ **56 pendientes**; el recuento del 2026-12-03 queda como histórico. **Actualizado 2026-12-08:** cierres TD-82/TD-83 + parte-S3 de TD-85 (TD-85 sigue pendiente por `embedder_gc.rs`/S5) ⇒ **54 pendientes**, 30 completadas. **Actualizado 2026-12-08 (cierre Phase 6.13):** cierre total de TD-85 (S5 retira `swap.rs`/`embedder_gc.rs`) ⇒ **53 pendientes**, 31 completadas; TD-82/TD-83/TD-84 verificadas cerradas, sin reapertura. **Actualizado 2026-12-09 (deriva documental review 6.13):** se eliminan las filas TD-82/TD-83 de la tabla de pendientes (ya figuran cerradas arriba) y se dan de alta TD-86…TD-90 (riesgos residuales aceptados); **re-cuento medido de las tablas (2026-12-09, filas `| TD-` por sección): 58 pendientes y 33 completadas** — 32 deudas únicas cerradas, porque `TD-85-parte-S3` es sub-fila de `TD-85`. **Actualizado 2026-12-09 (cierre de TD-7):** la spec de skills se enmienda a **40** ⇒ **57 pendientes y 34 completadas** (33 deudas únicas cerradas). **Actualizado 2026-12-10 (alta TD-91):** `logs-prune` sin test automatizado ⇒ **58 pendientes y 34 completadas**. **Actualizado 2026-12-10 (alta TD-92):** variante `cu130` sin smoke de extremo a extremo en GPU real ⇒ **59 pendientes y 34 completadas**. **Actualizado 2026-12-10 (alta TD-93):** `embedder_presence` cuenta el junk de `HF_HOME` como `LocalModel` ⇒ **60 pendientes y 34 completadas** (filas `| TD-` por sección: 60/34).

## Deuda técnica completada

| ID | Deuda | Cierre (fecha y evidencia) |
| --- | --- | --- |
| TD-1 | Glue flow+MCP propio con tests de contrato y golden vault | 2026-10-27 Phase 2: «Pagada»; 404 tests, capa fina vía `ChunkReader` |
| TD-2 | Coste PDFs/docx fuera del Δ de 30 s | 2026-11-12 T2: CERRADA A+B; 335 pág = 50,6 s; progreso en `stderr` |
| TD-3 | Cambio de modelo exige re-index; detección y comando | 2026-10-28 T17: cerrada; `reindex --confirm` real, 16 tests e2e |
| TD-8 | Alias de carpetas `00-Resources`/`01-Tasks` vs canónico | 2026-11-13: extendida y resuelta; case exacto en flow/payload/wizard |
| TD-13 | Cita no re-verificada contra el archivo vivo | 2026-11-13 T7: CERRADA; `--spot-check` 6/6, exit 1 al editar |
| TD-15 | Sin eval de relevancia de recuperación | 2026-11-12 T3: CERRADA; recall@5 = 1.00 (10/10), 20 notas |
| TD-16 | Read path sin reintentos ante fallo LiteLLM | 2026-11-03 T6: CERRADA; `LiteLLMEmbedder` con backoff (D56) |
| TD-18 | Lectores config/JSON duplicados en el wizard | 2026-10-29: PAGADO; set único en `text.rs`, +692/−836 |
| TD-26 | D42: raíces del índice viajaban por llamada | 2026-11-03: Cerrada; `INDEXER_DIR` persistente, `index_refresh()` sin args |
| TD-27 | D54: PDF sin jerarquía de headings | 2026-11-13 T10: CERRADA; reafirmada, 0/6 303 citas con heading |
| TD-28 | `embedder_menu.rs` en 894 líneas | 2026-11-13 T11-a: CERRADA; 298 + 4 módulos planos, 178 literales |
| TD-29 | `require_local_model` solo veía directorio no vacío | 2026-11-13 T11-b: CERRADA; `snapshot_defect`, 4 tests |
| TD-30 | Fixture de merge rebasado (compara payload consigo mismo) | 2026-11-09: CERRADA; merge sintético D-P5-9, idempotencia 875 ficheros |
| TD-33 | Formato revisado del payload (ADR-012) sin documentar | 2026-11-11: pagada en la ola; ADR-012 + 4 specs + SPEC.md |
| TD-45 | Divergencia de versión one-version Cargo vs pyproject | 2026-11-19 T1: CERRADA; ambos a `0.1.0` canónica |
| TD-46 | ADR-014/015 Proposed y deps sin aprobar | 2026-11-19 T0/T1: CERRADA; Accepted + maturin/ratatui/crossterm |
| TD-47 | Drift de `device`: presets sin campo y swap lo pisa | 2026-11-19 T4: CERRADA; `Preset.device`, preservado, 386 tests |
| TD-48 | `update`/`desinstall` inexistentes o con alcance reducido | 2026-11-19 T5: CERRADA; backup `.bak`, 0,293 s / 1,44 s |
| TD-49 | TUI full-screen con botones (ratatui+crossterm) | 2026-11-19 T8: CERRADA; verificado en TTY real 80×24 |
| TD-50 | Guarda anti-exfiltración del loader sin test | 2026-11-19 T6: CERRADA; `test_config.py:412`, 707 tests |
| TD-51 | Retiro materializado de cargo-dist no ejecutado | 2026-11-23 Phase 6.7: CERRADA; `dist.toml` borrado, `release.yml` 1 job |
| TD-54 | `e2e_swap.rs` en 1068 líneas | 2026-11-23 `c2bad3c`: CERRADA; 4 ficheros, 24 tests idénticos |
| TD-59 | Directorios vacíos tras el rollback | 2026-11-23 `8e7ba72`: CERRADA; `compensate_phase3` poda ancestros |
| TD-68 | ENOSPC mapeado como `PermissionDenied` | 2026-11-23 `8b329c3`: CERRADA; `StorageFull`→`DiskFull` (30) |
| R6 | `pyproject.toml` omite el subpaquete `tepochcalli_mcp.tools` | 2026-10-28 T9: cerrada; import verificado en F5, re-check en T20 |
| D-b | Windows fuera de matriz y sin probar | 2026-11-13: CERRADA firmada como «declarado»; verificación en TD-52/55 |
| M6 | Release nunca ejecutada (CI y release con assets) | 2026-11-24 CI run `45316624910`; tags beta.1/beta.2 con tar+sha256; wheels PyPI 0.1.0b1/b2 |
| `opencode_payload_before_t9.json` | Fixture pre-T9 que envejece con el payload | 2026-11-09 (TD-30): sustituido por `opencode_payload_synthetic.json` (verificado) |
| TD-63 | `split_once('\0')` sin ejercitador tras acotación | 2026-12-03 (`c5744f2`): CERRADA; `swap::unpack_external` es el único lector del par `model\0api_key` |
| TD-67 | `payload.rs` 759 líneas; walker duplicado ~25-30 líneas | 2026-12-03 (`fbc77df`): CERRADA; `walk_tree` + `EntryPolicy` con las tres guardas en un solo sitio; 606 líneas |
| TD-74 | La afirmación «caché HF reanudable» es falsa en `huggingface_hub` 1.33.0 | 2026-12-03 (`ffd2fb7`): CERRADA; `model_store.py:16` y `embedder_gate.rs:303` niegan la reanudación entre procesos |
| TD-81 | `EmbedderChoice::PresetDefault` nombraba «default» lo que era la primera fila del catálogo, contra ADR-020 | 2026-12-03 (`88a1e74`): CERRADA sin rename; el catálogo y la variante se retiran y V-10 pasa a elegir modo de ejecución (Enmienda 2026-12-03 de ADR-020) |
| TD-84 | Payload MODEL_DIR canónico (ADR-023 §4.3, ADR-024 §4.1): plural en ambos `opencode.json`, deny `edit` sobre staging (global 324) y 2 líneas P5 en el template `.gitignore` | 2026-12-08 (S1 Phase 6.13): CERRADA; `config.py` (`MODEL_DIR_ENV` + `resolve_models_dir` + `ModelDirError`), `diagnostics.py` (`KNOWN_ENV` + `model_dir_problems`), `rag_status` relativo con `ValueError`→`VALIDATION_ERROR`; `payload_permissions` 143 + `model_dir` 17 + `opencode_payload_registration` 2 en verde, `quality` y `md-lint` 0 issues |
| TD-82 | `specs/spec-installer-wizard.md` en 589 líneas supera el umbral de 500 de `docs/CODE_STYLE.md` | 2026-12-08 (S3 Phase 6.13): CERRADA de paso (vía TD-83); split a `specs/spec-installer-wizard.md` 365 + `specs/spec-installer-historial.md` 375 (ambas <500), histórico 2026-11-13…2026-12-04 (b10) intacto; `just md-lint` + `just mermaid-check` verdes |
| TD-7 | Inventario de skills desalineado con `spec-payload-skills.md` | 2026-12-09: CERRADA; spec enmendada a **40** (+ `latex-document-skill`, `197d534`) y sus 81 previews `examples/` retirados (`8f298a9`) |
| TD-83 | División de `specs/spec-installer-wizard.md` por la Enmienda 2026-12-07 (etapas I/U/C/D/R, V-19, log D-018, `MODEL_DIR`) | 2026-12-08 (S3 Phase 6.13): CERRADA; contrato vigente (etapas + Enmienda S3 Install I1–I5) 365 líneas e histórico 375, enlaces re-indexados (`SPEC.md`, `WORKFLOW.md` S3); `just md-lint` + `just mermaid-check` verdes |
| TD-85-parte-S3 | Renombrado a etapas: enum F1–F8 → `Stage` (I/U/C/D/R) + `.install-state` legacy b10 mapeado | 2026-12-08 (S3 Phase 6.13): CERRADA la parte-S3; 323 tests a `Stage`, `just rust-ci` (64 targets) verde; `embedder_gc.rs` (auto-GC retirado por D-019/ADR-023 §4.5) **muere en S5, no aquí** — TD-85 sigue pendiente por esa resta |
| TD-85 | Renombrado de código a etapas (F1–F8 → I/U/C/D/R) + retiro del auto-GC | 2026-12-08 (S5 Phase 6.13, `e7fb0ae`): CERRADA total — enum `Stage` por operación (323 tests, legacy b10 mapeado en `resume.rs`) + `swap.rs` (925) y `embedder_gc.rs` (139) borrados con `--keep-previous` muerto; evidencia: `grep gc/keep` vacío en `crates/tepochcalli/src`, `grep F[1-8]` solo histórico comentado (`resume.rs:84-111`), `int_embedder_stages.rs` (9 tests) + `just rust-ci` (60 targets) y `just quality` (771) verdes |

## Deuda técnica pendiente

| ID | Deuda | Complejidad | Próxima acción |
| --- | --- | --- | --- |
| TD-4 | Obsolescencia del índice con editores externos; sin watcher | L | Decidir `auto_refresh` opt-in en spec nueva (rompe ADR-002) |
| TD-5 | Migración LEANN sin ejecutar (97 % menos storage) | L | Revisar en 2027-04 con bench bajo contrato ADR-005 |
| TD-6 | MCP-first en prompt editable; tracker de plugin/tool abierto | L | Verificar regla en prompts y decidir plugin Phase 6+ |
| TD-11 | TOCTOU de symlinks/hardlinks sin re-chequeo fd | L | Re-chequear al leer si el conector expone `O_NOFOLLOW` |
| TD-22 | OfficeCLI 0.2.0 y retiro de 6 skills + MCP `excel` | L | Implementar instalación latest+SHA256SUMS y retirar skills/entrada |
| TD-31 | Corrida D9 de los 9 comandos diferida al QA | L | Correr runbook con transcript y árbol final; enmendar si falla |
| TD-35 | FTS en inglés sobre corpus ES: 4/7 pares flexivos | L | Medir 3 opciones con `fts_probe.py` y escribir ADR |
| TD-36 | Criterio 6: ratio Δ 6,17× (15,7 s vs 2,5 s) | L | Decidir ADR sobre walk; medir con `bench_scale_ratio.py` |
| TD-37 | Techo 1600 tokens es estimación: 1789 reales, 5 de margen | L | Bajar techo a ~1500 o reformular con ADR sobre ADR-005 |
| TD-43 | Refactors estructurales deferidos (run_phases 10 params, matches) | L | Pasada de refactoring dedicada, sin mezclar con features |
| TD-44 | Diez sugerencias de seguridad sin fijar (http, secretos, @latest) | L | Hardening por tandas; empezar por (a) downgrade http y (j) DNS |
| TD-52 | Smoke TTY/uvx en Windows nunca ejercitado | L | Runner windows-latest con consola real, recorrer 4 escenarios H5 |
| TD-55 | Ctrl+C y rollback bajo `uvx` en Windows sin probar | L | Cancelar a mitad de descarga en Windows y verificar rollback |
| TD-57 | Residuo de F3 sin intent: copias no distinguibles | L | Journal por fichero o snapshot del árbol F3 para borrar |
| TD-65 | Barra real salvo H6: sin feed de bytes para F3–F8 | L | Añadir feed de bytes al contrato del flow para F3–F8 |
| TD-71 | Canal publicado incompleto: OIDC y decisión de binarios | L | Migrar `publish.yml` a Trusted Publishing y decidir binarios |
| D6-4 | Fallos API dentro del update de cocoindex salen `INTERNAL` | L | Engancharse a retries/batch de cocoindex o aceptar como límite |
| CR-6 | SDK responde tipos inválidos con texto libre | L | Adoptar validación/hook canónico si MCP v2 lo publica |
| TD-77 | Ruta de la rueda sin verificar en Windows: la resolución del payload embebido (`TEPOCHCALLI_PAYLOAD_DIR` → `current_exe().canonicalize()/../..`) no corre en Windows; PyPI solo publica `0.1.0b6` manylinux (2026-12-01) | L | Verificar en el runner windows-latest de TD-52 (no duplicar: TD-52/55 ya cubren consola y Ctrl+C) |
| F-T20 | Spec wizard Approved sin probar contra tabla §6.3 | L | Ejecutar tabla §6.3; divergencias ⇒ ADR o nota de mapeo |
| TD-14 | Regla de cita y `/validate`/`/cite` con evidencia desactualizada | M | Re-verificar regla en prompts y refrescar evidencia |
| TD-17 | `E_API_AUTH` nombra solo la env var, no el toml | M | Redactar mensaje sin fuente; sync docstring/spec/test |
| TD-19 | Cuatro loops de flags CLI copiados en `main.rs` | M | Extraer parser con tabla de spec y test nuevo |
| TD-20 | `map_io`/`map_fs_err` blanket vs clasificación de `http.rs` | M | Aplicar bandas V-6 con test por `ErrorKind` |
| TD-21 | Mini-parsers JSON hand-rolled con `serde_json` disponible | M | Migrar con auditoría byte-a-byte de fixtures |
| TD-23 | `WizardError::ModelMismatch` variante muerta | M | Decidir guarda real o documentar como reservado MCP |
| TD-24 | F5 import-check: segundo spawn python fuera de `flow_cli.rs` | M | Adoptar `run_flow_cli` con `extra_env=&[]` o documentar |
| TD-25 | `swap.rs` swallow `unwrap_or(("", ""))` en litellm sin NUL | M | `ok_or(Internal)?` + test `litellm sin NUL → Err` |
| TD-32 | `installer.rs` 795 y `int_phase_f8_mcp_merge.rs` 854 líneas | M | Extraer a <500 y `RecordingProc` a `tests/common/` |
| TD-38 | Los tramos `test-mcp-tools` **921 s** y `test-engine` **838 s**, medidos el 2026-12-04 (antes 1028/1113 s con la máquina cargada), siguen sobre el límite de 600 s del dueño — **no se cumple**. La corrida previa (sobre `09c3dcd`) falló solo en `test-engine` por `TimeoutExpired` de 300 s en dos tests que lanzan `tepochcalli_flow.verify` (import del stack ~250 s con 3 workers xdist); mitigado en `daae7c5` con `VERIFY_TIMEOUT_S = 900` en cinco lanzamientos de dos ficheros (presupuesto del producto), verde por separado pero sin reducir el tiempo total | M | Partir de nuevo, re-baselinear con medición o abaratar el arranque/import del stack; el límite de 600 s sigue vigente y TD-38 queda abierto |
| TD-39 | Segundo `os.walk` + lstat por fichero en `walk_skips` | M | Tras reasentar tests, iterar `DirEntry` de `scandir` |
| TD-40 | `index_models()` materializa ~100-200k dicts por `search` (**medido 2026-12-03**: 36,5 ms de un p95 de 97 ms, el 38 %; O(chunks), amenaza los criterios de `<500 ms` y de escala a 10k notas) | M | Cachear por mtime/`table.version()` + `to_arrow().unique()` |
| TD-41 | Extracción two-phase retiene hasta 2 GiB en RAM | M | Streaming al stage cuando el payload se acerque al cap |
| TD-42 | Brazo `{ok:false}` de `parse_refresh` inalcanzable en wire | M | Reasentar 4 tests a la forma real o documentar defensa |
| TD-53 | `--payload` del checkout arrastra `venv/` de 2,1 GB | M | Excluir runtime en `LocalPayload` o validar y abortar |
| TD-56 | Barra de progreso verificada solo en `TestBackend` | M | Smoke en TTY real capturando 2 frames separados |
| TD-58 | Byte-identidad en `db/`, `bin/`, `venv/` tras re-ejecución | M | Comparar árboles derivados o excluir del contrato |
| TD-60 | Panel dice «sin red» aunque el host esté inalcanzable | M | Distinguir host inalcanzable de sin red + e2e |
| TD-61 | `mirror_pending` sin sonda tras el consentimiento del prompt de consola (`dialoguer`; antes «consentimiento TUI» — ADR-019 Accepted 2026-12-01) | M | Sonda post-consentimiento con TTY simulado |
| TD-62 | Carrera hijo-ya-muerto no determinista en `run_inner` | M | Puerto/reloj inyectable para el veredicto del watcher |
| TD-64 | Test #9 Linux-only: depende de `setsid` | M | Sustituto portable o medirlo en Windows (TD-55) |
| TD-69 | Redirecciones `ureq` sin re-validar esquema por salto | M | Decidir threat model; usar `https_only` por petición |
| TD-70 | `update` sin panel de consentimiento y `https_only` fijo | M | Resolver de payload único entre `install` y `update` |
| D6-3 | `verify.py` ignora provider y embebe en local siempre | M | Reusar fábrica `tepochcalli_mcp.embedder` desde `verify.py` |
| CR-1 | `_scrub` solo borra la cadena exacta del secreto | M | Normalizar encodings conocidos (URL, escapes JSON) |
| CR-7 | `O_EXCL`/retry multiusuario en `_write_atomic` | M | Solo si aparece caso multiusuario (TD-11/R5) |
| CR-8 | `db_size_bytes` sigue con `rglob` recursivo de `db/` | M | `os.scandir` de 1 nivel o caché por sesión |
| TD-75 | GAP de permisos del vault: `read * allow` global (`obsidian-workspace/opencode.json:1506`) hace legible `tepochcalli.toml` con `api_key` en claro por los 5 agentes (`tests/unit/test_payload_permissions.py:51,208` lo documentan como GAP) | M | Regla global `deny` en la ruta nueva con exclusiones (p. ej. `tepochcalli.toml.example`) y test de allow-GAP a deny — ADR-021 §Impacto c; la regla la escribe el dueño en spec-payload-permissions + payload |
| TD-76 | Carga de `mistralai/Mistral-Multimodal-Embed-1B` (`custom_code`/`auto_map`) con el `sentence-transformers` pineado **sin medir**: ADR-020 §Preguntas abiertas 3 quedó **resuelta por el dueño el 2026-12-02** — Mistral/Qwen son solo **ejemplos del prompt**, no se promocionan a `presets.toml`, **no se descargan los ~2,48 GB** y el gate `test-embed` decide sobre el ID del usuario | M | **Sin medición prevista**: el límite queda declarado en [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md) §Preguntas abiertas resueltas; ninguna ID de ejemplo se promociona a catálogo |
| TD-9 | `FutureWarning` de `get_sentence_embedding_dimension` sin disparar | S | Correr suite Phase 1 antes de aceptar bumps |
| TD-10 | `default_env_loop` interno de cocoindex tras pin 1.0.25 | S | Mantener oráculo: `uv.lock` + suite delta en cada bump |
| TD-12 | Extras de markitdown: venv 1,9 GiB aceptado en v1 | S | Revisar solo si aparece extra mínimo para PDF |
| TD-34 | Refs a skills/subagentes del payload sin verificar | S | `ls .opencode/skills` + grep de carga en QA (TD-31) |
| TD-66 | Guion agotado y Ctrl+C ambos `UserAborted` | S | Añadir contexto de uso si se necesita diagnóstico |
| TD-72 | `release.yml` ejecutado; falta archivar evidencia del guard | S | Archivar release+asset+`sha256sum -c` del guard |
| TD-73 | `THIRD-PARTY.md` sin textos completos de licencia | S | Generar aviso con textos antes de release GA |
| R5 | TOCTOU de slug en `add_source`, aceptado single-user | S | Evaluar `O_EXCL`/reintento si llega multi-proceso |
| D6-1 | `md-lint` con 422 errores de baseline (D12) | S | Limpiar baseline en pasada de aseo docs (ver nota) |
| D6-2 | `spec-embeddings` §37 omite `none` como provider | S | Enmendar línea a los tres valores: `local`, `litellm` y `none` |
| D6-6 | Primera indexación litellm: llamada extra de dims | S | Vigilar que cocoindex no la añada por pasada |
| F-T7-4 | Spec pide asserts de `took_ms` <500 en CI (anti-flake) | S | Enmendar §Testing: bench local, no CI |
| FIX_OFFLINE_NO_CACHE | Literal del `fix_hint` sin ancla en spec | S | Fijar literal en spec o test con fuente externa |
| Q-1 | CI sin gate de cobertura que `just ci` sí exige | S | Confirmar decisión: cobertura local-only |
| Q-2 | 4 puntos de margen: `refresh_lock` 83 %, `verify` 94 % | S | Cubrir ramas del lock y `verify.py` |
| Q-3 | Precedencia `VALIDATION_ERROR > E_NO_EMBEDDER` sin test | S | Test por pares al tocar `add_source` |
| CR-2 | `INDEXED_FIELDS` sin `Final` | S | Añadir `Final` al tocar `add_source` |
| CR-3 | `_meta_seam` rename pendiente en `rag_status` | S | Renombrar con el próximo wiring de `rag_status` |
| CR-4 | Shadowing de `effective_top_k` en `search.py` | S | Renombrar variable en próxima pasada sobre `search` |
| CR-5 | `.gitignore` propio del payload no verificado en el registro | S | Verificar cierre: ya existe con rutas runtime |
| TD-78 | `parsers.py:225` (`model = "" if config is None else model_id(config)`) es la única rama que puede estampar `model: ""`, y ningún test fija su semántica aguas abajo: el read path compara contra `model_id(config)` no vacío y leería esas filas como `E_MODEL_MISMATCH`. Su único caller de producción (`app.py:295`) pasa config siempre | S | Eliminar la rama (exigir config) o cubrirla con un test que declare la semántica esperada |
| TD-79 | Tres mappers `io::Error → WizardError` con defaults que discrepan: `payload.rs` (else→30), `maintenance.rs` (else→31) y `swap::map_fs_err`, que descarta el kind entero. Unificarlos con `From<std::io::Error>` **cambia códigos 30↔31** | M | Decidir el mapeo canónico, unificarlo y pinear el código por caso |
| TD-80 | Flake en los dos tests `#[cfg(test)]` de `TEPOCHCALLI_PAYLOAD_DIR`: comparten la env var y `EnvGuard` restaura el valor del vecino, así que uno puede observar el `remove_var` del otro (~1 de 40 corridas) | S | Serializar ambos tests con un `Mutex` de módulo |
| TD-86 | La caché de `models()` en `backend.py:31-46` (`_models_generation`) solo se invalida con `invalidate_models_cache()`, que llaman los handlers de refresh del proceso; un escritor externo (flow/`reindex` en otro proceso) no la ve hasta el siguiente refresh → `rag_status` puede reportar un conteo/modelo viejo | M | Decidir contrato multi-escritor: detectar `table.version()`/mtime o documentar el invariante de escritor único y el `invalidate` explícito |
| TD-87 | `phase7.rs`, `phase8.rs` y `phase8_verify.rs` conservan los nombres F7/F8 aunque implementan I5 (index-meta) e I1 (merge `mcp.servers`); el renombre a `Stage` paró en el enum y el runner | M | Renombrar módulos y sus `mod`/rutas cuando una pasada toque el flujo Install (coste alto: churn de imports/tests) |
| TD-88 | `embedder_pick.rs:29-33` empaqueta la API key en `Phase6Report.model` con separador `\0` (`format!("{}\u{0}{key}", preset.model)`), camino único y preexistente | S | Documentar el contrato del par `model\0api_key` o migrar a un campo dedicado al tocar el picker |
| TD-89 | `adapters/logging.rs` mide 667 líneas con ~6 responsabilidades (subscriber, writers, redactor, trail, archivo rotado, flush); entra en el tramo 501–700 justificado, pero es candidato a split | M | Partir por seam (redactor / writers / trail) en una pasada de refactor dedicada |
| TD-90 | `map_fs` (`maintenance.rs:202-207`) mapea `EXDEV` a `PhaseFailed` con el errno en `detail` en vez de darle un código de error propio | S | Añadir variante/código dedicado si un tercer call-site necesita distinguir el cruce de filesystem |
| TD-91 | `logs-prune` (`Justfile:823-869`) no tiene test automatizado: 35 líneas de bash destructivo (`rm -f`) cuyo único aval es el self-check manual de `docs/BACKLOG.md:166` | S | `tests/support/test_logs_prune.py` en `test-acceptance`: `tmp_path` como `XDG_STATE_HOME` (105 `.log` + señuelos), corre la receta con `just --justfile`, assert 100 `.log`/borrados correctos/segunda corrida silenciosa; `skip` sin GNU `find -printf` |
| TD-92 | Variantes CUDA `cu130`/`cu126` y runtime ROCm/AMD sin smoke de extremo a extremo en GPUs reales de sus clases: `cu130` verificado solo a nivel de lock (S3/ADR-026 `c3d16de`, gate `--device` con fakes); `cu126` (5.0 ≤ CC < 7.5, ADR-027 `f16aa7f`) igual, sin corrida real — la primera de campo es la GTX 1050 (sm_61) del dueño, cuyo fallo con `cu130` en beta.13 (rollback a ~24 min, snapshot conservado) motiva ambas; ningún Install con `device=cuda*` ha sincronizado `--extra cu130`/`cu126` ni ejecutado `SentenceTransformer(device=...)` sobre hardware CUDA. La orquestación del reintento CPU tras fallo del gate (`558bcb3`: precheck `E_DEVICE_UNSUPPORTED` + `offer_cpu_retry` en Install) carece de e2e: solo tests unitarios del helper/prompt | M | Disparador: corridas de campo del dueño — Install completo con `device=cuda` en la GTX 1050 (sync `cu126` + gate V-20 sin saltar, tiempos y errores) y, cuando haya GPU CC ≥ 7.5, el equivalente `cu130`; y una corrida AMD Linux real (sync `rocm714` + gate HIP sin saltar) cuando haya hardware AMD disponible; seam e2e del reintento CPU (gate forzado a fallar ⇒ prompt ⇒ persiste `device=cpu` sin re-descarga; aborto ⇒ rollback); la variante ROCm (`rocm714`, ADR-028) suma la falta de corrida real install+gate HIP en Linux AMD (pendiente de campo; en Windows/macOS las filas AMD quedan bloqueadas por diseño, sin ruedas ROCm); hasta entonces las tres variantes se declaran verificadas solo a nivel de lock/unitario |
| TD-93 | `embedder_presence` (`crates/tepochcalli/src/application/installed.rs:41-54`) declara `LocalModel` con tal de que `.tepochcalli/models/` tenga una primera entrada, incluido el junk de `HF_HOME` (bookkeeping ajeno a un snapshot pineado) que el escaneo C1 de Change ya filtra con `list_snapshots` (`1133fbe`, `f464096`); la cabecera Home puede afirmar modelo local sin snapshot válido | S | Reutilizar `list_snapshots` filtrado (nombre pineado + directorio) en cuanto se toque `installed.rs`; test: models solo con junk ⇒ `None` |

## Deuda no aceptada (evitada por diseño)

* RAG desde cero (BACKLOG.md lo prohíbe explícitamente) → mitigado por ADR-001.
* Daemon/puerto del índice o del MCP → evitado por ADR-002/005, verificable en bench.
* Python en el host del usuario → evitado por ADR-004 (uv gestiona CPython).
* Versiones de deps sin pinear → pyproject + uv.lock (TRD §4).
