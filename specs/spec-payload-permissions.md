# Spec: Permisos de los 5 agentes del payload (OpenCode V2)

* **Status:** Approved (BLUEPRINT APPROVED 2026-11-09 — gate concedido por congelamiento del dueño: 40 skills definitivas, `cf17f31`/`2e62e60`) · **Enmendada 2026-11-11** ([ADR-012](../docs/adr/adr-012-formato-payload-revisado.md): bloques inline + global 313 reglas; D-P4-2 SUPERSEDED — ver §Enmienda 2026-11-11 al final) · **Enmendada 2026-11-12** (alineación con el bloque global — ver §Enmienda 2026-11-12) · **Enmienda 2026-12-01 (Accepted 2026-12-01) — `deny` sobre `.tepochcalli/tepochcalli.toml`** (ADR-021/TD-75, aplicación en S7) · **Enmienda 2026-12-02 (Accepted) — `deny` vigente** (§Enmienda 2026-12-02) · **Enmienda 2026-12-03 (orden del dueño) — espejo `shell` del TOML** (§Enmienda 2026-12-03)
* **Fase:** Phase 4 (diseño) — especificación hermana de [specs/spec-payload-vault.md](spec-payload-vault.md) (D-P4-4/D-P4-11); Phase 5 ejecuta literal
* **Date:** 2026-11-04
* **Author:** Arquitecto (calpulli T4, Phase 4)
* **Reviewers:** Product Owner (usuario)
* **Traceability:** [specs/spec-payload-vault.md](spec-payload-vault.md) (§Reglas de formato y §Semántica de `permissions`, verificadas v2.1.2 el 2026-11-04), [specs/spec-payload-skills.md](spec-payload-skills.md) (§Tabla de invocación 9×4 — fija qué edita cada comando), [specs/spec-agent-workflow.md](spec-agent-workflow.md) (D9.2 bandejas, D9.3 desviación de Pochteca), [docs/BACKLOG.md](../docs/BACKLOG.md) (tabla Agentes Primarios), [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md)

## Summary

Esta spec es dueña de la **frontera de seguridad** del payload: el frontmatter y el bloque
`permissions` de los 5 agentes primarios (`.opencode/agents/{itzamna,nezahualcoyotl,pochteca,chilam,tlacuilo}.md`).
Los cuerpos (system prompts) viven en [specs/spec-payload-agents.md](spec-payload-agents.md) (T5); aquí
solo se fija el header y la superficie de escritura (no se escribe en `obsidian-workspace/` en esta fase).

## Detailed Design

## Blueprint de permisos por agente (YAML; cuerpo ≤60 líneas por archivo, inglés — D-P4-6)

Los cinco archivos comparten el mismo contrato de frontmatter: `description` entrecomillado en
inglés con patrón «Name - Role» (D-P4-8), `mode: primary` explícito y **sin `model`** (vive en
`opencode.json`, §Nota de fusión). El nombre de archivo es el ID del agente; `default_agent` de
`opencode.json` debe resolver a `itzamna` (visible, sin `hidden`) — nombres sin acento:

| Archivo | `description` literal |
| --- | --- |
| `itzamna.md` · `nezahualcoyotl.md` · `pochteca.md` · `chilam.md` · `tlacuilo.md` | `"Itzamna - Supreme Orchestrator"` · `"Nezahualcoyotl - The Architect"` · `"Pochteca - The Explorer"` · `"Chilam - The Auditor"` · `"Tlacuilo - The Engineer"` |

Cada cuerpo (system prompt, inglés, ≤60 líneas) incluye: persona UH (1-2 líneas); propósito en el
workflow con su bandeja exacta; MCP-first (`search` de `tepochcalli-rag` antes de lectura cruda de
`00-resources/`, `index_refresh()` con dudas de frescura, ante cualquier `E_*` → `rag_status()` +
`fix_hint`, no el error crudo); no-contaminación (WARN si hay archivos del usuario en bandejas 01-05);
cita `source_path » heading (chars x–y)`; cláusula "el AGENTS.md del vault manda y es editable".

