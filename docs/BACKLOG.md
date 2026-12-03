# Backlog — Tepochcalli

2026-12-01 | Fisherk2 | frozen

## 1. Purpose and scope

Quiero construir un Workspace de Obsidian (Vault) para investigación y temas de estudio, potenciado con [Opencode V2](https://opencode.ai/v2/docs) y un motor RAG. El sistema debe permitir consultas semánticas sobre notas de investigación, PDFs académicos y documentación técnica, minimizando el consumo de tokens del LLM mediante indexación incremental y recuperación precisa de fragmentos relevantes.

Todos los archivos de configuración, scripts de ingesta, índices vectoriales y servidores MCP deben organizarse de manera que no interfieran con el flujo normal de Obsidian.

El sistema consta de cuatro componentes principales:

1. **Obsidian Vault (Capa de Usuario):** Directorio raíz donde residen las notas markdown, PDFs, imágenes y enlaces. Es el único componente visible para el usuario final.
2. **RAG Engine (Capa de Procesamiento):** Motor de indexación incremental que monitorea el vault, extrae texto de markdown y PDFs, genera embeddings locales y los almacena en una base de datos vectorial embebida.
3. **MCP Server (Capa de Comunicación):** Servidor que expone herramientas de búsqueda semántica mediante el protocolo Model Context Protocol, permitiendo que Opencode consulte el índice vectorial, lo llamaremos tepochcalli-rag para identificarlo en el harness.
4. **[Opencode V2](https://opencode.ai/v2/docs) (Capa de Agente):** Harness que consume las herramientas MCP y orquesta las consultas del usuario final hacia el LLM con contexto enriquecido.

**RAG Engine**:

Tengo estas opciones como motor para indexar documentos, solo podemos tomar uno, ya que hacen el mismo trabajo de RAG, la idea es tomar uno que ya esta construido, fácil de instalar y que este bien documentado, la idea es no crear desde cero un RAG, si no incorporar uno ya hecho por la comunidad en el ecosistema del Harness.

- [CocoIndex](https://github.com/cocoindex-io/cocoindex)
- [Leann](https://github.com/StarTrail-org/LEANN)
- [LightRAG](https://github.com/HKUDS/LightRAG)
- [RAG-Anything](https://github.com/HKUDS/RAG-Anything)
- [PageIndex](https://github.com/VectifyAI/PageIndex)

Solo he leído la documentación de [CocoIndex](https://cocoindex.io/docs/), pero quería ver las demás opciones en caso de que fuera mejores (Lo documentaremos en una tabla de comparación y porque fue escogido dicho motor de indexación, en caso de que en el futuro cambiemos el motor, o lo migremos a otra tecnología)

Como herramienta adicional, me gustaria incorporar un convertidor a markdown como alternativa en caso de que el usuario quiera convertir sus recursos en markdown directo, utilizaremos el MCP para convertir ficheros a markdown, lo configuraremos en `obsidian-workspace/opencode.json` (Leer la documentacion de Opencode para saber como [configurar un MCP](https://opencode.ai/v2/docs/mcp-servers/)):

- [Convertidor a Markdown](https://github.com/mcp/microsoft/markitdown)
- [Guia de instalación](https://mcp.directory/blog/markitdown-mcp-complete-guide-2026)

**Flujo de Datos:**

- El usuario escribe notas en Obsidian y añade PDFs al vault
- RAG Engine detecta los materiales a indexar.
- Los archivos nuevos o modificados se procesan incrementalmente (solo el delta)
- Los embeddings se almacenan en LanceDB, ChromaDB o pgvector
- Opencode consulta el servidor MCP cuando necesita contexto
- El servidor MCP devuelve fragmentos relevantes con metadatos de origen
- El LLM genera respuestas usando solo el contexto recuperado
- El usuario puede convertir un material o URL de interés a markdown y añadirlo a las fuentes de indexación directamente

La organización del vault de Obsidian debe seguir esta estructura jerárquica:

- Las carpetas numeradas (00, 10, 20, etc.) siguen la convención de Obsidian para ordenamiento
- Las carpetas `.opencode/` y `.<Directorio con el nombre del motor RAG>/` están ocultas (prefijo punto) para no aparecer en la vista de Obsidian
- Las fuentes y materiales que serán indexados (PDFs, Markdowns, Hojas calculo, etc.) deben almacenarse en `00-Resources/`
- El usuario debe tener la libertad de crear su propios directorios dentro de `00-Resources/` para que tenga la organización deseada con sus materiales, por lo que se debe procurar que el RAG engine pueda de manera automática (ó semi-automática) detectar e indexar los recursos de todo el contenido de `00-Resources/` sin importar como este organizado dentro de ese directorio.

### Criterios de aceptación (C1–C7)

El sistema se considera correctamente implementado cuando:

- **C1** — El vault de Obsidian funciona normalmente sin interferencias
- **C2** — Los archivos nuevos se indexan automáticamente en menos de 30 segundos cuando Opencode invoca la función del MCP correspondiente
- **C3** — Las búsquedas semánticas devuelven resultados relevantes en menos de 500ms
- **C4** — El consumo de tokens por consulta es inferior a 2000 tokens (incluyendo contexto)
- **C5** — Las respuestas del agente incluyen citas precisas a las fuentes originales
- **C6** — El sistema puede manejar vaults de hasta 10,000 notas y 1,000 PDFs sin degradación de rendimiento
- **C7** — Pueda procesar distintos formatos de texto, si no, utilizar el convertidor Markdown para que pueda manipularse adecuadamente.

## Split — §2–§6 en docs/backlog/ (2026-12-01)

> La numeración original de secciones se conserva dentro de cada fichero del split. Cada
> fichero enlaza de vuelta a este índice, que mantiene §1 (propósito y criterios C1–C7), §7
> (política) y §8 (change log, fuente histórica que no se divide).

| Fichero | Secciones y contenido | Líneas (2026-12-01) |
| ------- | ---------------------- | ------------------- |
| [backlog/historias-base.md](backlog/historias-base.md) | §2 (tabla completa US-001…US-010 y US-H1…US-H11; detalle de US-001…US-010 y US-H1…US-H4), §3 Q&A (Q-001…Q-006), §6 FAQs | 235 |
| [backlog/wizard-flujo-destino.md](backlog/wizard-flujo-destino.md) | §2 «Wizard de instalación: flujo destino (2026-11-18)»: preámbulo de decisiones (canal `uvx`, TUI full-screen) + US-H5…US-H11; **sustituido en la interfaz por el flujo consola 2026-12-01** (se conserva sin borrar) | 110 |
| [backlog/wizard-cli-flujo-consola.md](backlog/wizard-cli-flujo-consola.md) | **Requisito principal 2026-12-01**: US-V01…US-V18 con criterios por pantalla, grafo de transiciones, reglas transversales (consola, Ctrl+C, `remove`, embedders, descarga, config) y dependencias declaradas | 380 |
| [backlog/wizard-cli-instantanea-dueno-2026-12-01.md](backlog/wizard-cli-instantanea-dueno-2026-12-01.md) | Apéndice: instantánea congelada del pegado del dueño 2026-12-01 (pantallas V-01…V-18 + bloque `**Workflow**`), íntegra byte a byte en bloque `text` | 499 |
| [backlog/decisiones.md](backlog/decisiones.md) | §4 D-001…D-010 (histórico sin reescribir) + D-011/D-012/D-013 nuevas (Proposed) + anexo «Mapeo de módulos de Codice a Rust (R-016)», materializado como requisito con `cli/`, `application/`, `domain/`, `adapters/` | 53 |
| [backlog/referencias.md](backlog/referencias.md) | §5 R-001…R-017 (sin reescribir) + R-018…R-022 (huggingface_hub 1.33.0, no-resume, API viva HF, OpenCode Go; guía dev-solve **descartada**) | 43 |

## 7. Split policy

La afirmación de 2026-11-19 («todo el contenido migrado cabe en un solo fichero, por debajo del
umbral de ~500 líneas; NO se aplica el split») queda **refutada por medición** el 2026-12-01:
`wc -l docs/BACKLOG.md` = **972 líneas** en el árbol de trabajo. El pegado del dueño —flujo
consola V-01…V-18, líneas 479–973, 495 líneas, la última sin newline, aún sin commitear— llevó
el fichero a ≈2× el umbral del template (la afirmación de 2026-11-19 era cierta sin el pegado:
477 líneas). Se ejecuta el split («Past ~500 lines, split») en `docs/backlog/` según la tabla de
arriba, que queda como índice canónico.

Reglas del split vigente:

- Cada fichero del split se mantiene **<500 líneas** (`docs/CODE_STYLE.md` §Umbral de líneas por
  documentación). La instantánea del dueño cuenta y por eso vive en su propio fichero: 495
  líneas literales + contenedor fenced (el fence es contenedor, no contenido: el pegado trae 32
  líneas con espacios finales que MD009 señalaría).
- Los IDs no se renumeran ni se reescriben: US-, Q-, D-, R- conservan su serie histórica; las
  sustituciones se registran en la columna `Replaces` de §4 y en §8.
- §8 (change log) no se divide ni se reescribe: es el registro exigido por `AGENTS.md`; sigue
  vivo en este índice.
- Todo fichero del split enlaza de vuelta a este índice con ruta relativa.
- Si una sección supera de nuevo el umbral, se subdivide y se registra en §8, sin tocar IDs.

## 8. Change log

| Date | Change | Author | Approved by |
| ----- | ------- | ------- | ------------ |
| 2026-11-19 | Migración de `docs/UH.md` a BACKLOG como fuente de verdad; instantánea congelada | Fisherk2 (orden) + docs-writer (redacción) | Fisherk2 |
| 2026-11-19 | FTR: ADR-014/015 *Accepted* + enmiendas de `spec-installer-wizard`/`spec-embeddings` *Accepted* + one-version `0.1.0` (TD-45); Phase 6.5 implementada y verificada (rueda local, H5 en TTY real 80×24, install/update/desinstall e2e, `just ci` 45m49s, `md-lint` 0); salvedades TD-52/53 | Fisherk2 (FTR) + docs-writer (redacción) | Fisherk2 (FTR) |
| 2026-11-20 | ADR-016 (resiliencia offline, R-offline-1..4 en H6/H7/H9); Phase 6.6 T13-T16 (preflight `0cb94cf`, cancelación `a627ad9`, rollback `8874bf8`, UI cancelable `5b17b52`), Rust 397→424 tests, sin deps nuevas; límites declarados (TTY real, Ctrl+C del SO y Windows no medidos) | Fisherk2 (orden) + rust-engineer + docs-writer | Fisherk2 |
| 2026-11-23 | Auditorías 6.5/6.6 (23 commits `e558c7d`..`16eafdb` + 15 `8e7ba72`..`a254636`): rollback medido con snapshot, panel de uso, symlinks rechazados, backup nombrado, frontera `application→adapters`, seguridad de ficheros; `quality`/`ci`/`md-lint`/`rust-test-nonet` verdes | Fisherk2 (orden) + Tezcatlipoca (auditoría) + rust-engineer/debugger/refactorer/test-engineer | Fisherk2 |
| 2026-11-23 | Release beta.1: versión única, `zip` 2.6.1→9.8.2 por `CVE-2026-115905`, `release.yml` de un job, TD-51 cerrada, `THIRD-PARTY.md`; decisión inicial de no publicar en PyPI (revertida al día siguiente) | Fisherk2 (orden) + rust-engineer/docs-writer + Tezcatlipoca | Fisherk2 |
| 2026-11-23 | Flujo CI/CD: PR→`develop`→CI `<10 min` (`ci.yml`, 3 jobs, `timeout-minutes: 10`)→squash; promoción a `main` por PR; `just ci` completo solo local (20:58–45m49s); plantillas PR/issue, labels, hook y `CONTRIBUTING.md` | Fisherk2 (orden) + Mictlantecuhtli + devops-engineer/docs-writer | Fisherk2 |
| 2026-11-24 | Primer gate en GitHub Actions (run `45316624910`, 3/3; fix rustup `63ca13a`), workflows provisionales eliminados (`0b0972a`), `gitleaks` con paginación y allowlist por ruta tras falsos positivos (`ff6a896`), M6 cerrada | Fisherk2 (orden) + Mictlantecuhtli + devops-engineer/debugger | Fisherk2 |
| 2026-11-24 | Reversión TD-71: publicación en PyPI (b1 2026-11-24, b2 2026-11-25, verificados en vivo); ADR-014 cubre el canal, sin ADR nuevo | Fisherk2 (decisión) + Mictlantecuhtli + docs-writer | Fisherk2 |
| 2026-11-24 | ADR-017 (cwd por defecto, `uv` desde `state_dir()` + symlink, progreso por fase) y ADR-018 (refresco de pines: pillow 13, litellm 1.110.4, soupsieve 4, opentelemetry-api 1.45.2); beta.2 con README en inglés | Fisherk2 (orden) + rust-engineer/docs-writer | Fisherk2 |
| 2026-11-24 | Sincronización `develop`↔`main` obligatoria tras despliegue; rulesets PR-only sin bypass; `GH013` → PR `sync/post-deploy` con `--merge` | Fisherk2 (orden) + docs-writer | Fisherk2 |
| 2026-11-25 | Phase 6.8 T18–T22 (3 bugs + 3 UX): gate tipado y F6 visible sin cambiar degradación, borrado H8 std-only con 8 workers sin `libc`, barra 0→100 + spinner + cronómetro + ETA honesta, causas del `embed-check`; `just ci` 1428 tests / 0 fallos; sin bump, tag, Release ni PyPI | Fisherk2 (decisión) + rust-engineer/python-pro | Fisherk2 |
| 2026-11-25 | Compactación de este BACKLOG: fuentes externas unificadas, §3 cerrado con evidencia, §4 y §8 resumidos (registro requerido por `AGENTS.md` §8) | docs-writer (redacción) | Fisherk2 (orden) |
| 2026-11-25 | Release 0.1.0-beta.3: bump one-version `9b29a4c` + `just ci` completo local en verde (9 segmentos; TD-38 intacta), PR #9 squash `d67d584`, promoción PR #10 squash `c64189f`, tag `tepochcalli-v0.1.0-beta.3` + Release prerelease (tar + sha256) y PyPI `0.1.0b3` con health check `uvx` (runs `45705863876`/`45705863830`), sync PR #11 `--merge` `bc9778a` | Fisherk2 (orden) + Mictlantecuhtli + git-workflow-master | Fisherk2 |
| 2026-11-25 | T6: receta `just comment-density` mide densidad de todo el codebase versionado (`.rs`/`.py` vía `git ls-files`; excluye gitignored `venv/`·`db/`·`models/`·`target/` y el payload `.opencode/`; limitaciones declaradas: no cuenta docstrings Python ni bloques `/* */`, recuento variable con `///`/`//!` y `#[…]`). Baseline `f3cc8f4` reproducida: 247 ficheros / 61.900 líneas / 4.676 comentarios / **7,55 %** ⇒ sin limpieza; en `03525ac` con ediciones paralelas mide 249 / 62.711 / 4.761 / 7,59 % (dos `.rs` nuevos de T1), sigue bajo la banda 10–15 %; Rust src 16,42 % *watch* (>15 %), sin compactar. Sin ADR (herramienta reversible, D1-D8 intactas) | Fisherk2 (orden) + minimal-change-engineer | Fisherk2 |
| 2026-11-25 | Hotfix 0.1.0-beta.4 (sin publicar): propiedad de pantalla en F6, TUI 3 zonas + ETA derecha + responsive, banner semántico, selección antes de F3 con gate tras F5, receta comment-density (7,60 % global, sin compactar), bump one-version y `just ci` completo; PRs de rama fix/tui-issues pendientes | Fisherk2 (orden) + rust-engineer + docs-writer + git-workflow-master | Fisherk2 |
| 2026-11-25 | Cierre Phase 6.9: 17 commits en fix/tui-issues, just ci completo, Go/No-Go = GO con límites declarados (lector de pantalla, resume textual, CVE Rust sin escáner, one-version 2/11 con guard); sin publicar | Fisherk2 (orden) + docs-writer | Fisherk2 |
| 2026-11-27 | Fase 6.10 (Fase A, `0.1.0-beta.5`): timeout de gate 300→900 s con `WizardError::Timeout`, salida 46 y stderr real; cancelación compartida en F3/F4/F5/F7 + refresh + watcher vivo; SIGINT→token y `process_group(0)`/`kill(-pid)` en Unix (`signal-hook`/`libc` directas autorizadas); caché HF reanudable `.cache/`; rollback paralelo con `elapsed_ms` y aviso visible. Bump one-version en 11 ficheros, sin ADR nuevo. **Riesgo ACEPTADO:** 101.505 entradas ⇒ 12.203 / 15.285 / 15.007 ms → **mediana 15,0 s**, NO <5 s, sin progreso por entrada y compensación fuera de `work()`; HF real no demostrada (demo con dobles), sin `%` y sin sondeo de socket; T3/T4/T5/T6 quedan para 6.11. Pase corrector `4890a04`..`6eced13`: I-1/I-2/I-3 y A-1/A-2 corregidos (más M-1 y claves de compensación), con la mediana 15,0 s intacta. Detalle: [fix05](diagnosis/fix05-regresiones-wizard-beta4.md). Sin tag, Release ni PyPI | Fisherk2 (orden) + rust-engineer + docs-writer | Fisherk2 |
| 2026-11-30 | Cierre de QA de beta.6 en `fix/tui-issues` (`8a8e292`, `9c73cd8`): A1 ruta resuelta con `📂` en la franja inferior y header `sin instalar` sin banner duplicado; A2 `k`/`j` retirados del menú y de `dialog_key` (solo ↑/↓/Tab, inputs intactos); B1 `probe_asset` (HEAD ~8 s, status-aware) sobre el sidecar de F3 ⇒ 404 = salida 20 con `no existe el asset para esta versión: <url>` antes del primer write, sin F3 ni rollback; B2 `Cancel ⇒ Aborted`, aviso resuelto también por SIGINT, cuerpo multi-línea con `Clear` y H11 sin espera de tecla (300,7 ms medidos al resolver el diálogo). Bump one-version en 11 ficheros + default de `pypi-publish-beta`; `just rust-ci` verde (565 tests). Sin ADR nuevo: ADR-016 cubre la resiliencia y no cambia la topología ni D1-D8. 404 verificado para el `.tar.gz`/`.sha256` de beta.5: Install sigue fallando hasta que exista el asset; **sin publicar, sin tag, sin Release** | Fisherk2 (orden) + subagente (documentación) | Fisherk2 (orden) |
| 2026-12-01 | Payload `obsidian-workspace/` embebido en la rueda de `uvx`: contrato documentado en `spec-installer-wizard` §Enmienda 2026-12-01 (maturin `data = "wheel-data"`; resolución `TEPOCHCALLI_PAYLOAD_DIR` → exe → fallback de desarrollo; validación `PayloadCorrupt`; `--payload-url`/`--payload-sha256` e `installers/install.sh` solo compatibilidad). Drift corregido frente a [ADR-014](adr/adr-014-distribucion-uvx-pypi.md) §4.2/§2, **sin ADR nuevo**; entrega solo documental, sin código, tag, Release ni PyPI | Fisherk2 (orden) + subagente (documentación) | Fisherk2 (orden) |
| 2026-12-01 | (i) PyPI publica `0.1.0b6` **sin tag ni GitHub Release**: rueda `tepochcalli-0.1.0b6-py3-none-manylinux_2_39_x86_64.whl`, 6.180.208 B, 836 ficheros de payload = `git ls-files obsidian-workspace`. (ii) Cambio de flujo del wizard a consola: pegado del dueño congelado como instantánea 2026-12-01 (V-01…V-18 + bloque `**Workflow**`) y redactado como US-V01…US-V18 con criterios por pantalla y grafo de transiciones en `docs/backlog/wizard-cli-flujo-consola.md`; decisiones nuevas D-011 (interfaz CLI inline `dialoguer 0.12` + `indicatif`, reemplaza D-006 TUI full-screen), D-012 (embedders sin default + descarga agnóstica `huggingface_hub` 1.33.0, reemplaza el default de ADR-006 §4.1/D7.1) y D-013 (config en la raíz del runtime, reemplaza la ubicación `config/`) en `docs/backlog/decisiones.md`, con ADR-019/020/021 **Proposed 2026-12-01** y enmiendas de specs **Proposed** (no Accepted); dependencias nuevas sujetas a visto bueno explícito del dueño; `remove` canónico con alias `uninstall`/`desinstall` deprecados (abierto: hoy el subcomando real es `uninstall`; `desinstall` nunca fue subcomando, solo etiqueta H5); descarga **sin reanudación entre procesos** como requisito nuevo que corrige la premisa «caché HF reanudable» (fila 2026-11-27; el histórico no se reescribe); fuentes nuevas R-018…R-022 con la guía dev-solve **descartada**; split del BACKLOG ejecutado: 972 líneas → este índice (§1, §7 reescrita con la medición, §8) + 6 ficheros en `docs/backlog/` | Fisherk2 (orden) + subagente (documentación) | Fisherk2 (orden) |
| 2026-12-01 | WORKFLOW §6.12: 7 tajadas; S2 gate FORBIDDEN RED→GREEN pre-borrado; Cargo.toml:21,23→S7 (beta.7). Refrendo: indicatif, retiro ratatui/crossterm (ADR-014 §4.3); remove canónico; uninstall/desinstall caducan en 0.1.0; custom_code/trust_remote_code default-deny (aviso+SHA+constancia), --non-interactive 43-45; config/: sin migración, re-entrada; recommended_flag fuera; Mistral/Qwen=ejemplos; deny .toml→spec-payload-permissions (313→316, Proposed), aplica S7; TD-75. ADR-019/020/021 + 5 enmiendas Proposed; cero código. | subagente (documentación) | Fisherk2 (orden) |
| 2026-12-01 | Gate FTR/C0 concedido por el dueño: [ADR-019](adr/adr-019-asistente-cli-consola.md)/[ADR-020](adr/adr-020-catalogo-embedders-sin-default.md)/[ADR-021](adr/adr-021-config-tepochcalli-toml.md) y las 5 enmiendas de spec (`spec-installer-wizard`, `spec-embeddings`, `spec-vault-structure`, `spec-mcp-server`, `spec-payload-permissions`) pasan a **Accepted 2026-12-01**; decisiones D-011/D-012/D-013 refrendadas; `docs/WORKFLOW.md` §6.12 en curso (gate C0 superado). Entrega solo documental, sin código, tag, Release ni PyPI | docs-writer (documentación) | Fisherk2 (FTR) |
| 2026-12-02 | Cierre de C4.5 (Phase 6.12, calpulli solo documental): [ADR-019](adr/adr-019-asistente-cli-consola.md) **enmendada in place por orden del dueño** —texto Accepted 2026-12-01 intacto y `## Enmienda 2026-12-02 (Accepted)` con puntero desde `* Status:*`—: V-18 avisa antes de compensar y admite salida forzada (`EXIT=130`, restos posibles; «sin restos» y `elapsed_ms ≤15 s` solo si se completa, 630 ms medidos), V-05 sale con 41 sin rollback y vault byte-idéntico (el embedder se elige en V-10/V-11, no en V-05). [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md) y [ADR-021](adr/adr-021-config-tepochcalli-toml.md) pasan de «Preguntas abiertas» a **resueltas**: `trust_remote_code` = registro por `id`+SHA sin herencia en swap con `--keep-previous`, ID canónico en V-10…V-13 = el que teclea el usuario, Mistral/Qwen solo ejemplos del prompt con el gate `test-embed` decidiendo y sin descargar los ~2,48 GB, config vieja **sin aviso** ni migración ni `config --migrate`; 5 specs enmendadas (incluido el campo aditivo `trust_remote_code` en `rag_status`, con implementación en S6) y `docs/backlog/wizard-cli-flujo-consola.md` con borrado de `ratatui`/`crossterm` en **S7**, target **`0.1.0-beta.7`**. Entrega solo documental, sin código, tag, Release ni PyPI | Fisherk2 (orden) + subagente (documentación) | Fisherk2 (orden) |
| 2026-12-02 | Cierre de C5.5 (Phase 6.12, calpulli solo documental): orden del dueño de retirar el **default/fallback de MiniLM** en documentación viva —no hay modelo default ni preseleccionado; sin modelo, RAG `degraded` con `provider none`/`E_NO_EMBEDDER`, sin inventar modelo si el TOML está incompleto—; `ibm-granite/granite-embedding-748m-vision-r2` **NO se propone** (multi-vector, `custom_code`, incompatible con la columna single-vector): queda RECHAZADO en README, sin fila de catálogo ni tabla de tiers. Alineadas specs, docs y la clave de caché HF de `ci.yml` (clave neutra `models-v1-<os>-hf-<hash>`); [ADR-020](adr/adr-020-catalogo-embedders-sin-default.md) enmendada in place y enmiendas breves en ADR-006/007/008/015/016; históricos byte-idénticos (CHANGELOG, `docs/diagnosis/*`, R-020, TD-76 y la instantánea congelada del dueño). Entrega solo documental, sin código, tag, Release ni PyPI | Fisherk2 (orden) + subagente (documentación) | Fisherk2 (orden) |
| 2026-12-02 | C6 (Phase 6.12, tajada S6) **en curso / pendiente de gates**: denominador del `%` = `snapshot_download(dry_run=True)` (`file_size`/`will_download`) con `allow_patterns` de `list_repo_tree(repo_id, revision=<sha>, recursive=True)` sin `onnx`/`openvino`/`tf`/`pytorch`; sin total ⇒ texto de estado, nunca `%` inventado. `huggingface_hub` 1.33.0 **no reanuda entre procesos** (parciales `.incomplete` borrados en `finally`; `Range:` solo intra-corrida): `.cache/` es workspace, no descarga reanudable. CLI `probe-custom-code --model <id> --revision <40-hex sha>` **solo metadatos**, sin pesos ni red más allá del mirror: devuelve `ok`/`custom_code`/`py_files`/`repo`/`revision` o `ok:false` con `error`/`detail`. Guarda `custom_code`/`auto_map` **denegada por omisión**: aviso con la lista de `.py`, repo+SHA y el riesgo (código de tercero en el venv del vault puede leer `00-resources/`, `.tepochcalli/db/` y el TOML con API key); **Yes** explícito ⇒ `--trust-remote-code` + constancia `[embedding] trust_remote_code = true` en `.tepochcalli/tepochcalli.toml` (raíz, ADR-021); `--non-interactive` ⇒ banda tipada 43-45, cero escrituras de modelo y panel que nombra `tepochcalli config embedder`; la constancia **no se hereda** para una descarga nueva no interactiva (solo carga un snapshot ya materializado). `revision=None` no es sondeable (shortcut declarado). `rag_status` gana **un** campo aditivo `trust_remote_code` (bool), shape y taxonomía `E_*` intactos, `dims` sigue `null` sin default. Documentación actualizada: este §8, WORKFLOW §6.12 S6, `spec-mcp-server`, ADR-020, README, SECURITY y `spec-installer-wizard`; **sin cierre** — `just rust-ci` rojo por el flake conocido de F8 en FUSE mientras se edita el venv | Fisherk2 (orden) + subagente (documentación) + subagentes (código) | Fisherk2 (orden) |
| 2026-12-02 | Cierre de C7 (Phase 6.12, tajada S7 + cierre documental): config canónica `.tepochcalli/tepochcalli.toml` en la **raíz del runtime**, gitignore **por fichero** (real ausente, `.example` trackeado en la rueda), `api_key` en claro con `600` y **regla global `deny`** para los agentes del vault con excepción del `.example`; **sin migración y sin aviso** de `.tepochcalli/config/` vieja (no hay versión estable). [ADR-021](adr/adr-021-config-tepochcalli-toml.md) **enmendada in place** (texto Accepted 2026-12-01 intacto + `## Enmienda 2026-12-02 (Accepted)`), sin reabrir D1-D8. `remove` canónico; `uninstall`/`desinstall` alias deprecados que nombran `remove` y caducan en `0.1.0` estable. Retiro de `ratatui`/`crossterm` **completado**; quedan `dialoguer 0.12` + `indicatif`. 7 tajadas S1–S7 entregadas con **71 tests UI** (S1 14 · S2 10 · S3 15 · S4 16 · S5 16). Ruta nueva documentada en vivo en `WORKFLOW` §6.12, `spec-vault-structure`, `spec-mcp-server`, `spec-installer-wizard`, `spec-embeddings`, `SECURITY`, `README` y `AGENTS.md`, con `remove`/alias también en `APPFLOW`; históricos y columnas «Antes» intactos. Primera release **target declarada `0.1.0-beta.7`**, no publicada: sin tag, Release, PyPI ni push; `just ci`/`just coverage` siguen pendientes de corrida local autorizada por el dueño | Fisherk2 (orden) + subagente (documentación) + subagentes (código) | Fisherk2 (orden) |
| 2026-12-03 | Orden del dueño: endurecimiento de secretos en el payload — espejo `shell` de las 3 reglas `read` sobre `.tepochcalli/tepochcalli.toml` (ADR-021), para que los 5 agentes no puedan leer la config con `api_key` mediante `cat`/terminal. 5 reglas globales nuevas detrás de `* ./.env.example allow` y antes de `* .npmrc`: deny de la ruta, deny de `./`, deny del backup `.tepochcalli-backup-*/**/`, y los dos allow del `.example` al final (last-match-wins). Recuento global 316→321; TDD RED (6+1 fallos) a GREEN (`just python-test-file payload_permissions` 138 passed; `opencode_payload_registration` 2 passed). Sin ADR nuevo, sin commit, tag, Release ni PyPI | Fisherk2 (orden) + subagente (seguridad) | Fisherk2 (orden) |

Estado `frozen`: instantánea congelada de `docs/UH.md` (345 líneas) por orden de Fisherk2; §2 conserva el texto original y §4 fue resumido el 2026-11-25 conservando los 10 IDs de decisión.
Adenda 2026-11-19: formalización vía [ADR-014](adr/adr-014-distribucion-uvx-pypi.md)/[ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) *Accepted* y enmiendas *Accepted* de `spec-installer-wizard`/`spec-embeddings`.
Adenda 2026-11-20: edge cases R-offline-1..4 en US-H6/H7/H9, decisión D-009 y [ADR-016](adr/adr-016-resiliencia-offline-y-rollback.md), aprobados sin reescribir la instantánea.
Citas con número de línea retiradas a anclas de este fichero; el contenido es el mismo, solo cambia el contenedor.

Adenda 2026-12-01: split de §2–§6 a `docs/backlog/` (§7 reescrita con la medición real; ver
tabla de índices arriba). Instantánea del dueño 2026-12-01 (flujo consola V-01…V-18 + bloque
`**Workflow**`) congelada íntegra en
`docs/backlog/wizard-cli-instantanea-dueno-2026-12-01.md`; notas anteriores intactas.
