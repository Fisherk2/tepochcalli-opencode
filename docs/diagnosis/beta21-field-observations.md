# Diagnóstico de cierre — Observaciones de campo sobre beta.21 (ciclo beta.22)

> Cierre del ciclo `0.1.0-beta.22` en local sobre la rama `release/v0.1.0`.
> Serie cerrada: `d862c2e` (Fix 1, delta de dependencias), `2021df6` (Fix 2,
> migración TOML, ADR-031), `95bf4d3` (Fix 3, `rag_status` extraction, ADR-030),
> `ae2a0cd` (Justfile → `scripts/`), `0a940c2` (pin de maturin) y `c80cbcb`
> (poda de comentarios). Prosa en español; términos técnicos en inglés.
> Este documento no contiene valores de credenciales: del TOML real del vault
> de campo solo se habla como «api_key literal».

## 1. Observaciones de campo sobre beta.21

Cuatro observaciones recogidas en campo tras publicar `0.1.0-beta.21` solo en
PyPI (hotfix de los límites `PdfLimits` de `markitdown`, ver
[beta20-pdf-limits.md](beta20-pdf-limits.md)):

1. **Pantalla de 144 dependencias en Update sin cambio de pins.** En un
   Update beta.20→beta.21, sin que cambiara ningún pin Python, V-19 listó las
   144 dependencias pineadas del lock y U5 re-ejecutó `uv sync` igualmente.
2. **`rag_status` sin `[extraction]`.** El estado del RAG (`tepochcalli-rag`)
   no exponía los límites vigentes de `[extraction]`: el agente no podía
   diagnosticarlos sin leer el `tepochcalli.toml` a mano.
3. **TOML real de beta.20 sin migrar tras Update.** Tras el Update, el
   `tepochcalli.toml` real del vault siguió siendo el de beta.20: sin bloque
   `[extraction]` y con la clave muerta `api_key_env` (sin alias en el
   loader después del rename de beta.21 a `env_name_api_key`), conservando su
   valor —un api_key literal en el fichero local—. Solo llegaba el fichero
   `.example` nuevo y la UI no avisaba.
4. **Indexado correcto de libros con el TOML intacto.** Los libros de 952 y
   1313 páginas se indexaron correctamente con el TOML sin tocar, por los
   defaults del motor (`[extraction]` 100 MiB / 20M glifos / 10M caracteres
   de salida): 6354 rows, sin errores. Esta observación no pedía cambio;
   confirma que los defaults de beta.21 ya resolvían el bloqueo de campo.

## 2. Causa raíz y fix por observación

### Obs. 1 — V-19 listaba el lock entero → `d862c2e`

- **Causa raíz:** la lista mostrada era el lock completo filtrado solo por
  fork: incluía dev-tools coladas y `torch` duplicado por extras. U4 se
  ejecutaba incondicional y U5 decidía el sync por byte-diffs del lock, que
  disparan con la sola versión raíz propia (beta.20→beta.21) aunque ningún
  pin cambie.
- **Fix:** módulo nuevo `deps_delta` (función pura) que compara el lock
  capturado antes de publicar con el nuevo por nombre PEP 503; V-19 muestra
  solo el delta (NEW/UPDATE/DELETE por nombre). Update salta pantalla y sync
  únicamente con las cinco condiciones conjuntas: delta vacío, extra
  explícito coincidente, `torch` del venv en el destino, I4+I5 hechos y
  `verify_installation` en verde (y sin recrear el venv). Ante cualquier
  duda, sync conservador con pantalla de delta.

### Obs. 2 — `rag_status` no exponía `[extraction]` → `95bf4d3` (ADR-030)

- **Causa raíz:** el handler no leía `config.extraction`, aunque el loader
  ya entrega los límites sanitizados y efectivos. El pin diagnóstico previo
  medía además un `INTERNAL` de 57 tokens porque pasaba `str` donde el
  contrato espera `Problem` (`AttributeError` bloqueante): medido, corregido
  y declarado en el propio commit; la cifra honesta es la corregida.
- **Fix:** `config.extraction` efectivo siempre presente, como última clave
  de `rag_status` (nombres del TOML, post-sanitización; los warnings del
  loader quedan log-only y `problems[]` no se toca). Medición con
  `budget.estimate_tokens` y `Problem` reales: el fragmento suma +26 tokens
  exactos en los cinco estados (bases sano 166, none 177, mismatch 189,
  3 raíces 191, diagnóstico 214 → 240 corregido). Techo `rag_status`
  220→250 medido (ADR-030); `search` (1600) y el criterio 4 (≤2000) intactos.

### Obs. 3 — El TOML real no se migraba en Update → `2021df6` (ADR-031)

- **Causa raíz:** doble cerrojo. El payload no porta el TOML real (es
  gitignored, llega solo el `.example`) y U3 lo excluía vía
  `UPDATE_EXCLUDES`; U2 solo fusionaba `opencode.json`. Resultado: tras
  Update, el fichero vivo quedaba congelado en beta.20 sin aviso en UI.