**Orden = política.** Las reglas se resuelven por last-match-wins ([§Semántica de `permissions`](spec-payload-vault.md#semántica-de-permissions) en el blueprint):
regla amplia primero, excepción específica AL FINAL. Un `deny` amplio delante de un `allow`
estrecho no basta — el `allow` tiene que ser la última regla que case con el recurso. Cada bloque
reintroduce la higiene que hoy vive en el array global de 313 reglas (§Nota de fusión, D-P4-2) para
que borrarlo no reabra nada: `external_directory` deny (frontera del vault, se evalúa antes de
`read`/`edit`) y las denegaciones de lectura de secretos — `*.env` y `*.env.*` ya estaban en el
array; `.tepochcalli/config/**` no, y se añade aquí porque es donde viven las claves del motor.
Son necesarias porque `read * allow` va después del `ask` de la política base para `.env`.

**Pochteca** (`/research`; desviación documentada del UH — D9.3) — `"Pochteca - The Explorer"`:

```yaml
permissions:
  - action: external_directory
    resource: "*"
    effect: deny
  - action: edit
    resource: "*"
    effect: deny
  - action: subagent
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: read
    resource: "*"
    effect: allow
  - action: glob
    resource: "*"
    effect: allow
  - action: grep
    resource: "*"
    effect: allow
  - action: skill
    resource: "*"
    effect: allow
  - action: question
    resource: "*"
    effect: allow
  - action: todowrite
    resource: "*"
    effect: allow
  - action: lsp
    resource: "*"
    effect: allow
  - action: webfetch
    resource: "*"
    effect: allow
  - action: websearch
    resource: "*"
    effect: allow
  - action: read
    resource: "*.env"
    effect: deny
  - action: read
    resource: "*.env.*"
    effect: deny
  - action: read
    resource: ".tepochcalli/config/**"
    effect: deny
  - action: edit
    resource: "01-tasks/research/**"
    effect: allow
```

Único write surface del diseño: `01-tasks/research/**` — toda nota con frontmatter
{agent, timestamp, fuentes, método} obligatorio. El resto del vault: negado porque `edit *`
deny va antes y la excepción va última.

**Nezahualcóyotl** (`/rubric`, `/synthesize`) — `"Nezahualcoyotl - The Architect"`:

```yaml
permissions:
  - action: external_directory
    resource: "*"
    effect: deny
  - action: edit
    resource: "*"
    effect: deny
  - action: subagent
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: webfetch
    resource: "*"
    effect: deny
  - action: websearch
    resource: "*"
    effect: deny
  - action: read
    resource: "*"
    effect: allow
  - action: glob
    resource: "*"
    effect: allow
  - action: grep
    resource: "*"
    effect: allow
  - action: skill
    resource: "*"
    effect: allow
  - action: question
    resource: "*"
    effect: allow
  - action: todowrite
    resource: "*"
    effect: allow
  - action: lsp
    resource: "*"
    effect: allow
  - action: read
    resource: "*.env"
    effect: deny
  - action: read
    resource: "*.env.*"
    effect: deny
  - action: read
    resource: ".tepochcalli/config/**"
    effect: deny
  - action: edit
    resource: "01-tasks/**"
    effect: allow
  - action: edit
    resource: "01-tasks/research/**"
    effect: deny
```

El deny de `research/**` va DESPUÉS del allow (last-match): su bandeja es el root de `01-tasks/`
(rúbricas, planes, outlines); la sub-bandeja de evidencia es exclusiva de Pochteca. Sin web (UH).

**Chilam** (`/validate`, `/cite`, `/review`) — `"Chilam - The Auditor"`:

```yaml
permissions:                    # literal vigente: obsidian-workspace/.opencode/agents/chilam.md
  - {action: external_directory, resource: "*", effect: deny}
  - {action: edit,      resource: "*", effect: deny}
  - {action: subagent,  resource: "*", effect: deny}
  - {action: shell,     resource: "*", effect: deny}
  - {action: webfetch,  resource: "*", effect: deny}
  - {action: websearch, resource: "*", effect: deny}
  - {action: read,      resource: "*", effect: allow}           # house actions del auditor
  - {action: glob,      resource: "*", effect: allow}
  - {action: grep,      resource: "*", effect: allow}
  - {action: skill,     resource: "*", effect: allow}
  - {action: question,  resource: "*", effect: allow}
  - {action: todowrite, resource: "*", effect: allow}
  - {action: lsp,       resource: "*", effect: allow}
  - {action: read, resource: "*.env",     effect: deny}         # SUPERSEDED 2026-11-12 (vive en el global)
  - {action: read, resource: "*.env.*",   effect: deny}         # idem
  - {action: read, resource: ".tepochcalli/config/**", effect: deny}  # idem
  - {action: edit, resource: "03-citations/**", effect: allow}  # sus dos bandejas
  - {action: edit, resource: "04-review/**",    effect: allow}
```

Audita lo recolectado, no investiga fuente nueva (trazabilidad: web negada); informes en
`04-review/` con frontmatter {command, agent, target_doc, verdict}.

**Tlacuilo** (`/draft`, `/transform`, `/update`) — deny-list (UH: "permisos exclusivos para
crear/sobrescribir los archivos finales") — `"Tlacuilo - The Engineer"`:

```yaml
permissions:
  - action: external_directory
    resource: "*"
    effect: deny
  - action: subagent
    resource: "*"
    effect: deny
  - action: shell
    resource: "*"
    effect: deny
  - action: webfetch
    resource: "*"
    effect: deny
  - action: websearch
    resource: "*"
    effect: deny
  - action: read
    resource: "*"
    effect: allow
  - action: glob
    resource: "*"
    effect: allow
  - action: grep
    resource: "*"
    effect: allow
  - action: skill
    resource: "*"
    effect: allow
  - action: question
    resource: "*"
    effect: allow
  - action: todowrite
    resource: "*"
    effect: allow
  - action: lsp
    resource: "*"
    effect: allow
  - action: read
    resource: "*.env"
    effect: deny
  - action: read
    resource: "*.env.*"
    effect: deny
  - action: read
    resource: ".tepochcalli/config/**"
    effect: deny
  - action: edit
    resource: "*"
    effect: allow
  - action: edit
    resource: ".obsidian/**"
    effect: deny
  - action: edit
    resource: ".opencode/**"
    effect: deny
  - action: edit
    resource: ".tepochcalli/**"
    effect: deny
  - action: edit
    resource: "00-resources/**"
    effect: deny
  - action: edit
    resource: "01-tasks/**"
    effect: deny
  - action: edit
    resource: "03-citations/**"
    effect: deny
  - action: edit
    resource: "04-review/**"
    effect: deny
  - action: edit
    resource: ".git/**"
    effect: deny
  - action: edit
    resource: "AGENTS.md"
    effect: deny
  - action: edit
    resource: "opencode.json"
    effect: deny
  - action: edit
    resource: "tepochcalli.toml"
    effect: deny
```

Sus superficies efectivas: `02-drafts/`, `05-outputs/` y los finales que el usuario pida en sus
carpetas (10+). Sin navegación web (UH); shell deny (las exportaciones las hacen las skills). La
lista de deny va ENTERA detrás de `edit * allow`: mover una línea cambia la política. Los cuatro
últimos denies protegen la gobernanza del vault (`.git/`, `AGENTS.md`, `opencode.json`,
`tepochcalli.toml`): sin ellos, `edit * allow` dejaría a Tlacuilo reescribir el fichero que dice
mandar sobre su prompt o la config del harness.

**Itzamná** (default_agent; orquestador — verificar que el nombre coincide con
`default_agent: "itzamna"` en `opencode.json`, archivo `itzamna.md` sin acento) —
`"Itzamna - Supreme Orchestrator"`:

```yaml
permissions:                    # literal vigente: obsidian-workspace/.opencode/agents/itzamna.md
  - {action: external_directory, resource: "*", effect: deny}   # frontera del vault
  - {action: edit,      resource: "*", effect: deny}            # su salida es análisis/enrutamiento
  - {action: subagent,  resource: "*", effect: deny}            # ~165 subagents Códice: inertes
  - {action: shell,     resource: "*", effect: deny}
  - {action: webfetch,  resource: "*", effect: deny}            # no investiga: enruta
  - {action: websearch, resource: "*", effect: deny}
  - {action: read,      resource: "*", effect: allow}           # house actions del orquestador
  - {action: glob,      resource: "*", effect: allow}
  - {action: grep,      resource: "*", effect: allow}
  - {action: skill,     resource: "*", effect: allow}
  - {action: question,  resource: "*", effect: allow}
  - {action: todowrite, resource: "*", effect: allow}
  - {action: lsp,       resource: "*", effect: allow}
  - {action: read, resource: "*.env",     effect: deny}         # SUPERSEDED 2026-11-12 (vive en el global)
  - {action: read, resource: "*.env.*",   effect: deny}         # idem
  - {action: read, resource: ".tepochcalli/config/**", effect: deny}  # idem
```

Enrutamiento por comandos, no spawns: `subagent * deny` deja los ~165 subagents Códice catalogados
pero NO invocables (los archivos se CONSERVAN por decisión del usuario; pureza de la sesión de
investigación). Edit deny: su salida es análisis/enrutamiento/estado. Sin web: no investiga.

## Nota de fusión con `opencode.json` (verificación en Phase 5, sin duplicar)

* **D-P4-2 — Phase 5 elimina el array global `permissions` de 313 reglas** de
  `obsidian-workspace/opencode.json`. Razón (orden de fusión): «Lower-priority configuration is
  loaded first, global rules are appended next, and **agent rules are appended last**» y «Agent
  rules are appended after global rules; **they do not replace the global array**»
  ([permissions.mdx](https://github.com/anomalyco/opencode/blob/v2.1.2/services/www/src/docs/content/permissions.mdx)).
  La política efectiva de cada agente es la concatenación `313 globales ++ bloque del agente`, no
  el bloque: cualquier `allow` global que el bloque no vuelva a declarar sigue siendo el efecto
  efectivo y ensancha la superficie del agente en silencio. Por eso el array se borra y los dos
  grupos que aportaba y que el bloque necesita —`external_directory` deny y las denegaciones de
  lectura de secretos— se declaran DENTRO de cada bloque (§Blueprint de permisos). Con array hay
  dos fuentes y decide el orden; sin array, el bloque es la política completa y auditable.
* `permissions` SOLO en los `.md` de agentes: el bloque `agents` de `opencode.json` no lleva
  arrays de permisos (hoy: `model`, `color`, `request`, `steps`).
* `model` (y `steps`/`color`) se quedan SOLO en el `agents` de `opencode.json`; no se duplican en
  el frontmatter del `.md`. Un solo lugar por campo.
* `default_agent` debe resolver a `itzamna`: archivo real `itzamna.md` (sin acento), agente
  visible (sin `hidden`) y `mode: primary`.
* `mcp.servers` para `tepochcalli-rag`: los añade el wizard (fase 8, spec-installer-wizard
  §Merge) — el payload NO los pre-carga.
* **Divergencia deliberada con `agent_example.md` (D-P4-8):** la guía usa `subagent * allow` y
  luego deniega por nombre; los 5 primarios usan `subagent * deny` sin excepción. Motivo: la guía
  es una plantilla de desarrollo general que delega en un catálogo de especialistas, mientras este
  payload es una metodología cerrada de 5 roles en la que ningún comando necesita subagente
  ([spec-payload-skills](spec-payload-skills.md) §Tabla de invocación: «ninguno» en las 9 filas).
  Los ~165 subagents del pack Códice quedan catalogados pero inertes (D9). De la guía se copia la
  FORMA (bloque `action`/`resource`/`effect`, house actions, `description` «Name - Role»), no la
  política.
* **Sin reglas `<server>_<tool>` por agente (D-P4-3):** qué tool MCP usa cada rol lo fija el
  system prompt, no `permissions`. Riesgo aceptado, con su blast radius, en §Trade-offs.

## Verificación (simulación last-match-wins)

Simulación ejecutada el 2026-11-04 con el intérprete del §Semántica de `permissions` (glob `*` cruza
`/`, `?` = un carácter, sin coincidencia ⇒ `ask`): **42 probes, 42/42 esperado == real**. Casos clave por
agente — Pochteca (9): `edit 01-tasks/research/x.md` allow, `edit 02-drafts/x.md` deny · Nezahualcóyotl
(6): `edit 01-tasks/research/x.md` deny, `edit 01-tasks/plan.md` allow · Chilam (6): `edit 03-citations/x.md`
allow, `edit 02-drafts/x.md` deny · Tlacuilo (15): `edit 05-outputs/x.csv` allow; deny en `00-resources/x.md`,
`AGENTS.md`, `opencode.json`, `.git/config` · Itzamná (6): `edit` cualquiera deny. Lectura de secretos en
los 5: `.env`, `sub/.env`, `.env.local`, `config/.env`, `secrets.env` → `deny`; sin reglas muertas. (El
probe `read .tepochcalli/config/tepochcalli.toml` quedó **SUPERSEDED** por §Enmienda 2026-11-12: era `deny`
en el diseño Phase 4 y `allow` en el payload real.)

## Enmienda 2026-11-11 — formato revisado ([ADR-012](../docs/adr/adr-012-formato-payload-revisado.md))

Los bloques de arriba quedan como **diseño histórico Phase 4**: el payload real (`b4cc8ff`..`1ce44ca`)
lleva **permisos inline verificados por agente** (edit acotado por bandeja, web/subagent/shell según rol)
y **array global de 313 reglas** anti-destructivo en `opencode.json`. **D-P4-2 SUPERSEDED**: la política
efectiva vuelve a ser `global ++ bloque` (last-match-wins) y los bloques se verificaron contra ese global;
la §Nota de fusión se lee invertida — si el global cambia, re-verificar los 5 bloques. D-P4-3 intacta.

## Enmienda 2026-11-12 — la política de secretos vive en el bloque global

**Decisión del dueño (2026-11-12).** Phase 6 alinea spec y tests al **payload actual**: la política de secretos vive en el array `permissions` de `obsidian-workspace/opencode.json` (313 reglas); **el payload no se toca** (D-P6-1).

**Hecho medido.** `grep '"action": "read"'` sobre los 5 `.opencode/agents/*.md` = **0** reglas `read`; el global tiene **41** (índices 272–312).

**Semántica efectiva: `global ++ agente`.** Las reglas globales se cargan primero y las del
agente se **añaden al final** (no lo reemplazan); gana la última que casa. Un `deny` global
**no se reabre** porque los 5 bloques no declaran ninguna regla `read`: el único `read` que
casa con cualquier ruta es el global `* allow` (1506) o un `deny` posterior más específico.

**Reglas `read` del global (literal, `opencode.json:línea`).**

```text
1506 `*` allow · 1512 `*.env` deny · 1517 `*.env.*` deny · 1522 `*.env.example` allow
1527 `.npmrc` · 1532 `*.pem` · 1537 `*.key` · 1542 `*.p12` · 1547 `*.pfx` · 1552 `credentials.json`
1557 `*x-session-cookies*` · 1562 `.cargo/credentials` · 1567 `service-account*.json` · 1572 `.ssh/id_*`
1577 `.ssh/config` · 1582 `.aws/credentials` · 1587 `.kube/config` · 1592 `.netrc` · 1597 `.pgpass`
1602 `.git-credentials` · 1607 `.s3cfg` · 1612 `.config/gh/hosts.yml` · 1617 `.docker/config.json`
1622 `*.gpg` · 1627 `*.ovpn` · 1632 `*.mobileprovision` · 1637 `*id_rsa*` · 1642 `*id_ed25519*`
1647 `*id_ecdsa*` · 1652 `*.envrc*` · 1657 `**/.npmrc` · 1662 `credentials.json*` · 1667 `**/credentials.json`
1672 `**/service-account*.json` · 1677 `**/.aws/credentials` · 1682 `**/.kube/config` · 1687 `**/.netrc`
1692 `**/.pgpass` · 1697 `**/.git-credentials` · 1702 `**/.cargo/credentials` · 1707 `*docker/config.json*`
(todas deny salvo 1506 allow y 1522 allow)
```

**Cobertura real de secretos.** Con `read * allow` (1506) siempre casando, el efecto `read`
**nunca** cae en el default `ask`: o un `deny` posterior lo cubre, o queda `allow`.

| Ruta | Efecto | Regla que decide |
| --- | --- | --- |
| `.env`, `.env.local`, `sub/.env`, `config/.env`, `secrets.env` | deny | `*.env` / `*.env.*` (1512/1517) |
| `.env.example` | allow | excepción última `*.env.example` (1522) |
| `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.gpg`, `*.ovpn`, `*.mobileprovision`, `*.envrc*`, `credentials.json*`, `service-account*.json`, `*x-session-cookies*`, `id_rsa`/`id_ed25519`/`id_ecdsa` | deny | listado (1527–1662) |
| `.ssh/*`, `.aws/credentials`, `.kube/config`, `.netrc`, `.pgpass`, `.git-credentials`, `.s3cfg`, `.cargo/credentials`, `.docker/config.json`, `.config/gh/hosts.yml` | deny | listado (1562–1712) |
| **`.tepochcalli/config/**`** (p. ej. `tepochcalli.toml`) | **allow — GAP** | sin regla específica ⇒ `* allow` (1506) |

**SUPERSEDED.** Las reglas inline `read *.env deny`, `read *.env.* deny` y `read .tepochcalli/config/** deny` de los §Blueprint y los probes de §Verificación que las usaban quedan **SUPERSEDED** por esta enmienda. El diseño Phase 4 se conserva como historia; la política vigente es la de arriba (mismo patrón que [ADR-012](../docs/adr/adr-012-formato-payload-revisado.md)).

**GAP declarado: `.tepochcalli/config/**` ⇒ `allow`.** El global no incluye esa ruta y el último `read` que casa es `* allow` (1506) — **no** `ask`, como se creía antes de medir. Consecuencia: un agente puede leer `tepochcalli.toml` (claves del embedder) sin confirmación. Cerrarlo exige **una regla global nueva** (`{action: read, resource: ".tepochcalli/config/**", effect: deny}`) después de `read * allow` y antes de `*.env.example`: cambio de payload, no autorizado en Phase 6. El test lo declara como GAP (`test_tepochcalli_config_is_a_declared_gap`), no como fallo.

## Enmienda 2026-12-01 — `deny` sobre `.tepochcalli/tepochcalli.toml` (ADR-021, **Accepted 2026-12-01**)

**Status: Accepted 2026-12-01** — el dueño ordenó el 2026-12-01 **especificar y aplicar** la regla en la
tajada **S7** del plan Phase 6.12; el FTR lo concedió el dueño el 2026-12-01. Decisión de fondo:
[ADR-021](../docs/adr/adr-021-config-tepochcalli-toml.md) §4.1 c (la config del usuario pasa a
`.tepochcalli/tepochcalli.toml` y puede llevar `api_key` en claro con permisos `600`). Deuda asociada:
**TD-75** (`docs/TECH_DEBT.md:97`).

**Por qué deja de ser inocuo el GAP de §Enmienda 2026-11-12.** Mientras la clave podía vivir solo en
`{env:VAR}`, leer `.tepochcalli/config/**` era un GAP de higiene. Con `api_key` en claro en el fichero,
`read * allow` (1506) permite a los 5 agentes leer la credencial del proveedor y exponerla en un
contexto de LLM. Medido (2026-12-01): 313 reglas globales (`grep -c '"action"'` sobre el fichero), 41 de
ellas `read`, y **0** reglas en los 5 `.opencode/agents/*.md` que nombren `.tepochcalli` o
`tepochcalli.toml` ⇒ decide el global. La regla se especifica aquí; **la edición de
`obsidian-workspace/opencode.json` ocurre en S7** — este lote no toca el payload.

### Regla canónica (bloque `permissions` global de `obsidian-workspace/opencode.json`)

```jsonc
{ "action": "read", "resource": ".tepochcalli/tepochcalli.toml", "effect": "deny" }
{ "action": "read", "resource": ".tepochcalli-backup-*/**/tepochcalli.toml", "effect": "deny" }
{ "action": "read", "resource": ".tepochcalli/tepochcalli.toml.example", "effect": "allow" }
```

| Requisito | Detalle verificable |
| --- | --- |
| Posición | tras `read * allow` (1506) y junto a `*.env`/`*.env.*` (1512/1517); la excepción `.example` **después** del `deny` — last-match-wins decide, no la intención |
| Anclaje exacto | ruta literal del fichero, sin globs de extensión: `*.toml` cazaría `pyproject.toml` y `.tepochcalli/tepochcalli.toml.example` (plantilla trackeada que **viaja en la rueda**) |
| Cobertura del backup | el backup de Remove vive dentro del vault como `.tepochcalli-backup-<stamp>/` (`maintenance.rs:61`) y contiene la config con la clave: sin la segunda regla, el `deny` se evade con `read .tepochcalli-backup-*/…` |
| Espejo `shell` (2026-12-03) | 5 reglas nuevas tras `* ./.env.example allow` y antes de `* .npmrc`: `* .tepochcalli/tepochcalli.toml` deny, `* ./.tepochcalli/tepochcalli.toml` deny, `* .tepochcalli-backup-*/**/tepochcalli.toml` deny, `* .tepochcalli/tepochcalli.toml.example` allow, `* ./.tepochcalli/tepochcalli.toml.example` allow; los allow van detrás de los deny para que last-match-wins deje legible la plantilla trackeada |
| Recuento | 313 reglas globales (medido `grep -c '"action"' obsidian-workspace/opencode.json` = 313) pasan a **316** con las 3 reglas `read` de S7, a **321** con las 5 reglas `shell` ordenadas el 2026-12-03 y a **323** con las 2 reglas `edit` del runtime (`*.tepochcalli/*` y `*.tepochcalli-backup-*`, 2026-12-03); el freeze del blueprint y el listado de 313 quedan documentados en [spec-payload-vault](spec-payload-vault.md) y §Enmienda 2026-11-12 |
| Límite del `edit` global (2026-12-03) | V2 añade las reglas del agente **después** de las globales: `itzamna` las deja en `ask` y `chilam`/`tlacuilo` en `allow` con su `edit *` inline, así que el deny global solo protege a `pochteca` y `nezahualcoyotl`. Decisión del dueño 2026-12-03: no tocar agentes; el hueco queda pineado por `test_tepochcalli_runtime_edit_policy_is_pinned` y registrado en TD-82 |
| Test | `tests/unit/test_payload_permissions.py:51,206-208`: `GAP_READ_PATH` cambia a `.tepochcalli/tepochcalli.toml` y `test_tepochcalli_config_is_a_declared_gap` (aserto `allow`) pasa a aserto `deny` + un probe del `.example` que aserte `allow` y otro del backup que aserte `deny` |

### Criterios de aceptación medibles (S7)

* Simulación last-match-wins (misma del §Verificación): `read .tepochcalli/tepochcalli.toml` ⇒ **deny**
  en los 5 agentes; `read .tepochcalli/tepochcalli.toml.example` ⇒ **allow**; `read
  .tepochcalli-backup-20261201-101500/tepochcalli.toml` ⇒ **deny**; `read pyproject.toml` y `read
  .tepochcalli/pyproject.toml` ⇒ sin cambio de efecto (la regla no los toca).
* Cero cambios en los demás bloques: los 5 inline del payload no declaran `read` (medido: 0), así que el
  global decide; añadir la regla no reabre ningún `allow` existente.
* El JSON sigue válido tras la inserción (mismo guard del test de payload) y `docs/SECURITY.md` pasa a
  nombrar el fichero, no el directorio `config/`.

### Tabla de impacto (inventario anterior → destino)

| ruta:línea | qué hace hoy | destino con esta enmienda |
| --- | --- | --- |
| `obsidian-workspace/opencode.json:1506` | `read *` allow global (última regla que casa para la ruta de config) | + 3 reglas nuevas tras él: deny de la config, deny del backup, allow del `.example` |
| `obsidian-workspace/opencode.json:1512,1517,1522` | `*.env` / `*.env.*` deny, `*.env.example` allow | patrón replicado (anclado a la ruta, no a la extensión) |
| `tests/unit/test_payload_permissions.py:51,206-208` | `GAP_READ_PATH = ".tepochcalli/config/tepochcalli.toml"` + aserto `allow` (GAP declarado) | ruta nueva + aserto `deny`; probes del `.example` y del backup |
| `crates/tepochcalli/src/application/maintenance.rs:61` | `BACKUP_PREFIX = ".tepochcalli-backup-"` dentro del vault | justifica la regla de backup (la clave sobrevive al Remove en esa carpeta) |
| `docs/TECH_DEBT.md:97` | TD-75: GAP de permisos sobre la config con `api_key` | se cierra en S7 con esta regla y su test |

## Enmienda 2026-12-02 (Accepted)

**Status: Accepted 2026-12-02** — decisión del dueño en C4.5 (`docs/BACKLOG.md` §8). La regla de la
§Enmienda 2026-12-01 **sigue vigente**: `read` con `effect: deny` sobre
**`.tepochcalli/tepochcalli.toml`** (raíz del runtime), más el `deny` del backup y el `allow` del
`.example`, con aplicación en **S7**; no se reabre el GAP ni se vuelve a `config/`.

* El registro de `trust_remote_code` **por `id`+SHA** no cambia estas tres reglas: la config sigue
  llevando `api_key` en claro con `600` y sigue siendo ilegible para los 5 agentes.
* Config vieja: **sin aviso**, sin migración ni `tepochcalli config --migrate` (ADR-021
  §Preguntas abiertas); la ruta vieja no recibe ninguna regla nueva.

## Enmienda 2026-12-03 — espejo `shell` del TOML (orden del dueño)

**Orden del dueño 2026-12-03:** extender las 3 reglas `read` de la §Enmienda 2026-12-01 a la
superficie `shell`, porque un agente puede eludir el `deny` de lectura con `cat` u otros comandos de
terminal. Se insertan 5 reglas en el bloque global de `obsidian-workspace/opencode.json` detrás de
`* ./.env.example allow` y antes de `* .npmrc` (mismo patrón que el bloque `.env`): deny de la ruta,
deny de `./`, deny del backup `.tepochcalli-backup-*`, y los dos allow del `.example` trackeado al
final para que last-match-wins lo mantenga legible. Total: **323** reglas globales (las 321 del
`shell` más las 2 `edit` del runtime, 2026-12-03); sin cambios en los bloques inline, en el bloque
MCP ni en los probes existentes. Cobertura:
`tests/unit/test_payload_permissions.py::test_tepochcalli_config_is_denied_via_shell` (5 agentes) y
`::test_tepochcalli_runtime_edit_policy_is_pinned` (5 agentes, con el límite del `edit` inline
declarado).
