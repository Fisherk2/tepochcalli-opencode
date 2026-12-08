# ADR-024: Backup de Update, merge Install con payload ganando y alcance de 3 entradas gestionadas (reemplazo parcial de ADR-022; sustituye la excepción de backup de H7 en CODE_STYLE)

* **Status:** Accepted 2026-12-07 — FTR del dueño concedido el 2026-12-07
* **Date:** 2026-12-07
* **Decision Makers:** Fisherk2 (dueño; respuestas Q3/Q4/P1/P4/P5 del cuestionario
  2026-12-07); docs-writer (redacción)
* **Consulted:** [wizard-etapas-instalacion](../backlog/wizard-etapas-instalacion.md) §5–§7 ·
  [ADR-022](adr-022-instalacion-staging-atomico.md) (staging atómico, base que se reemplaza en
  parte) · [ADR-023](adr-023-instalacion-por-etapas.md) (hermana: etapas I/U/C/D/R) ·
  [ADR-012](adr-012-formato-payload-revisado.md) (excepción de Update/Remove en
  `docs/CODE_STYLE.md` §Reglas específicas del payload) ·
  [Códice ADR-003 — atomic staging](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)
* **Informed:** autor del wizard (Rust), mantenedores de `specs/spec-installer-wizard.md`,
  `specs/spec-vault-structure.md`, `docs/CODE_STYLE.md`, `docs/SECURITY.md`, payload
  `obsidian-workspace/` (tarea de implementación: template `.gitignore` + regla `edit` deny)
* **Traceability:** [docs/BACKLOG.md](../BACKLOG.md) §8 (fila 2026-12-07) · `docs/backlog/decisiones.md`
  D-017 · enmiendas 2026-12-07 (Accepted) de `spec-installer-wizard` y `spec-vault-structure`

> **Nota de alcance:** este ADR es un **reemplazo parcial** de
> [ADR-022](adr-022-instalacion-staging-atomico.md), limitado a la ruta **Update**: reintroduce un
> **backup explícito** de los dos configs antes de pisarlos y reescribe su criterio de verificación
> «grep sin `tepochcalli-backup`». El **staging atómico** sigue siendo el mecanismo de publicación de
> Install/Update/Remove; **Install y Remove no ganan backup**; journal y `.bak` siguen vetados.
> También **sustituye la excepción de backup/alcance de H7** que `docs/CODE_STYLE.md`
> §Reglas específicas del payload arrastra desde la revisión 2026-12-04. ADR-022 queda *Accepted* y
> **no se re-edita**: recibe un párrafo «Enmienda de reemplazo (2026-12-07, Accepted)» al final.

## 1. Context and Problem Statement

ADR-022 dejó el Update sin red de seguridad: sobrescribe `.opencode/`, `.tepochcalli/`,
`.gitignore`, `opencode.json` y `AGENTS.md` sin copia previa, y Install aplica el mismo mecanismo con
regla de merge ambigua entre «merge conservador» (Q3) y «overwrite por entrada» (D-017, P1). El dueño
probó las betas y ordenó el 2026-12-07 (U1 de las nuevas etapas): backup de `tepochcalli.toml` +
`opencode.json` en la raíz del vault, alcance de Update reducido a las **3 entradas gestionadas** —
`AGENTS.md` y `.gitignore` salen del alcance — y regla de merge de Install decidida sin ambigüedad.

## 2. Decision Drivers

* **Reversibilidad barata donde el coste es alto:** los dos configs son pequeños (<10 s copiarlos) y
  son lo único que el usuario no puede regenerar (la `api_key` vive en el TOML, ADR-021).
* **No reabrir ADR-022 entero:** el staging atómico eliminó el journal y el backup de Remove por
  buenos motivos; lo que vuelve es un backup **acotado a Update y a 2 ficheros**, no el mecanismo viejo.
* **Atomicidad:** la unión de árboles del payload debe publicarse por el staging de ADR-022, no por
  copia in-place.

