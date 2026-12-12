# ADR-022: Instalación con staging atómico — sin journal ni backup previo

* **Status:** Accepted 2026-12-04
* **Date:** 2026-12-04
* **Decision Makers:** Fisherk2 (dueño del repo; **orden de 2026-12-04** tras probar la rueda `0.1.0b8`); Arquitecto (redacción)
* **Consulted:** [Códice ADR-003 — Atomic File Operations via Staging + Rename](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md) (patrón de referencia) · [ADR-016](adr-016-resiliencia-offline-y-rollback.md) (R-offline-1..4) · [ADR-012](adr-012-formato-payload-revisado.md) (excepción de Update/Remove) · [ADR-019](adr-019-asistente-cli-consola.md) (interfaz y cancelación) · [ADR-021](adr-021-config-tepochcalli-toml.md) (backup de Remove) · [spec-installer-wizard](../../specs/spec-installer-wizard.md)
* **Informed:** autor del wizard (Rust, `crates/tepochcalli/`), mantenedores de `specs/spec-installer-wizard.md`, `docs/CODE_STYLE.md` y `docs/SECURITY.md`, QA de la rama `fix/tui-issues`
* **Traceability:** [CHANGELOG.md](../../CHANGELOG.md) (filas 2026-12-04 de la ola b9) · docs/WORKFLOW.md §2 (ola b9) · [spec-installer-wizard](../../specs/spec-installer-wizard.md) §Enmienda 2026-12-04 · `docs/backlog/wizard-cli-flujo-consola.md` §US-V06/V15/V16/V18

> **Nota de alcance:** este ADR **REEMPLAZA el mecanismo de rollback** que
> [ADR-016](adr-016-resiliencia-offline-y-rollback.md) §2.2/§2.3/§5 delegaba en el journal y en el
> backup nombrado de H7/H8, y la regla «backup obligatorio antes de pisar/quitar» que
> [ADR-012](adr-012-formato-payload-revisado.md) y `docs/CODE_STYLE.md` §Reglas específicas del
> payload arrastraban desde el 2026-11-18. Los ADR *Accepted* **no se re-editan**: ADR-016, ADR-012,
> ADR-019 y ADR-021 reciben una enmienda de reemplazo al final de su propio texto. El **preflight de
> red** (R-offline-1), la **cancelación tipada** (R-offline-2, exit 41) y la frontera con el modo
> `degraded` (R-offline-4) siguen vigentes sin cambios.

## 1. Context

H7 (Update) y H8 (Remove) usan hoy **journal + backup nombrado**: antes de pisar o quitar cada
fichero gestionado (`.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json`, `AGENTS.md`), el
wizard copia su contenido, registra la operación en un journal y, si algo falla o el usuario
cancela, reproduce las compensaciones en orden inverso. El mecanismo es correcto, pero costoso:

1. **Copia completa antes de borrar o sobrescribir:** H8 duplica el árbol gestionado (incluido
   `.tepochcalli/venv/`) solo para borrarlo después; en la práctica la operación supera el minuto
   (observación del dueño, **pendiente de medición** con hitos).
2. **Estado parcial:** una interrupción a mitad de la copia deja `.bak`, markers y un journal que
   hay que reconciliar; el rollback es una segunda operación con sus propios modos de fallo.
3. **Dos mecanismos para el mismo fin:** journal de sobrescritura y backup nombrado
   (`.tepochcalli-backup-<ts>/`) conviven con el snapshot del swap, lo que multiplica los caminos
   que hay que probar.