- **Fix (ADR-031):** módulo nuevo de migración textual, sin dependencia
  nueva, que en U2 aplica dos transformaciones sobre el TOML vivo: rename
  del token exacto `api_key_env`→`env_name_api_key` en `[embedding]`
  conservando el valor, y bloque `[extraction]` comentado añadido al EOF.
  Negativas conservadoras (si no casa el patrón: intacto, aviso y Update
  continúa), avisos por log sin valores, escritura `600` atómica solo si
  cambió, copia previa en U1 (`.tepochcalli-backup-<UTC>/`) y rollback a
  esos bytes si la escritura falla. C3/D3 preservan `[extraction]` verbatim.

### Obs. 4 — Indexado de libros correcto → sin cambio

Sin cambio de código: confirma los defaults de beta.21. Los libros de
952/1313 páginas se indexaron con el TOML intacto (6354 rows, sin errores)
porque el loader aplica los defaults del motor cuando el fichero no declara
`[extraction]`.

## 3. Refactors transversales de la serie

- **`ae2a0cd` — Justfile 880→520 líneas.** Las 14 recetas bash complejas
  salieron a `scripts/*.sh` (rust-wheel-verify, pypi-publish-beta, rust-wheel,
  logs-prune, comment-density, rust-smoke, test-engine, test-mcp-tools,
  test-mcp-wire, test-converter, third-party, test-acceptance,
  python-coverage, mermaid-check); cada cuerpo se reduce a
  `bash scripts/<x>.sh …` y «`just --list`» quedó byte-idéntico (mismo
  sha256 antes/después). Corrección incluida: `third-party` escribía en
  `../../THIRD-PARTY.md` (fuera del repo); ahora `scripts/third-party.sh`
  escribe el `THIRD-PARTY.md` de la raíz del repo (verificado por ejecución:
  regenerado idéntico, sin diff, en aquel commit).
- **`0a940c2` — pin de maturin re-apuntado.** Tras la extracción, el pin
  `maturin[patchelf]==1.16.0` vivía en `scripts/rust-wheel.sh` y el test
  seguía anclado al Justfile (rojo determinista). Ahora lee el pin desde
  `scripts/rust-wheel.sh`, lo sigue alineando con
  `crates/tepochcalli/pyproject.toml` y `wheels.yml`, y afirma que no queda
  segunda copia en el Justfile (sitio único). Verificado suelto en su commit:
  `just python-test-file maturin_pin` = 1 passed.
- **`c80cbcb` — poda conservadora de comentarios (−82 líneas netas).**
  GLOBAL 96984→96902 (cuadra con diffstat +1/−83): solo banners-etiqueta sin
  traza ni por-qué (24 en tests Python, 6 en Rust) y un docstring obsoleto
  reducido a una línea con su traza. Se conserva todo comentario/docstring
  con por-qué, invariante, número medido o traza ADR/D-xx —incluidos los
  docstrings de protocolo de las tools MCP y de los benchmarks— y las
  directivas de máquina (`# type: ignore`, `# noqa`, `#[…]`). El payload
  `obsidian-workspace/.opencode/` queda fuera por blueprint (no se toca sin
  blueprint Approved); cero cambios de comportamiento o firmas.

## 4. Verificación (cifras reales)

### Gates de este cierre (post-bump `0.1.0-beta.22`, árbol de `c82e4af`)

Ejecutados en primer plano vía recetas `just`, uno por llamada; todos EXIT 0:

| Gate | Resultado literal |
| --- | --- |
| `just rust-lock-refresh` | EXIT 0; `Cargo.lock` con diff de una línea (versión del crate) |
| `just payload-lock` | EXIT 0; 213 paquetes, `tepochcalli-flow` v0.1.0b21 → v0.1.0b22 |
| `just third-party` | EXIT 0; `THIRD-PARTY.md` con diff de una línea (v0.1.0-beta.22) |
| `just md-lint` | 0 issues en 95 ficheros |
| `just mermaid-check` | bloques y etiquetas OK |
| `just quality` | **1037 passed** a la primera, sin re-corrida: el flake conocido `test_breaker_trips…` **no apareció** en esta corrida (no fue necesario ejecutarlo suelto vía `just python-test-file breaker_trips`) |
| `just test-acceptance` | 10 passed |
| `just bench-smoke` | Δ 3095 ms PASS (1 corrida, umbral generoso <10000 ms) |
| `just rust-wheel-verify` | rueda **local** `tepochcalli-0.1.0b22-…whl` (14.950.286 B, bajo el techo de 20 MiB), payload 956 ficheros = `git ls-files`, probe `uvx` OK (`tepochcalli 0.1.0-beta.22`) |

`just pypi-publish-beta` no se ejecutó en ningún momento de esta misión (ni
ningún otro comando de publicación): la rueda verificada es local.

### Cifras de la serie (citadas de sus commits; no re-ejecutadas en este cierre)

- `2021df6`: `rust-ci` 835 passed (822+13), `md-lint` 0 issues.
- `95bf4d3`: `quality` 1037, `test-mcp-tools` 82, `test-mcp-wire` 33,
  `md-lint` 0 issues (0/95 en el Fix 3).