## 3. Considered Options

* **Option A (elegida):** backup solo en Update (U1) de `tepochcalli.toml` + `opencode.json`; Install
  y Remove sin backup propio; merge Install = unión de árboles con payload ganando en conflicto.
* **Option B:** backup universal en las tres operaciones — rechazada: contradice la economía de
  ADR-022 (Install parte de vault sin instalación; Remove duplicaría GB para borrar).
* **Option C:** skip-if-exists en Install (el usuario gana) — rechazada por P1: deja el vault con
  payload viejo tras un Update fallido de `opencode.json`.

## 4. Decision Outcome

**Chosen option: A** (respuestas Q3/Q4/P1/P4/P5 del dueño, 2026-12-07).

### 4.1 Update — backup U1 y alcance

* **U1 (`Backing up configurations…`):** copia `.tepochcalli/tepochcalli.toml` + `opencode.json` a
  **`.tepochcalli-backup-<UTC>/`** en la **raíz del vault**, gitignored. Las reglas `deny` de lectura
  del toml anidado ya existen en el payload (orden 2026-12-03: deny de
  `.tepochcalli-backup-*/**/`); la tarea pendiente es la regla `edit` deny sobre
  `*.tepochcalli-staging*` y las líneas del template `.gitignore` (TD-84).
* **U2 (`Updating configuration…`):** **refresh gestionado del TOML**: conserva `[embedding]` y
  `api_key` del usuario; actualiza `tepochcalli.toml.example` en el vault solo si el del payload
  cambió (el payload no porta el TOML real, solo `.example`). En `opencode.json`, merge por clave
  limitado a `mcp.servers.tepochcalli-rag`.
* **U3 (`Copying workspace files…`):** alcance = **solo `.tepochcalli/`, `.opencode/` y
  `opencode.json`**. `AGENTS.md` y `.gitignore` quedan **fuera** del alcance de Update. **Excepción
  única del `.gitignore`:** U3 añade las líneas `.tepochcalli-staging*/` y `.tepochcalli-backup-*/`
  **solo si faltan** (P5: los vaults viejos no acumulan basura en git). `MODEL_DIR` **nunca** se
  toca (conserva los modelos del usuario, D-015).
* **U4/U5:** venv y dependencias actualizados (puerta V-19; [ADR-023](adr-023-instalacion-por-etapas.md) §4.1).
* **Rollback (V-18) de Update:** restaura **SOLO** los 2 configs desde el backup U1; lo demás se
  descarta borrando el staging (mecanismo ADR-022 intacto).

### 4.2 Install — unión de árboles, payload ganando

* Los **3 gestionados** (`{.tepochcalli/}`, `{.opencode/}`, `{opencode.json}`) se publican por
  **staging atómico** (ADR-022); dentro de ellos la regla es **unión de árboles**: en conflicto de
  ruta exacta **gana el fichero del payload**; los **extras del usuario sobreviven** (skills propias,
  `models/`, `db/`, cualquier fichero sin contrafigura en el payload).
* **Mecánica de la unión:** el `rename` por entrada vale íntegro solo donde el directorio destino no
  existe; sobre un directorio ya existente el árbol NO se renombra en bloque (eso vaciaría
  `MODEL_DIR`/`db/`/`venv/` con el rename): se recorre entrada a entrada y cada fichero del payload
  se publica con `.tmp` + `rename` (mecanismo ADR-022 para escrituras de un fichero). Como el payload
  no porta `models/`, `db/` ni `venv/` (gitignored), nada del destino sin contrafigura se toca.
* `opencode.json`: **merge por clave**, solo `mcp.servers.tepochcalli-rag`; el resto de claves del
  usuario se preserva byte-a-byte (regla CODE_STYLE vigente).
* `AGENTS.md`, `LICENSE`, `.gitignore`, `00-resources/` y `.obsidian/`: **nunca se sobrescriben**; se
  crean solo si ausentes.
