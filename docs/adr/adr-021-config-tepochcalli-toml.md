# ADR-021: Config del usuario en la raíz del runtime — `.tepochcalli/tepochcalli.toml` y adiós `config/`

* **Status:** Accepted 2026-12-01 — el FTR lo concedió el dueño el 2026-12-01; la ubicación y el
  régimen de la clave (D-013) quedan **refrendados**, incluido el registro de la concesión
  `trust_remote_code` que exige [ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.4 (patrón:
  ADR-014/015 nacieron *Proposed* el 2026-11-18 y quedaron *Accepted* el 2026-11-19)
  · **Puntero:** la `## Enmienda 2026-12-02 (Accepted) — cierre C7` al final refrenda el gitignore
  por fichero, el `deny` global y la **sin migración ni aviso** de la ruta vieja, sin reescribir
  §4.1/§4.3.
* **Date:** 2026-12-01
* **Decision Makers:** Fisherk2 (dueño; orden 2026-12-01 y decisión D-013 en
  docs/backlog/decisiones.md); Arquitecto (redacción)
* **Consulted:** `crates/tepochcalli/src/application/embedder_config.rs:16,78,95` (únicos creadores de
  `config/`) · `Justfile:416,492-494` (staging y guardas de la rueda) ·
  `crates/tepochcalli/src/application/maintenance.rs:54-59,275,310,324` ·
  `tests/unit/test_payload_permissions.py:50-51,206` y `obsidian-workspace/opencode.json:1506` ·
  [ADR-011](adr-011-politica-dependencias-dos-librerias.md) (payload) · docs/SECURITY.md §tabla de
  artefactos · [ADR-012](adr-012-formato-payload-revisado.md) (formato del payload)
* **Informed:** mantenedores de `specs/spec-vault-structure.md`, `specs/spec-embeddings.md`,
  `specs/spec-mcp-server.md`; autor de `specs/spec-payload-permissions.md` (regla `deny` global — ese
  fichero NO lo toca este lote)
* **Traceability:** [spec-vault-structure](../../specs/spec-vault-structure.md) §Enmienda 2026-12-01 ·
  [spec-embeddings](../../specs/spec-embeddings.md) §Enmienda 2026-12-01 ·
  [spec-mcp-server](../../specs/spec-mcp-server.md) §Enmienda 2026-12-01 ·
  [ADR-019](adr-019-asistente-cli-consola.md) y [ADR-020](adr-020-catalogo-embedders-sin-default.md)
  (hermanas del mismo lote) · docs/backlog/decisiones.md §4 (D-013)

> **Nota de alcance:** este ADR **REEMPLAZA la ubicación** de `tepochcalli.toml` dentro del layout D2
> de [spec-vault-structure](../../specs/spec-vault-structure.md) y del §Estructura de
> `tepochcalli.toml` (config/) de [spec-embeddings](../../specs/spec-embeddings.md). **No reabre**
> ninguna de las decisiones D1-D8: el contenido del toml (`[embedding]`, `[chunking]`), su papel de
> config única y `provider`/`model`/`revision`/`device`/`api_key` son los de ADR-007/ADR-015/ADR-020.
> ADRs *Accepted* intocados; el `AGENTS.md` raíz, SPEC.md y `docs/SECURITY.md` ya referencian la ruta
> nueva por otro agente.

## 1. Context and Problem Statement

`tepochcalli.toml` guarda la configuración que el dueño quiere **ver y editar** —proveedor, modelo,
`revision`, `device` y, en el modo API, la **clave del proveedor** (`api_key` en claro, decisión
explícita de D-013)— y vive en `<vault>/.tepochcalli/config/tepochcalli.toml`. Un subdirectorio con un
solo fichero añade profundidad sin añadir significado: la V-12 tiene que decir «tu secret queda en
[directorio donde está la config]» y la respuesta honesta hoy es una ruta de dos niveles dentro de una
carpeta oculta.

Verificado en el árbol (2026-12-01): **`config/` solo alojaba ese fichero**. Los únicos creadores del
directorio son `application/embedder_config.rs:16` (constante `CONFIG_DIR = "config"`), `:78`
(`create_dir_all`) y `:95` (`config_path`); en la capa Python el camino lo fija
`flow/tepochcalli_flow/config.py:42` (`CONFIG_RELPATH`). La aparición de `"config"` en
`mcp/tepochcalli_mcp/tools/rag_status.py:161` es un **campo JSON** del reporte (`config.path` vale
`CONFIG_RELPATH.as_posix()`), no una ruta de directorio.

Mover la ruta, sin embargo, toca cuatro superficies que hoy **confían en ella**: el empaquetado de la
rueda PyPI, el backup de Remove, el modelo de permisos del vault y la plantilla de credenciales. Cada
una se cierra abajo con un requisito verificable.

## 2. Decision Drivers

* **Visibilidad y editabilidad:** el usuario abre `.tepochcalli/` (ya la conoce por `models/`, `db/`) y
  ve su config; nada de cavar un subdirectorio.
* **Una ruta, tres capas:** el mismo literal lo consumen el wizard (Rust), el flow y el MCP (Python) —
  tiene que seguir siendo una sola constante por capa, verificable cross-capa.
* **No fuga a PyPI:** el staging de la rueda es `git ls-files -z -- obsidian-workspace` (`Justfile:416`);
  lo que deje de estar ignorado **viaja publicado**.
* **No pérdida de la clave:** Remove hace backup de lo irreemplazable; si la ruta cambia y el scope no,
  la clave se queda sin copia (y sin aviso).
* **No lectura por los agentes:** hoy `read * allow` (`obsidian-workspace/opencode.json:1506`) permite a
  los 5 agentes leer el fichero — GAP declarado mientras no había secreto; con `api_key` en claro deja
  de ser inocuo.
* **Cero re-diseño:** no se cambian claves ni semántica del toml; se cambia dónde vive.

## 3. Considered Options

* **Option A — dejarlo en `config/` y reforzar el gitignore:** cero movimiento, más profundidad.
* **Option B — mover a `.tepochcalli/tepochcalli.toml` y conservar `config/` vacío:** compatibilidad con
  vaults instalados.
* **Option C — mover a `.tepochcalli/tepochcalli.toml` y eliminar `config/` del layout (elegida).**

## 4. Decision Outcome

**Chosen option: C**, porque `config/` no es un contenedor con semántica: solo alojaba este fichero.
Conservarlo (B) dejaría un directorio vacío que Obsidian muestra como residuo (el propio comentario de
`embedder_config.rs:74` ya se queja de ver residuos del config dir en el vault) y obligaría a mantener
dos rutas válidas; la A no resuelve el problema que motivó el cambio.

### 4.1 Requisitos verificables que cierran los riesgos

| # | Riesgo | Requisito verificable (gate) |
| --- | --- | --- |
| a | **Fuga a PyPI** (el staging es `git ls-files -z -- obsidian-workspace`, `Justfile:416`) | La guarda `forbidden` del recipe de la rueda (`Justfile:492-494`) compara con **`grep -qF` (substring)**, así que una regla ingenua `.tepochcalli/tepochcalli.toml` cazaría también `tepochcalli.toml.example` — que es **legítimo, está trackeado y viaja** en la rueda. Exigido: **anclaje exacto de ruta** (match de la entrada completa `<prefix>/.tepochcalli/tepochcalli.toml`, no substring) y **un verificador que pruebe las dos cosas**: que la ruta real está ausente de la rueda **y** que `tepochcalli.toml.example` sigue presente. Un gate que solo falla si encuentra algo no detecta haber excluido de más. |
| b | **Backup de Remove** | `UNINSTALL_BACKUP_SCOPES` (`maintenance.rs:54-59`) hoy incluye `.tepochcalli/config`; pasa a incluir `.tepochcalli/tepochcalli.toml` (el directorio ya no existe). Idem los tres mensajes «contiene `.tepochcalli/config/`, posible API key» (`maintenance.rs:275,310,324`) y el de CLI (`commands.rs:289`). Exigido: test que instale, escriba una clave ficticia, ejecute Remove y **asoerte que el backup contiene el fichero con la clave** y que el texto del panel nombra la ruta nueva. |
| c | **Permisos del vault** | `tests/unit/test_payload_permissions.py:50-51,206-208` documentan como **GAP declarado** que los 5 agentes leen la config por la regla global `read * allow` (`obsidian-workspace/opencode.json:1506`). Con `api_key` en claro eso ya no es inocuo. **Cerrado como especificación el 2026-12-01:** el `deny` sobre `.tepochcalli/tepochcalli.toml`, su hermana para el backup `.tepochcalli-backup-*/**/tepochcalli.toml` (que copia la clave, `maintenance.rs:61`) y la excepción `tepochcalli.toml.example` están escritos en [spec-payload-permissions](../../specs/spec-payload-permissions.md) §Enmienda 2026-12-01 (Accepted 2026-12-01), con el cambio de aserto del test. **Aplicación real en S7**, autorizado por el dueño el 2026-12-01 (cierra **TD-75**, `docs/TECH_DEBT.md:97`). |
| d | **Plantilla de credenciales** | `obsidian-workspace/.tepochcalli/tepochcalli.toml.example` instruye hoy `mkdir -p config && cp … config/tepochcalli.toml` y documenta `api_key` en claro: **queda obsoleta**. Autorizado por el dueño el 2026-12-01 solo para **ESPECIFICAR** su reescritura (no para editar el payload en este lote). Requisitos de la nueva plantilla: copiar a `.tepochcalli/tepochcalli.toml` (sin `mkdir`), aviso de `chmod 600`/`icacls` equivalente, y recordatorio de que **el fichero real nunca se commitea**. Cambiar la plantilla activa la puerta de `## Security` del AGENTS.md (aviso + visto bueno). |
| e | **Permisos e ignorancia** | El fichero real se escribe con permisos privados (`set_user_private`, ya usado hoy en `embedder_config.rs:81` vía `application/installer.rs:310`) ⇒ `600` en Unix; en Windows, el equivalente del ACL actual. El gitignore pasa de **directorio** a **por fichero** en las dos capas: raíz `.gitignore:221-225` y payload `obsidian-workspace/.gitignore:22-26` (la regla `.tepochcalli/config/` se sustituye por `.tepochcalli/tepochcalli.toml`). |
| f | **Contrato MCP visible** | `rag_status.config.path` devuelve literalmente `CONFIG_RELPATH.as_posix()` (`tools/rag_status.py:159-162`); al cambiar la constante cambia la respuesta del wire. Exigido: contract test actualizado del campo `path` y spec actualizada (ver enmienda en spec-mcp-server). |

| g | **Constancia de `trust_remote_code`** | El toml pasa a ser también el registro de la concesión de código de tercero ([ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.4, decidido el 2026-12-01): `[embedding] trust_remote_code = true` se escribe **solo** tras advertencia + confirmación explícita, siempre con `revision` SHA de 40 hex. Exigido: la re-entrada `config embedder` y `rag_status` **reportan** la bandera (nunca la asumen), y la regla `deny` del vault (c) cubre el fichero entero — la bandera no es un secreto, pero su presencia explica al usuario por qué el modelo carga código ajeno. |

### 4.2 Confirmación

* **Demoable dentro del presupuesto de 7 tajadas de
  [ADR-019](adr-019-asistente-cli-consola.md) §4.4:** este ADR ocupa la **tajada 7** (config en la raíz
  y `remove` canónico) y aporta la mitad Python de la **tajada 6** (la constancia `trust_remote_code`
  vive en este fichero). Cortes internos demoables por separado: (1) constante y escritura con `600`;
  (2) lectura del flow/MCP (`rag_status.config.path` nuevo, `search` intacto); (3) Remove/rollback
  (backup y mensajes); (4) guardas de la rueda y gitignore por fichero; (5) regla `deny` del payload con
  su test de permisos.
* **Criterios medibles:** cero usos de la ruta vieja **como destino de escritura o de lectura de
  config** — la ruta vieja solo se nombra en §4.3 como historial, **sin aviso** (Enmienda 2026-12-02); el verificador de la rueda
  prueba la ausencia del fichero real **y** la presencia del `.example`; `git check-ignore -v
  <vault>/.tepochcalli/tepochcalli.toml` responde con la regla de fichero en las dos capas; ningún
  `.gitignore` sigue ignorando `.tepochcalli/config/`; dos instalaciones sucesivas no dejan `config/`
  vacío en el vault; el test de permisos aserta `deny` en la config y en el backup, `allow` en el `.example`.

### 4.3 Sin migración de vaults con `config/` — decidido por el dueño el 2026-12-01

No hay `tepochcalli config --migrate` ni movimiento automático del fichero. Si existe
`.tepochcalli/config/tepochcalli.toml` y **no** existe `.tepochcalli/tepochcalli.toml`, el wizard:

1. **detecta** la ruta vieja y **avisa** con panel tipado (nombra ambas rutas y que la config no se
   mueve sola);
2. **pide re-entrada** en `tepochcalli config embedder` para escribir la config en la raíz;
3. **no escribe, no borra y no copia** el fichero viejo: el vault queda exactamente como estaba, sin
   `.tepochcalli/tepochcalli.toml` nuevo y sin `config/` tocado.

Motivo declarado: mover un fichero que puede contener `api_key` sin intervención del usuario mezcla dos
responsabilidades (ruta y credencial) en un paso no auditable; con `0.1.0-beta` en curso, el aviso con
re-entrada es más barato que un migrador que haya que mantener y testear.

Criterio de aceptación (S7): fixture con solo la ruta vieja ⇒ el wizard termina con el aviso tipado, **cero
escrituras** y el fichero viejo byte-idéntico; fixture con ambas ⇒ usa la nueva y no escribe la vieja;
fixture sin ninguna ⇒ comportamiento normal de F6 (V-11/V-12 escriben la raíz con `600`).

> **Enmienda 2026-12-02 (Accepted) — prevalece sobre el paso 1 y sobre el criterio de aceptación de
> esta §4.3:** decisión del dueño: **sin aviso** de config vieja, porque **no hay versión estable
> publicada**. No existe migración ni `tepochcalli config --migrate`; el texto de arriba que pedía
> «avisar / aviso tipado» queda como historial y no se aplica. La comprobación que sigue es solo que
> el fichero viejo queda byte-idéntico y no se escribe la ruta nueva.

## 5. Pros and Cons of the Options

### Option C — mover y eliminar `config/` (elegida)

* ✅ **Pros:** el usuario ve su config; una sola ruta por capa; desaparece un directorio sin contenido
  adicional; el gitignore por fichero es más estrecho que el de directorio.
* ⚠️ **Cons:** rompe compatibilidad con vaults ya instalados que tengan `config/tepochcalli.toml`
  (requiere migración o lectura de ambas rutas durante una versión); toca la frontera del contrato MCP
  (`rag_status.config.path`) y la política de permisos del payload.
* ⚖️ **Neutral:** la clave pasa a estar en claro en una ruta más visible: el `deny` (c) deja de ser
  opcional.

### Option A — dejarlo y reforzar el gitignore

* ✅ **Pros:** cero cambios de código ni de contrato; cero riesgo de fuga por olvido de una ruta.
* ⚠️ **Cons:** no resuelve la motivación (visibilidad); un `config/` con un fichero sigue siendo
  profundidad sin semántica.
* ⚖️ **Neutral:** es el estatus quo; mantiene el GAP de permisos igual de inocuo (sin clave en claro no
  molesta, con clave sí).

### Option B — mover y conservar `config/`

* ✅ **Pros:** tolerancia a vaults antiguos sin reescribir el lector.
* ⚠️ **Cons:** dos rutas válidas indefinidamente (la peor propiedad para un instalador idempotente) y
  un directorio vacío visible en Obsidian.
* ⚖️ **Neutral:** la tolerancia se puede lograr con una migración puntual (C + lectura de la ruta vieja
  una vez), sin conservar el layout.

## 6. Consequences

* ✅ **Positives:** la config del embedder es editable sin conocer el layout interno; el layout D2 se
  simplifica a `flow/ mcp/ db/ models/ venv/ bin/ + pyproject.toml + tepochcalli.toml`; gitignore y
  backup pasan a nombrar ficheros, no contenedores, que es lo que realmente importa para una clave.
* ⚠️ **Negatives / Risks:** **mover la ruta sin actualizar la guarda `forbidden` de la rueda publica la
  clave del usuario en PyPI** (el riesgo duro de este ADR; mitigado por el requisito a, que exige
  verificador en los dos sentidos); los vaults instalados con `config/` quedan con un fichero huérfano
  hasta la migración; el contrato MCP cambia un valor de campo (aditivo en forma, no en tipo); la regla
  `deny` del payload abre un cambio en `obsidian-workspace/opencode.json` fuera del alcance de este lote.
* ⚖️ **Paradigm shifts:** `.tepochcalli/` deja de tener una zona de «config» separada: lo regenerable
  (`venv/`, `db/`, `models/`, `bin/`) y lo irreemplazable (`tepochcalli.toml`) se distinguen por fichero
  y no por carpeta — que es como ya lo trata el backup de Remove (D-008).

## 7. Related Decisions

* [ADR-020](adr-020-catalogo-embedders-sin-default.md) — hermana: define **qué** claves hay en el fichero
  (`revision` SHA obligatorio, `trust_remote_code` decidido el 2026-12-01 con su constancia, `api_key` en claro).
* [ADR-019](adr-019-asistente-cli-consola.md) — hermana: V-12/V-13 muestran la ruta nueva en consola.
* [ADR-012](adr-012-formato-payload-revisado.md) — formato del payload donde vive la plantilla de
  credenciales y las reglas de permisos.
* [ADR-014](adr-014-distribucion-uvx-pypi.md) — canal que empaqueta el payload: la guarda (a) vive en su
  recipe de `Justfile`.
* [ADR-004](adr-004-uv-venv-aislado.md) / [ADR-017](adr-017-instalacion-filesystem-agnostica.md) —
  intactos: `.tepochcalli/venv/` y `bin/uv` no cambian de sitio.
* docs/SECURITY.md — su tabla de artefactos (`config/` → `tepochcalli.toml`) la actualiza otro agente.

## 8. Compliance and Review

* **Success metrics:** 0 instalaciones que dejen `config/` en el vault; 0 claves en el árbol de la rueda
  publicado (verificador con caso positivo y negativo); `rag_status.config.path` = `.tepochcalli/tepochcalli.toml`
  en los contract tests; lectura de `api_key` **denegada** a los 5 agentes por regla global.
* **Next review date:** 2027-03-01
* **Revisit triggers:** si el toml acumula segunda sección de secretos (p. ej. `HF_TOKEN` persistido) ⇒
  reabrir si corresponde un fichero de credenciales aparte; si HF/uv exigen un segundo fichero de config
  del runtime ⇒ volver a Option B con reglas explícitas; si la migración de vaults antiguos se muestra
  frecuente ⇒ añadir `tepochcalli config --migrate`.

## Impacto verificado (2026-12-01)

Superficies enumeradas como **impacto**; nada se implementa en este lote (cero código).

| ruta:línea | qué hace | destino |
| --- | --- | --- |
| `crates/tepochcalli/src/application/embedder_config.rs:16` | `const CONFIG_DIR: &str = "config"` | muere (ya no hay directorio) |
| `crates/tepochcalli/src/application/embedder_config.rs:78` | `create_dir_all(vault/.tepochcalli/config)` en `write_config` | escribe en `.tepochcalli/` directamente |
| `crates/tepochcalli/src/application/embedder_config.rs:81` | `set_user_private(&tmp)` (definido en `application/installer.rs:310`) | se queda: mecanismo del `600` |
| `crates/tepochcalli/src/application/embedder_config.rs:95` | `config_path()` = `<vault>/.tepochcalli/config/tepochcalli.toml` | ruta nueva; sigue siendo la fuente única |
| `obsidian-workspace/.tepochcalli/flow/tepochcalli_flow/config.py:42,205` | `CONFIG_RELPATH` y su uso en `load_config` | literal nuevo; **única** definición cross-capa |
| `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/server.py:72,310` | importa `CONFIG_RELPATH`; lo usa en `config_valid()` | sin cambio de código (usa la constante) |
| `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/tools/rag_status.py:159-162` | `"config": {"path": CONFIG_RELPATH.as_posix(), …}` | valor del wire cambia (contract test + spec) |
| `obsidian-workspace/.tepochcalli/mcp/tepochcalli_mcp/tools/rag_status.py:161` | el campo JSON `config` (no una ruta) | queda como documentación de que `config/` no era dependencia |
| `crates/tepochcalli/src/application/rollback.rs:198,218,321,340-343` | snapshot/restore del fichero y asserts con la ruta vieja | ruta nueva en el journal y en los asserts |
| `crates/tepochcalli/src/cli/install_phases.rs:629-631` | fixture F6 que crea `.tepochcalli/config/` | fixture reescrita |
| `crates/tepochcalli/src/application/maintenance.rs:54-59,275,310,324` | `UNINSTALL_BACKUP_SCOPES` + 3 mensajes «posible API key» | scope y textos con la ruta nueva |
| `crates/tepochcalli/src/cli/commands.rs:289` | aviso de backup en `uninstall`/`remove` | texto con la ruta nueva |
| `Justfile:416` | staging `git ls-files -z -- obsidian-workspace` | unchanged (por eso la guarda importa) |
| `Justfile:492-494` | bucle `forbidden` con `grep -qF` (substring) | anclaje exacto + caso positivo/negativo |
| `.gitignore:221-225` | ignora `obsidian-workspace/.tepochcalli/config/` | regla **por fichero** |
| `obsidian-workspace/.gitignore:22-26` | ignora `.tepochcalli/config/` en el vault | regla **por fichero** |
| `obsidian-workspace/.tepochcalli/tepochcalli.toml.example` | plantilla trackeada: `mkdir -p config && cp …` y `api_key` | reescritura especificada (§4.1 d) |
| `obsidian-workspace/opencode.json:1506` | `read * allow` global (decide sobre la config) | + `deny` de la config, `deny` del backup, `allow` del `.example` — especificado en spec-payload-permissions §Enmienda 2026-12-01, aplicado en S7 |
| `docs/TECH_DEBT.md:97` | **TD-75**: GAP de permisos sobre la config con `api_key` | se cierra con esa regla y su cambio de aserto (S7) |
| `specs/spec-payload-permissions.md` §Enmienda 2026-12-01 | solo documentaba el GAP (`allow`) | especifica las 3 reglas del array global (config, backup, `.example`) y su prueba — aplicación en S7 |
| `tests/unit/test_payload_permissions.py:50-51,206-208` | GAP declarado (`allow`, no `ask`) | pasa a `deny` + probes del `.example` y del backup |
| `crates/tepochcalli/tests/{int_rollback_integrity,int_phase_f8_mcp_merge,e2e_failure_panel,e2e_install_atomicity,e2e_maintenance,e2e_desinstall_large_venv,int_failure_frame_contract,int_swap_external}.rs` | 15 ocurrencias de la ruta + 12 usos de `config_path()` (27 sitios, 8 ficheros) | reescritos con la ruta nueva |
| `tests/{e2e/verify_payload_install.py,unit/test_config.py,unit/test_mcp_rag_status_handler.py,integration/test_mcp_rag_status.py,unit/test_payload_permissions.py}` | 5 ficheros de tests Python referencian la ruta | reescritos con la ruta nueva |

## Preguntas abiertas — resueltas por el dueño

Resueltas por el dueño el 2026-12-01/02; **no queda ninguna pregunta abierta**. Ya están integradas
como decisión la ruta `.tepochcalli/tepochcalli.toml` con `api_key` en claro, `600` y gitignore por
fichero (D-013), la constancia `trust_remote_code` en este fichero
([ADR-020](adr-020-catalogo-embedders-sin-default.md) §4.4) y la regla `deny` del vault, especificada en
[spec-payload-permissions](../../specs/spec-payload-permissions.md) §Enmienda 2026-12-01 y aplicada en
S7 (cierra TD-75). El dueño cierra las dos restantes:

1. **Forma de la constancia `trust_remote_code`:** **registro por `id`+SHA** (p. ej.
   `[embedding.concesiones]`), **no un booleano único**, para que la concesión **no se herede entre
   modelos** en un swap con `--keep-previous`. La **denegación por omisión** y el **bloqueo bajo
   `--non-interactive`** quedan intactos.
2. **Config vieja:** **sin aviso**, porque **no hay versión estable publicada**. No existe migración
   ni `tepochcalli config --migrate`; esto corrige la redacción original de §4.3, que sí pedía avisar
   (ver la `Enmienda 2026-12-02 (Accepted)` de §4.3, que prevalece).

## Enmienda 2026-12-02 (Accepted) — cierre C7

**Status: Accepted 2026-12-02** — orden del dueño registrada en [CHANGELOG.md](../../CHANGELOG.md) (C7) y en
`docs/WORKFLOW.md` §Phase 6.12. El texto Accepted 2026-12-01 queda intacto: esta enmienda solo
refrenda tres puntos ya decididos y los da por cerrados en S7.

* **Gitignore por fichero:** la ruta real `.tepochcalli/tepochcalli.toml` se ignora en las dos capas
  (raíz del repo y payload) y **no viaja** en la rueda (`git ls-files -z -- obsidian-workspace`);
  el `tepochcalli.toml.example` trackeado **sí viaja** — verificador bidireccional. Permisos `600`
  en Unix (equivalente ACL en Windows).
* **`deny` global:** los 5 agentes del vault tienen **denegada** la lectura de la config y de su
  copia en el backup; el `.example` queda permitido (spec-payload-permissions §Enmienda 2026-12-01;
  cierra TD-75).
* **Sin migración ni aviso:** `.tepochcalli/config/` no se mueve, no se borra y no se copia; no
  existe `config --migrate`. Como no hay versión estable publicada, el texto de §4.3 que pedía
  «avisar» queda como historial: prevalecen su enmienda inline y §«Preguntas abiertas — resueltas».
* `0.1.0-beta.7` es **solo target declarado**: sin tag, Release, PyPI ni push.

## Enmienda 2026-12-04 (Accepted) — Remove sin backup de la config

**Status: Accepted 2026-12-04** — orden del dueño; decisión de fondo:
[ADR-022](adr-022-instalacion-staging-atomico.md). El **backup de Remove** que esta decisión pedía
para no perder la `api_key` (`UNINSTALL_BACKUP_SCOPES`, §b del plan de impacto) **desaparece**:
Remove borra directo, sin copia previa, y la config se va con el resto de `.tepochcalli/`. La
ubicación `.tepochcalli/tepochcalli.toml`, los permisos `600`, el gitignore por fichero y las reglas
`deny` del payload siguen vigentes; las reglas `deny` deben cubrir además
`.tepochcalli-staging/**` mientras exista.

---
*Formato: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
