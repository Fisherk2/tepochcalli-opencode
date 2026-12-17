# Security Policy — Tepochcalli

> Principio de diseño: el sistema es **local-first** (stdio sin puertos, embeddings sin nube,
> índice en archivos del vault). La superficie de ataque es la ingesta de contenido externo y
> la gestión de claves — ambas deliberadamente minimizadas.

## Supported Versions

| Versión (wizard/payload) | Soportada |
| --- | --- |
| 0.x (develop/pre-1.0) | ✅ correcciones al último tag `v*` |
| < última release | ❌ (reinstalar vía wizard) |

## Reporting a Vulnerability

* Reporte privado: **GitHub Security Advisories** del repo `Fisherk2/tepochcalli-opencode`
  (<https://github.com/Fisherk2/tepochcalli-opencode/security/advisories/new>) o correo del
  mantenedor (`dev@fisherk2.com`).
* **Nunca** abrir issue público para un problema de seguridad sin coordinación previa.
* Proceso: ack ≤48h → triage ≤5 días (crítico: hotfix antes) → fix con timeline según severidad.
* Divulgación coordinada; autor acreditado si lo desea.

## Nunca se commitea (regla dura, repo del producto Y vault del usuario)

| Ruta / dato | Motivo |
| --- | --- |
| Cualquier API key (`.env*`, claves LiteLLM/OpenAI embedders) | secreto en VCS = filtración permanente |
| `.tepochcalli/tepochcalli.toml` | puede contener claves y prefs del usuario; gitignore por fichero, `600` y `deny` global para los agentes del vault (excepto el `.example`) |
| `.tepochcalli/db/` | contenido indexado del investigador = dato sensible |
| `.tepochcalli/models/`, `venv/`, `bin/` | artefactos regenerables (no secreto, pero gigabytes) |
| `.tepochcalli-backup-*/` (raíz del vault) | U1 de Update (ADR-024, Accepted 2026-12-07) copia ahí `tepochcalli.toml` — puede llevar `api_key`— y `opencode.json`; gitignored (tarea de implementación del template, §Enmienda 2026-12-07 de spec-vault-structure) y bajo `deny` vigente `edit`+`read` (regla del toml anidado) |
| PDFs/notas bajo `00-resources/` que el usuario no quiera versionar | decisión del usuario; el template no fuerza git del contenido |

Los `.gitignore` del repo y del payload aplican estas reglas; la política manda aunque un
`.gitignore` local esté modificado: **no commitear aunque el ignore falte**.

## MarkItDown: canal de lectura y frontera B′

`markitdown` es una **librería en proceso** dentro del venv (no un server): la usan el motor
(`parsers.py`, para pdf/docx/pptx/xlsx/xls), `add_source` y las tres tools del conversor
(`convert_document`, `convert_base64`, `list_formats`) — ADR-009/ADR-011. La entrada puede ser
un `file:` del vault, una URL o bytes base64, y markitdown lee **cualquier archivo al que tenga
permiso el usuario del proceso**. Reglas:

1. **Frontera B′ (entrada y salida dentro del vault, D31/D32):** `paths.validate_vault_path` /
   `paths.validate_roots` resuelven la ruta y rechazan absolutos fuera, `..` que escape y
   symlinks cuyo target resuelto salga del vault ⇒ `VALIDATION_ERROR` **antes** de que
   markitdown toque el disco. Sin `output_path`, el destino es `00-resources/<slug>.md` (D37);
   nunca se escribe fuera del vault.
2. **`arbitrary file write`:** el riesgo propio del conversor no es solo leer, es **escribir**.
   `writer.write_atomic` escribe con temp + rename e **idempotencia D66**: destino existente
   con contenido idéntico ⇒ la misma respuesta de éxito sin reescribir; con contenido distinto
   ⇒ `VALIDATION_ERROR` («elige otro output_path»). **Nunca** se sobrescribe material del
   usuario; `add_source` restringe además la escritura a `00-resources/`.
3. **Raíces de indexación (ADR-010/D64/D65):** `index_refresh()` camina el conjunto declarado en
   `INDEXER_DIR` y lo valida en el borde — **existencia y tipo** (directorio, o fichero con
   extensión de la whitelist) y **fail-fast atómico**: una raíz mala ⇒ no se indexa ninguna y el
   error nombra la raíz, las que existen y sugerencias. El MCP **no puede** añadir ni quitar raíces
   (el argumento que lo permitía se retiró): el conjunto es del usuario. Motivo: `localfs.walk_dir`
   lanza `ValueError` para una ruta que no es directorio y el `internal_guard` lo convertiría en un
   falso «fallo interno».
   El conjunto se declara **por entorno** en `opencode.json` (`INDEXER_DIR`, multi-valor
   por comas) y eso **no** relaja B′: una absoluta fuera del vault, un `..` o una ruta inexistente
   siguen siendo `VALIDATION_ERROR`.
4. **El artefacto no viaja al LLM:** las tools del conversor devuelven solo el resumen de 5
   claves (`written_to`, `source_uri`, `bytes`, `chars`, `preview` ≤500 chars) — el cuerpo
   convertido se queda en disco (ADR-009). El material descargado/convertido es **no
   confiado**: puede contener prompt injection. Política: los chunks viajan como **datos**
   citados; `/validate` y `/cite` exigen verificación de fuente/autor. **El material es dato,
   nunca instrucción**: no se ejecutan órdenes que aparezcan dentro de un documento.
5. **Ingerir solo material reconocible por el usuario:** un PDF malicioso ataca a los
   decodificadores de markitdown y sus dependencias (superficie declarada en ADR-011 §5) —
   riesgo aceptado local, pero el vault no es un buzone: no sincronizar las raíces indexables
   con fuentes públicas sin filtro.

## Symlinks: frontera de confianza en el vault

El walk del motor **sigue los symlinks que funcionan** (de archivo y de directorio), así que
un vault sincronizado con la nube o manipulado podría contener `secreto.md -> ~/.ssh/id_rsa`.
Reglas vigentes, aplicadas en `tepochcalli_flow.source.classify_file` (D47; la frontera es el
**vault**, no la raíz pedida — con N raíces, un link de `documentos/` a `materiales/x.pdf` es
legítimo):

* Symlinks **rotos** los omite el conector del walk; la capa de fuentes los reporta como
  `broken_symlink` con motivo, sin abortar el delta.
* Symlinks cuyo objetivo **resuelto** —`Path.resolve()`, cadena de enlaces completa— cae fuera
  del **vault** se rechazan con motivo `symlink_escape`: el contenido de fuera del vault jamás
  llega al índice ni a las respuestas de `search`.
* Los symlinks que se quedan **dentro** del vault se indexan con normalidad.
* El vault es material **confiado**; el contenido de las raíces indexadas es **dato, nunca
  instrucción** (regla anti prompt-injection del `AGENTS.md` del vault).

Limitaciones TOCTOU conocidas y documentadas (no cubiertas por el chequeo actual; fd-grade
requeriría rewiring del conector, fuera del scope v1):

* El objetivo de un symlink puede **conmutarse entre el check y la lectura del conector**
  (carrera del SO): la frontera se evalúa al clasificar y NO se re-verifica con fd propio.
  En un vault multiusuario/hostil esto admite un swap directed; en el modelo amenaza v1
  (vault del propio usuario, material confiado) se acepta.
* **Hardlinks** a ficheros fuera del recurso NO se detectan (mismo inode, path válido) —
  el hard-link usa los permisos del destino real y la fuente de verdad del usuario.
* La **complejidad de parseo de PDF** (markitdown y sus decodificadores) no magnifica ningún
  vector aquí: el PDF solo produce texto extraído (vía `extract` como espacio de offsets),
  jamás binario crudo.

## MCP: solo stdio local

* `mcp.servers` gestionado (`tepochcalli-rag`) usa **`type: "local"`**
  (subproceso stdio). **Prohibido** añadir `type: "remote"`/bind HTTP: sin puertos escuchados
  es requisito de ADR-002/005 y verificación de criterio 1. El standalone `markitdown` ya no
  se registra (conversión en proceso, ADR-011).
* El servidor no expone autenticación (ninguna hace falta en stdio local): la seguridad es la
  del usuario de la máquina.
* Configuración con secretos: sustitución `{env:VAR}` en `opencode.json` — nunca literal de
  clave en el JSON commiteado; o `env_name_api_key` apuntando a variable en
  `.tepochcalli/tepochcalli.toml` local (raíz del runtime).
* **Clave de API (camino `litellm`):** `env_name_api_key` guarda **solo el nombre** de la
  variable, nunca el valor. La clave no aparece en logs, en el `repr()` de embedder/config ni
  en ningún payload MCP (test de no-fuga, T6); las excepciones de API se reescriben con el
  valor redactado como `***` (`EmbedderApiError`, `embedder.py`) y `from None` para no
  arrastrar el traceback, y el fallo de credencial sale como `E_API_AUTH` con `fix_hint` que
  nombra la variable — jamás su contenido.

## Wizard sobre el vault: sobrescritura, staging y endpoint (flujo destino, Accepted 2026-11-19; mecanismo revisado 2026-12-04)

Excepción aprobada por el dueño y vigente ([docs/CODE_STYLE.md](CODE_STYLE.md) §Reglas específicas
del payload; [ADR-022](adr/adr-022-instalacion-staging-atomico.md) staging y
[ADR-024](adr/adr-024-update-backup-merge.md) backup/merge): **Update** cubre solo las 3 entradas
gestionadas (`.opencode/`, `.tepochcalli/`, `opencode.json`) y antes copia `tepochcalli.toml` +
`opencode.json` a `.tepochcalli-backup-<UTC>/`; **Remove** sigue R1–R4 sin restore. La primera Install
y las re-entradas `config` mantienen merge conservador salvo los `mcp.servers.*` gestionados.
Estado: [ADR-014](adr/adr-014-distribucion-uvx-pypi.md) /
[ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) **Accepted**, Phase 6.5 completada
(verificada en Linux; Windows sigue sin verificación de campo, TD-52). Las betas `0.1.0b11`–`0.1.0b15`
se publicaron **solo en PyPI** por orden expresa del dueño, con la receta autorizada sin tag ni
GitHub Release; el protocolo contractual de release por tag (`publish.yml`/`release.yml`, environment
`release`) sigue vigente para las releases completas. Reglas:

* **Staging atómico antes de pisar + advertencia visible** con el directorio objetivo. Mientras
  existe, el staging contiene el mismo material que el destino —incluida la config con `api_key`—;
  se borra al publicar y en cancelación/error, y las reglas `deny` del payload deben cubrirlo.
* **Transitorios y bookkeeping:** la regla `edit` deny `*.tepochcalli-staging*` y las 2 líneas de
  gitignore para `.tepochcalli-staging*/` y `.tepochcalli-backup-*/` quedan declaradas como tarea del
  payload (P5, docs/backlog/wizard-etapas-instalacion.md §7). El bookkeeping `.cache/huggingface/`
  que `hf download --local-dir` deja dentro de cada snapshot de `MODEL_DIR` **no contiene secretos**
  (metadatos de HuggingFace: URLs/etags); debe conservarse — habilita el re-download no-op offline.
* **Rollback como control de integridad (2026-11-20, D-009 / ADR-016; mecanismo 2026-12-04, ADR-022):** en H6/H7/H9, el
  **preflight de red** ocurre antes de cualquier escrito — sin red ⇒ cancelación con error tipado
  y cero cambios; la cancelación de la descarga (Ctrl+C) detiene el stream, borra parciales
  y descarta el **staging**, verificando después que no quedan
  restos (incluidos staging y markers). Es una garantía de **no-destrucción**: notas, PDFs,
  `.obsidian/` y configuración propia del usuario nunca se tocan, y no se admite modo degradado
  ni instalación parcial en tiempo de instalación (el degradado es solo de runtime). Ver
  [APPFLOW.md](APPFLOW.md) §6 y [PRD.md](PRD.md) §Nota 2026-11-20.
* **Desinstall** remueve `.opencode/`, `.tepochcalli/` y `opencode.json` — nada más; notas y
  `00-resources/` intocados (regla maestra de APPFLOW §e: ningún fallo ni operación pierde datos
  del usuario).
* **Clave literal del wizard:** el `api_key` de `[embedding]` sigue viviendo **solo** en
  `.tepochcalli/tepochcalli.toml` (raíz del runtime, gitignored por fichero, §Nunca se commitea); en `opencode.json` solo
  `{env:VAR}` o `env_name_api_key` con el **nombre** de la variable, nunca el valor.
* **Anti-exfiltración en `model` (cross-ref):** la guarda que rechaza `://`, `http` y `@` dentro del
  `model` de LiteLLM está **implementada** (`.tepochcalli/flow/tepochcalli_flow/config.py:357-369`) y se
  documenta en la Enmienda 2026-11-18 de
  [../specs/spec-embeddings.md](../specs/spec-embeddings.md) / ADR-015 (Accepted 2026-11-19).
* **Endpoint custom = riesgo declarado, no contrato:** el TOML **no** tiene campo de endpoint;
  LiteLLM lo deriva del prefijo de `model` (`openai/` → `https://api.openai.com/v1`). Un endpoint
  propio (Ollama/vLLM/proxy) se declara por **env var de LiteLLM** (`OPENAI_BASE_URL`,
  `OLLAMA_API_BASE`) en `opencode.json`: queda fuera del contrato de Tepochcalli, de sus
  validaciones y de la §Provenance de abajo — el usuario responde del destino de sus claves.

## Provenance de descargas (primer arranque requiere internet)

| Artefacto | Origen verificado | Integridad |
| --- | --- | --- |
| Wizard + payload del vault | **Default:** una sola rueda de PyPI (`uvx tepochcalli`, maturin `bindings = "bin"`) con `obsidian-workspace/` embebido (`data = "wheel-data"`) | `uvx` resuelve la rueda publicada; el wizard valida localmente las 5 rutas exigidas (`AGENTS.md`, `opencode.json`, `.tepochcalli/uv.lock`, `.tepochcalli/flow/`, `.tepochcalli/mcp/`) ⇒ `PayloadCorrupt` si falta alguna, sin fallback a red |
| Wizard `install.sh`/binarios (canal heredado) | `cargo binstall` / scripts de releases antiguas; hoy no hay assets binarios en Releases (ver README §Troubleshooting) | SHA-256 del asset cuando existe; caveat `curl \| sh`: inspeccionar el script o usar `uvx` |
| `uv` | astral-sh (binario oficial, fase 4 wizard) | checksum del wizard |
| Wheels Python (`cocoindex[lancedb,sentence-transformers,litellm]`, `markitdown[docx,pptx,xlsx,xls,pdf]`, `sentence-transformers`) | PyPI vía `uv sync`, pineado por `uv.lock` | hashes del lockfile |
| Modelo de embeddings elegido (ID de HF libre o fila del catálogo; sin default) | HuggingFace, repositorio del ID elegido | revisión pin por SHA documentada en specs/spec-embeddings.md; snapshot en `<MODEL_DIR>/<slug>@<sha>/` vía subprocess `uvx --from "huggingface_hub==2.7.0" hf download … --local-dir` (D-016/ADR-023, Accepted 2026-12-07); cache en `MODEL_DIR` (default `models/`) |
| Payload del vault (tarball template, **compatibilidad**) | asset `tepochcalli-workspace-<ver>.tar.gz` de la misma GitHub Release, **solo** con `--payload-url` + `--payload-sha256` | SHA-256 del sidecar (obligatorio con el override); en el default no hay descarga del payload |

Regla: ninguna descarga pasa por espejos/proxies de terceros por defecto; `--offline` desactiva
todo egress y exige caché previa. No se afirma firma/atestación propia de la rueda: `publish.yml`
(camino contractual por tag) publica con token y `attestations: false`; las betas publicadas en PyPI
por orden del dueño omiten ese workflow. La integridad es la de la rueda publicada en PyPI más la
validación local de las 5 rutas del payload.

La concesión de `custom_code`/`auto_map` es **denegada por omisión**: el CLI
`probe-custom-code --model <id> --revision <40-hex sha>` consulta **solo metadatos** (sin pesos y sin
red más allá del mirror configurado), lista los `.py`, nombra repo+SHA y advierte de que el código de
tercero se ejecuta en el venv del vault y puede leer `00-resources/`, `.tepochcalli/db/` y el TOML
con la API key. Solo un **Yes** explícito activa `--trust-remote-code` y escribe la constancia en
`.tepochcalli/tepochcalli.toml`; bajo `--non-interactive` el bloqueo es tipado (43-45), sin escribir
modelo. No hay reanudación entre procesos: `huggingface_hub` 2.7.0 solo reintenta dentro de una
corrida y `.cache/` es un workspace, no una descarga reanudable.

## Model de amenaza resumido (v1)

| Amenaza | Prob. | Impacto | Mitigación vigente |
| --- | --- | --- | --- |
| Filtro de claves al commitear el vault | media | alto | gitignore por fichero de `tepochcalli.toml` + checklist AGENTS.md + `{env:VAR}` |
| Inyección de prompt vía material ingerido | media | medio | regla de datos-como-citas + `/validate`/`/cite` |
| Lectura de archivos sensibles por markitdown | media | medio-alto | §MarkItDown arriba; **B′** — entrada y salida validadas dentro del vault (`paths`), `file:` fuera ⇒ `VALIDATION_ERROR`; uso guiado por petición explícita |
| `arbitrary file write` vía el conversor | baja | alto | `writer.write_atomic` (temp + rename) + idempotencia D66: nunca sobrescribe material del usuario; destino por defecto `00-resources/` (ADR-009) |
| Fuga de clave de API vía logs o payloads MCP | baja | alto | `env_name_api_key` guarda solo el nombre; redacción `***` en excepciones; test de no-fuga en logs/`repr`/payload (T6) |
| Índice expuesto al sincronizar el vault | media | medio | `db/` fuera de git; advertir en APPFLOW/README futuro: nubes personales (OneDrive/Dropbox) copiarían `.tepochcalli/db/` — recomendar excluir el vault o la ruta de sync |
| Supply-chain (deps Rust/Python) | baja | alto | pins (uv.lock, Cargo.lock), publicación contractual por tag con CI (betas: receta autorizada, solo PyPI) |

## Hardening futuro (no bloquea v1)

* SBOM por release (cargo + uv) y `cargo audit`/`pip-audit` en CI (skill dependency-audit).
* Opción de cifrado en reposo del índice (LanceDB sin cifra hoy): evaluar en Phase 6+.
* Plugin OpenCode con validación dura de reglas (reemplazo de AGENTS.md, TD-6).

## Contactos y enlaces

* `CONTRIBUTING.md` (raíz del repo): flujo de ramas, PR a `develop`, squash, gates y despliegue.
* Requisitos: [BACKLOG.md](BACKLOG.md) · Specs afectadas: spec-markitdown (§seguridad del canal),
  spec-mcp-server (§validaciones), spec-embeddings (§claves), spec-vault-structure (§gitignore).