* **Install y Remove sin backup propio:** el staging intacto es la única red; V-05 conserva el aviso
  «realiza backup de tu vault».

### 4.3 Verificación re-escrita de ADR-022

El criterio de ADR-022 §5 `grep -rn "journal\|\.bak\|tepochcalli-backup" crates/tepochcalli/src`
**quedó obsoleto en su tercera alternativa** y se reescribe:

* **Permitido:** `tepochcalli-backup` **solo** en la ruta de código de **update** (creación del
  backup U1 y restauración del rollback).
* **Seguimos vetados:** `journal` y `.bak` — cero referencias fuera de texto histórico.
* Test de verificación: correr dos Updates ⇒ un directorio `.tepochcalli-backup-<UTC>/` nuevo por
  corrida (los viejos no se purgan: los gestiona el usuario); cancelar Update ⇒ los 2 configs
  restaurados byte-a-byte desde el backup y el staging borrado.

## 5. Consequences

* ✅ **Positivas:** la pérdida de `api_key`/config en Update deja de ser irrecuperable; el alcance de
  Update se corresponde con lo que el usuario ve listado en V-06; el merge Install deja de ser
  ambiguo (P1 cerrado); `AGENTS.md` del usuario sobrevive updates.
* ⚠️ **Negativas / riesgos:** el backup no se purga nunca solo (disco; mitigado: son 2 ficheros de
  texto); `.tepochcalli-backup-<UTC>/` contiene la `api_key` — exige las deny del payload ya
  existentes y las nuevas (TD-84); la regla «payload gana en conflicto» pisa ediciones del usuario
  dentro de `.tepochcalli/`/`.opencode/` (documentado en V-05 como parte del resumen de cambios).
* ⚖️ **Tareas de implementación (no documentales, orden del dueño 2026-12-07, ejecutan en la ola de
  código):** template `.gitignore` del payload con las 2 líneas; regla `edit` deny
  `*.tepochcalli-staging*`; `MODEL_DIR` plural en `opencode.json` (ADR-023 §4.3). Registradas como
  TD-84 en `docs/TECH_DEBT.md`. `docs/CODE_STYLE.md` §Reglas específicas del payload recibió la
  corrección de alcance con el FTR del dueño concedido el 2026-12-07.

## 6. Related Decisions

* [ADR-022](adr-022-instalacion-staging-atomico.md) — **reemplazo parcial** (solo ruta Update): su
  staging, `.tmp`+`rename`, Remove directo y vetos de journal/`.bak` siguen; enmienda-puntero al
  final del fichero.
* [ADR-023](adr-023-instalacion-por-etapas.md) — define las etapas I1–I5/U1–U5 y `MODEL_DIR` que este
  ADR respeta (U3 nunca toca `MODEL_DIR`).
* [ADR-021](adr-021-config-tepochcalli-toml.md) — la `api_key` en claro es la razón del backup U1; su
  gitignore por fichero se extiende al backup (deny ya existentes).
* [ADR-012](adr-012-formato-payload-revisado.md) / `docs/CODE_STYLE.md` — la excepción de alcance de
  H7 (2026-12-04) queda sustituida por §4.1.

## 7. Compliance and Review

* **Success metrics:** Update cancelado restaura los 2 configs byte-a-byte; Update completo lista en
  V-17 el directorio de backup; Install sobre vault con extras del usuario no borra ningún extra y
  gana el payload en las rutas de conflicto; `grep journal|\.bak` sigue vacío; ningún Update toca
  `AGENTS.md` salvo que el `.gitignore` le falte alguna de las 2 líneas.
* **Next review date:** cierre de la ola de código 2026-12 (FTR de la ola concedido por el dueño el
  2026-12-07).
* **Revisit triggers:** si los backups acumulados generan soporte ⇒ política de retención (mantener
  N últimos) en ADR nuevo; si Install necesita backup (no lo pide el dueño) ⇒ reabrir §4.2.

---
*Formato: [adr-template.md](adr-template.md) (MADR v4.0 + Nygard).*