- `c80cbcb`: `quality` verde completo a la primera (1037) y `rust-ci` verde;
  el flake `test_breaker_trips…` pasa suelto (2 passed) y falla bajo carga
  paralela (ya reproducido).

### No ejecutado en este cierre (declarado)

- `just ci` completo: **no** corrido (decisión de esta misión: solo los gates
  del Paso 2; `just ci` queda como exigencia previa a una publicación real).
- `just coverage`: **no** corrido.
- `test-mcp-tools` / `test-mcp-wire` / `test-engine` / `test-converter` como
  recetas separadas: **no** re-corridos en este cierre (sus cifras 82/33 son
  de la serie, arriba); `test-acceptance` sí se corrió (10).
- `just rust-ci` como receta: **no** re-corrido en este cierre (la cifra 835
  es de la serie); `quality` sí incluye clippy con `-D warnings` y
  `rust-wheel-verify` compiló la rueda en release.

## 5. Residuales honestos

- **Re-Install reescribe el TOML desde el plan.** I3 sigue regenerando el
  `tepochcalli.toml` desde la configuración elegida en el wizard: un
  `[extraction]` editado a mano se perdería en un re-Install. Deuda
  preexistente, candidata a TD; **no registrada en esta misión** por
  instrucción expresa.
- **Tamaños de fichero.** `embedder_config.rs` queda en 735 líneas (tramo
  701–1000, justificado en `2021df6`: el diseño manda ahí el bloque de
  defaults de extraction, `section_slice` y `preserve_extraction_section`;
  verificado con `wc -l` en este cierre). `installer_venv.rs` sigue en 1226
  líneas preexistentes y no creció en Fix 1 (`d862c2e` creó `deps_delta`
  nuevo en su lugar; verificado con `wc -l`).
- **Margen del techo de `rag_status` = 10 tokens.** Diagnóstico corregido
  240 frente a techo 250 (ADR-030): el próximo campo aditivo exigirá otro
  ADR; trigger declarado ≥245 (si el diagnóstico medido alcanza 245, el
  margen de 10 ya no cubre sin nuevo ADR).
- **Flake `test_breaker_trips…`.** Sigue abierto bajo carga paralela
  (falla en suite paralela, pasa suelto); en este cierre no apareció en
  `just quality` (1037 a la primera, §4). No ocultarlo ni darlo por cerrado.
- **Vault muy viejo o degradado.** Pagará un sync conservador en su primer
  Update a beta.22: sin lock capturado válido, extra coincidente o venv
  verificable, el skip de Fix 1 no aplica y manda la vía segura (pantalla de
  delta + sync), aunque los pins no cambien.
- **Ventana de 10M caracteres de salida.** Con los defaults de
  `[extraction]`, el límite `PdfLimits.max_output_chars` sigue aplicando
  por documento: un PDF cuyo texto extraído supere la ventana seguirá
  fallando con el límite efectivo declarado en `files[]`, hasta que el
  usuario suba el valor en su TOML (tras Fix 2 ya puede hacerlo sin miedo a
  perderlo en Update; en re-Install, ver el primer residual).

## 6. Estado del ciclo

- **Bump:** commit `c82e4af` («chore: prepara la versión 0.1.0-beta.22»),
  espejo exacto del conjunto one-version de `44aaa97` (beta.21): los mismos
  16 ficheros, con los locks regenerados solo vía `just`
  (`rust-lock-refresh`, `payload-lock`, `third-party`) y la sección
  `## [0.1.0-beta.22] - 2026-12-17` en `CHANGELOG.md`.
- **Publicado solo en PyPI (orden expresa del dueño en el turno de
  publicación):** sin tag, sin GitHub Release y sin push, vía
  `just pypi-publish-beta`. Rueda
  `tepochcalli-0.1.0b22-py3-none-manylinux_2_39_x86_64.whl`
  (14.950.285 B, `upload_time` 2026-12-17T09:04:18.709955Z, sha256
  `5528a2a8272bee8fc24a8bb41cb0f15cb80c5cd15a17549d749dfd829294c11d`);
  probe `uvx --refresh --from tepochcalli==0.1.0b22 tepochcalli --version`
  OK en el 2.º intento tras 20 s (el 1.º falló por propagación del índice)
  → `tepochcalli 0.1.0-beta.22`. `just ci` completo y `just coverage`
  omitidos por decisión expresa del dueño (mismo camino que beta.20/beta.21);
  los gates rápidos de §4 son los de la preparación pre-publicación.
- **Evidencia pre-publicación (momento previo a publicar):** `curl -s
  https://pypi.org/pypi/tepochcalli/0.1.0b22/json` respondía
  `{"message": "Not Found"}` (HTTP **404**): la versión `0.1.0b22` no
  existía en PyPI antes de esta publicación.
- **Rollback:** el filename `0.1.0b22` es inmutable en PyPI; una corrección
  exige una versión nueva (nunca reutilizar `0.1.0b22`), sin tag/Release/push
  en este ciclo.