El dueño probó `0.1.0b8` y ordenó el 2026-12-04 sustituirlo por el patrón que ya usa
**Códice** ([ADR-003](https://github.com/Fisherk2/codice-opencode/blob/main/docs/adr/adr-003-atomic-staging.md)):
staging en el destino → validar → `rename` atómico → borrar staging en cancelación/error.

## 2. Decision

Se adopta el staging atómico como **único** mecanismo de publicación y de rollback del wizard:

* **Staging en el mismo filesystem:** `.tepochcalli-staging/` en la raíz del vault (el destino), de
  modo que el `rename` no cruce fronteras de sistema de ficheros.
* **Install y Update:** el árbol nuevo de cada entrada gestionada se materializa y se **valida
  completo** en el staging; después se publica con **`rename` atómico por entrada**. Las escrituras
  de un solo fichero usan `<fichero>.tmp` + `rename`. El destino no se toca hasta que la validación
  pasa.
* **Remove:** **borra directo, sin copia previa.** Renombra las entradas gestionadas al staging
  (operación O(1) por entrada, no duplica datos) y borra el staging. Si se cancela, el staging
  queda para borrarlo en la siguiente corrida.
* **Sin journal ni backup:** desaparecen el journal de sobrescritura, los `.bak` por fichero y el
  backup nombrado `.tepochcalli-backup-<ts>/`. El staging **se borra al inicio** de cada operación,
  por si quedó de una cancelación anterior.
* **Cancelación y error:** se borra el staging y el destino queda **intacto**; la cancelación sigue
  siendo tipada con exit **41** (SIGINT/Ctrl+C, [ADR-019](adr-019-asistente-cli-consola.md)). No hay
  recuperación del backup nombrado de H8 porque ya no existe.
* **Seguridad del staging:** mientras existe, el staging contiene el mismo material que el destino,
  incluido `.tepochcalli/tepochcalli.toml` con la `api_key`; las reglas `deny` del payload deben
  cubrir `.tepochcalli-staging/**` igual que cubren la config viva.

### 2.1 Límite honesto de atomicidad

El `rename` es atómico **por entrada**, no un commit global del vault: si el proceso muere entre
dos `rename`, las entradas ya publicadas son las nuevas **completas** y el resto sigue siendo el
antiguo. Nunca hay una entrada a medias. La operación se reanuda volviendo a correr el wizard (el
staging sobrante se borra al inicio).

## 3. Alternatives

* **Option A — staging + `rename` (elegida):** una sola operación de publicación, rollback =
  borrar el staging, cero estado que reconciliar. Es el patrón ya probado en Códice.
* **Option B — mantener journal + backup nombrado:** rechazada por el dueño el 2026-12-04: copia
  completa antes de borrar (H8 > 1 min), estado parcial y dos mecanismos que mantener.
* **Option C — sobrescritura in-place con backup:** rechazada: la restauración del backup no es
  atómica y deja ventanas de estado mezclado.
* **Option D — parcheo con Git:** rechazada: exige Git y un repositorio en el vault del usuario.
* **Option E — staging de todo el vault:** rechazada: no se puede renombrar sobre la raíz del
  vault y duplicaría todo el vault (incluidas notas y PDFs del usuario), no solo lo gestionado.

## 4. Consequences

* ✅ **Positivas:** H8 deja de copiar antes de borrar; el rollback es «borrar el staging»; una
  cancelación no deja estado que reconciliar; desaparecen el journal, los `.bak` y el backup
  nombrado (menos código y menos tests de compensación).
* ⚠️ **Negativas / riesgos:** se necesita **2× espacio durante la operación** de Install/Update
  (Remove no duplica, solo renombra); el `rename` exige el mismo filesystem (mitigado por crear el
  staging en el destino); se pierde la recuperación del backup nombrado de H8 —el aviso de V-05
  («realiza backup de tu vault») sigue siendo la red de seguridad del usuario—; la atomicidad es
  por entrada (§2.1).
* ⚖️ **Neutral:** no cambia el canal `uvx`, ni las 8 fases, ni los códigos de salida, ni el
  contrato MCP; el preflight de red y la cancelación tipada de ADR-016 siguen igual.

## 5. Implementation/Verification

**Evidencia: `declarado`** (orden del dueño 2026-12-04); pasa a `medido` con la implementación:

* **Cancelación en Update:** SIGINT a mitad → destino byte-idéntico, solo queda
  `.tepochcalli-staging/` (borrado en la siguiente corrida), exit 41.
* **Cancelación en Remove:** ídem; el staging pendiente se elimina al inicio de la corrida
  siguiente y no se toca `AGENTS.md` ni `00-resources/`.
* **Sin restos del mecanismo viejo:** `grep -rn "journal\|\.bak\|tepochcalli-backup" crates/tepochcalli/src`
  vacío (salvo el aviso al usuario de hacer su propio backup).
* **Publicación:** una entrada publicada está completa; nunca a medias. `rename` dentro del mismo
  filesystem verificado en Linux; Windows queda `declarado` hasta su corrida.
* **Rendimiento:** hitos y logs por subfase en H6/H7/H8 y en la descarga del modelo; objetivo
  ≤15 min para el modelo recomendado (repo de 4,06 GB), **pendiente de medición**.

## 6. Related Decisions

* [ADR-016](adr-016-resiliencia-offline-y-rollback.md) — **enmienda 2026-12-04**: el rollback por
  journal/backup queda delegado aquí; R-offline-1/2/4 intactos. Sin re-editar.
* [ADR-012](adr-012-formato-payload-revisado.md) — **enmienda 2026-12-04**: la regla de backup
  obligatorio que se le atribuía queda reemplazada por el staging; el formato del payload no cambia.
* [ADR-021](adr-021-config-tepochcalli-toml.md) — **enmienda 2026-12-04**: el backup de Remove que
  preservaba la `api_key` desaparece; la config se borra con el resto de `.tepochcalli/`.
* [ADR-019](adr-019-asistente-cli-consola.md) — el disparador SIGINT/exit 41 y la interfaz no
  cambian; sus menciones al mecanismo «backup + journal» quedan superadas por este ADR.
* `docs/CODE_STYLE.md` §Reglas específicas del payload y `docs/SECURITY.md` — actualizados en el
  mismo lote.

## 7. Compliance and Review

* **Success metrics:** cancelar Update/Remove no deja el destino a medias; `grep` sin journal/`.bak`
  en `src/`; H8 sin copia previa.
* **Next review date:** 2027-03-04
* **Revisit triggers:** si el `rename` falla entre filesystems en un host real, o si se exige
  recuperación tras un Remove (⇒ ADR nuevo con backup explícito opt-in del usuario).

## Enmienda de reemplazo (2026-12-07, Accepted)

**Status: Accepted 2026-12-07** — FTR del dueño concedido el 2026-12-07 (registro D-017 en
`docs/backlog/wizard-etapas-instalacion.md`). **Reemplazo parcial limitado a la ruta Update**: U1 crea
`.tepochcalli-backup-<UTC>/` en la raíz del vault con `tepochcalli.toml` + `opencode.json` antes de
pisarlos (reintroduce un backup **acotado**, no el mecanismo journal + `.bak` de H7/H8) y el rollback
de Update restaura solo esos 2 ficheros. **Install y Remove siguen sin backup propio**; el staging
atómico, el `.tmp` + `rename`, el Remove directo y los vetos de journal/`.bak` quedan **vigentes**.
El criterio de verificación §5 («grep sin `tepochcalli-backup` en `src/`») queda **re-escrito**: la
cadena se permite en la ruta de código de update; `journal`/`.bak` siguen vetados. Además, la
verificación R-offline-3 de Install gana la excepción escrita de
[ADR-023](adr-023-instalacion-por-etapas.md) §4.6 (V-18 conserva el snapshot completo del modelo;
solo purga parciales). Decisiones de fondo: [ADR-024](adr-024-update-backup-merge.md) y ADR-023.
Este texto Accepted no se re-edita.

---
*Formato basado en [MADR v4.0](https://adr.github.io/madr/), igual que [adr-template.md](adr-template.md).*
