# ADR-031: Migración del `tepochcalli.toml` real durante Update

* **Status:** Accepted 2026-12-17 — orden expresa del dueño en el ciclo beta.22 (Fix 2)
* **Date:** 2026-12-17
* **Decision Makers:** Fisherk2 (dueño; decisión); subagente (redacción e implementación)
* **Consulted:** [ADR-024](adr-024-update-backup-merge.md) (U1/U2 y alcance gestionado) ·
  [ADR-021](adr-021-config-tepochcalli-toml.md) (TOML real gitignored, `600`) ·
  [ADR-023](adr-023-instalacion-por-etapas.md) (etapas I/U/C/D/R) · problema de campo
  beta.21 (TOML vivo de beta.20 tras Update, sin aviso en UI)
* **Informed:** mantenedores de `specs/spec-installer-wizard.md` (fila U2) y
  `specs/spec-embeddings.md` (rename sin alias en el loader)
* **Traceability:** Fix 2 de beta.22 (orden del dueño 2026-12-17); sustituye solo la
  frase U2 de ADR-024 — su cuerpo Accepted no se re-edita

## 1. Context and Problem Statement

En beta.21, tras un Update, el `tepochcalli.toml` **real** del vault siguió siendo el
de beta.20 (sin `[extraction]`): solo llegó el `.example` nuevo y la UI no avisó de
nada. Causa raíz: el payload nunca porta el TOML real (gitignored, ADR-021), U3 lo
excluye de la publicación (`UPDATE_EXCLUDES`) y U2 solo fusionaba `opencode.json`
(«el TOML real no se toca»).

La deriva beta.20→21 que esa exclusión dejaba sin cubrir tiene dos piezas:

* la sección `[extraction]` ausente — hoy con impacto funcional cero (los defaults
  del motor son idénticos), valor de descubribilidad;
* el rename `api_key_env` → `env_name_api_key` **sin alias en el loader** — la única
  deriva funcional: la clave vieja cae a warning + default, y si el nombre era
  custom (sin el literal `api_key`), se pierde la fuente de la clave.

## 2. Decision Drivers

* **El TOML real es del usuario y lleva la `api_key`:** cualquier escritura debe ser
  atómica `0600` (nunca `fs::write` directo), jamás a través de un symlink, y ningún
  valor puede aparecer en logs ni en la salida.
* **Sin dependencia nueva (R1):** el crate no tiene `toml`/`toml_edit`/`serde`; el
  patrón de la casa ya es el escaneo textual de `text.rs`/`embedder_config.rs`.
* **Un Update nunca debe romperse por un TOML viejo o raro:** ante la duda, no tocar
  y avisar; el rollback de U1 ya cubre el error de escritura.
* **Idempotencia:** un segundo Update no re-escribe ni re-avisa (bytes y mtime
  intactos si nada cambió).

## 3. Considered Options

* **Option A (elegida):** migración textual acotada en U2 dentro del wizard —
  rename del token exacto + bloque `[extraction]` comentado al EOF, con negativas
  conservadoras y escritura por la costura `write_config` existente.
* **Option B:** añadir un parser TOML (`toml`/`toml_edit`) — rechazada: dependencia
  nueva para dos transformaciones mecánicas que el patrón textual de la casa ya
  resuelve con tests; reescribir el fichero desde un AST perdería comentarios y
  espaciado (trazabilidad byte a byte).
* **Option C:** alias `api_key_env` en el loader Python — rechazada en este frente:
  el contrato del loader (warning + default ante clave desconocida) está fijado en
  la spec y este fix no toca Python; además dejaría la deriva muda en el fichero.
* **Option D:** no tocar el TOML y avisar solo en UI — rechazada: el aviso sin
  migración deja la deriva funcional (fuente de la clave perdida) en cada vault.

## 4. Decision Outcome

**Chosen option: A**, por orden expresa del dueño en beta.22 (Fix 2).

U2 migra el TOML real tras fusionar `opencode.json` (U1 ya respaldó ambos configs).
Transformaciones —solo estas dos—:

* **Rename:** token exacto `api_key_env` → `env_name_api_key` en línea activa dentro
  de `[embedding]`, antes del `=`, conservando indentación, valor, espaciado y
  comentario final byte a byte. Solo si no existe ya `env_name_api_key` activa en
  `[embedding]`; si están ambas, no se renombra ninguna (aviso sin valores) y la
  extracción sigue. Jamás se inserta la clave nueva si la vieja no estaba.
* **`[extraction]` comentada al EOF** si no hay cabecera `[extraction]` — activa o
  el propio marcador comentado de una migración previa: bloque constante espejo de
  `tepochcalli.toml.example` (cabecera y 3 claves comentadas con los defaults del
  loader y sus rangos). Todo comentado ⇒ cero cambio de comportamiento.

Nunca se pisan valores presentes, ni se toca `api_key`, `device` o `[chunking]`, ni
se crea el fichero si no existe. **Negativas conservadoras** (cuerpo verbatim, no se
escribe): no-UTF-8 o ilegible, destino symlink, sin cabecera `[embedding]`,
`[embedding]`/`[extraction]` duplicada, claves `api_key_env`/`env_name_api_key`
activas duplicadas, cualquier línea que no sea cabecera `[seccion]` ni `clave = …`,
o presencia de `"""`/`'''`.

Escritura solo si el cuerpo cambió, vía `write_config` (tmp `0600` + rename
atómico). Error de escritura ⇒ error tipado de U2 ⇒ rollback existente a los bytes
de U1. Sin cambios ⇒ no se escribe (segundo Update = no-op silencioso). Avisos solo
por `emit_log`, sin valores interpolados (solo nombres de clave/sección): rename
aplicado, bloque añadido, ambas claves presentes, o salto con motivo estático
seguido de «sync it manually with tepochcalli.toml.example» — y el Update **continúa**
en el caso rechazado. Change/Delete (C3/D3) preservan un `[extraction]` previo
verbatim (espejo de `[chunking]`), para no deshacer la migración.

### 4.1 Confirmation

* Función pura `migrate_toml_body` + envoltorio IO `migrate_live_config` en
  `application/config_migration.rs` (Tier-1: deriva beta.20, al día, ambas claves,
  comentada intacta, trampa de prefijo `api_key`, tabla de rechazos e idempotencia).
* Tier-2: `run_update` completo migra el vivo y el backup U1 conserva los bytes
  originales (modo `600`, sin valores en la salida); TOML irreconocible ⇒ intacto y
  Update en verde; C3 preserva `[extraction]` a mano verbatim.
* Gates: `just rust-ci` y `just md-lint` en verde (cifras en el commit del fix).

## 5. Pros and Cons of the Options

### Option A — migración textual en U2

* ✅ **Pros:** cierra la deriva funcional (rename) y la de descubribilidad
  (`[extraction]`) sin dependencia nueva; byte a byte donde no debe tocar; rollback
  U1 ya existente; idempotente.
* ⚠️ **Cons:** escaneo textual con negativas conservadoras (un TOML con arrays
  multilínea o claves entrecomilladas raras se rechaza y se sincroniza a mano);
  Re-Install (I3) sigue reescribiendo la config desde el plan — deuda preexistente,
  fuera de alcance aquí.

### Option B — parser TOML nuevo

* ✅ **Pros:** semántica TOML completa.
* ⚠️ **Cons:** dependencia nueva contra R1; un AST reescribiría el fichero perdiendo
  orden/comentarios/espaciado del usuario.

### Option C — alias en el loader

* ✅ **Pros:** cero código en el wizard.
* ⚠️ **Cons:** deja la clave muerta en el fichero para siempre y contradice la
  semántica fijada en spec (warning + default); no toca este frente Python.

### Option D — solo avisar

* ✅ **Pros:** mínimo código.
* ⚠️ **Cons:** la deriva funcional persiste en cada vault hasta que el dueño edite
  a mano — exactamente el fallo de campo de beta.21.

## 6. Consequences

* ✅ La frase U2 de [ADR-024](adr-024-update-backup-merge.md) («sin tocar el TOML»)
  queda sustituida por esta decisión; el cuerpo Accepted de ADR-024 no se re-edita.
* ✅ `specs/spec-installer-wizard.md` (fila U2 + enmienda) y
  `specs/spec-embeddings.md` (una frase: el wizard migra en Update; el loader sigue
  sin alias) quedan enmendadas en el mismo cambio.
* ⚠️ Re-Install reescribe el TOML desde el plan (I3) y perdería un `[extraction]`
  a mano: deuda preexistente candidata a TD, no resuelta aquí.
* ⚠️ Un TOML rechazado exige sincronización manual con el `.example` (el aviso lo
  dice); endurecer el escaneo textual solo si el TOML real deja de ser plano.

## 7. Related Decisions

* [ADR-024](adr-024-update-backup-merge.md) (alcance U1–U5: backup de configs y
  merge — esta decisión sustituye solo su frase U2 sobre el TOML)
* [ADR-021](adr-021-config-tepochcalli-toml.md) (TOML real gitignored por fichero, `600`)
* [ADR-023](adr-023-instalacion-por-etapas.md) (etapas por operación I/U/C/D/R)
* `specs/spec-installer-wizard.md` §Update (enmienda 2026-12-17) ·
  `specs/spec-embeddings.md` §Estructura (rename sin alias)

## 8. Compliance and Review

* **Success metrics:** un vault beta.20 actualizado queda con
  `env_name_api_key` (valor preservado) y bloque `[extraction]` comentado; segundo
  Update sin escritura ni avisos; ningún valor (`api_key`, nombre de variable) en
  logs o salida; tomls irreconocibles intactos con el Update en verde.
* **Next review date:** 2027-06-17
* **Revisit triggers:** el TOML real deja de ser plano del wizard (arrays, strings
  multilínea de uso común); se autoriza un parser TOML; Re-Install pasa a preservar
  la config existente.
