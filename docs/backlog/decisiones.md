# Decisiones — §4 (D-001…D-013) y anexo de módulos

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md). Las filas D-001…D-010 no se reescriben:
> quedan como histórico. D-011/D-012/D-013 son decisiones del dueño del 2026-12-01,
> formalizadas en ADR-019/ADR-020/ADR-021 (**Accepted 2026-12-01**, FTR concedido por el dueño).

## 4. Decisions, options and alternatives

| ID | Decision | Options considered | Chosen option | Rationale | Replaces [decision ID] |
| ---- | --------- | ------------------- | -------------- | ---------- | ----------------------- |
| D-001 | Elección de motor RAG | CocoIndex; LEANN; LightRAG; RAG-Anything; PageIndex | CocoIndex | Motor ya construido, fácil de instalar y documentado; sin crear un RAG desde cero. | none |
| D-002 | Almacén vectorial de embeddings | LanceDB; ChromaDB; pgvector | LanceDB embebido (ADR-002) | Base vectorial embebida, sin interferir con Obsidian. | none |
| D-003 | Convertidor a Markdown vía MCP | markitdown vía MCP; anydoc como fallback | markitdown + guía MCP en `obsidian-workspace/opencode.json` | El usuario quiere convertir recursos a markdown; el MCP hace la conversión. | none |
| D-004 | Frontera del conversor (Fisherk2, 2026-10-30) | Solo `00-resources/`; vault completo; directorios externos | **B′ — frontera = el vault completo, nada fuera** | Dentro del vault; fuera ⇒ `VALIDATION_ERROR` (estilo D16). Enmienda en spec-markitdown/spec-mcp-server (Phase 3.5). | Extiende D16 al OUTPUT |
| D-005 | Canal de distribución del instalador (Fisherk2, 2026-11-18) | bunx; pnpm; cargo binstall/cargo-dist; `uvx` | Canal único `uvx tepochcalli` (maturin `bindings = "bin"`, spec-installer-wizard); refresco `uvx --refresh tepochcalli` | ADR-014 Accepted 2026-11-19; canal operativo con ruedas en PyPI (0.1.0b1/b2). | cargo binstall/cargo-dist (ADR-013/ADR-003) |
| D-006 | Interfaz del wizard | `dialoguer` line-based (D23); TUI full-screen con botones (`ratatui`) | TUI full-screen (dependencia) | Bloqueos como botones deshabilitados con razón visible; enmienda futura de spec/ADR. | D23 (`dialoguer` line-based) |
| D-007 | Versión canónica instalada | `Cargo.toml = 0.1.0-beta.1`; `.tepochcalli/pyproject.toml = 0.1.0` | `.tepochcalli/pyproject.toml` (wizard gestionado por `uvx`) | Comparación semver; alineada a `0.1.0` el 2026-11-19 (cierra TD-45). | none (divergencia alineada) |
| D-008 | Alcance destino de `Update`/`Desinstall` (H7/H8) | Alcance vigente (F3 no sobrescribe; uninstall solo `.tepochcalli/`); destino con aviso y respaldo | `Update` sobrescribe `.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json`, `AGENTS.md`; `Desinstall` remueve `.opencode/`, `.tepochcalli/`, `opencode.json` | Amplía el alcance vigente; enmienda futura (preámbulo, spec-installer-wizard). | Alcance vigente (F3/uninstall) |
| D-009 | Resiliencia offline y rollback cancelable (H6/H7/H9; Fisherk2 2026-11-20, ADR-016) | Cancelar con rollback; modo degradado; instalación parcial reanudable | **Cancelar con rollback** (R-offline-1..4) | Sin red o cancelación ⇒ workspace intacto, sin modelo a medias; degradado solo en runtime. **Puntero 2026-12-04:** el mecanismo de rollback es el **staging atómico** de [ADR-022](../adr/adr-022-instalacion-staging-atomico.md) (sin journal ni backup); preflight, cancelación tipada y frontera con `degraded` siguen vigentes. | none |
| D-010 | Flujo de ramas y gate CI/CD beta.1 (Fisherk2 2026-11-23) | PR→`develop`→CI→squash; trunk-based; gitflow `release/*`; `just ci` en CI | PR→`develop`→CI <10 min→squash; promoción a `main` por PR; `just ci` solo local (`ci.yml`) | Contribuidor único ⇒ historial lineal; Actions cobra por tiempo; suite completa antes de lanzar. | none |
| D-011 | Interfaz del wizard: CLI de consola con prompts inline (Fisherk2, 2026-12-01) | TUI full-screen con botones (`ratatui 0.30` + `crossterm 0.29`, D-006); CLI inline con prompts (`dialoguer 0.12` + `indicatif`) | **CLI de consola**: bloques secuenciales con limpieza entre pantallas desde el 2026-12-04 (`\x1b[H\x1b[2J\x1b[3J` sobre la misma terminal, sin alternate-screen ni espera de tecla; antes «scroll natural sin `Clear`»); ↑/↓/Tab/Enter en menús; **Esc** en menús e inputs vuelve al menú principal sin cancelar (cajas de texto, 2026-12-04) y en vistas de operación ⇒ V-18; Ctrl+C en prompt ⇒ aborta con exit 41 sin rollback, en fase que escribe/descarga ⇒ rollback (V-18, no cancelable) | Pegado del dueño 2026-12-01 (pantallas V-01…V-18 y bloque `**Workflow**`); ADR-019 **Accepted 2026-12-01**; `indicatif` es dependencia nueva y `dialoguer 0.12` ya está declarada en `crates/tepochcalli/Cargo.toml` — ambas sujetas a visto bueno explícito del dueño por la política de dependencias; retiro de `ratatui`/`crossterm` en el mismo ADR. **Puntero 2026-12-02:** [ADR-019](../adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-02 (Accepted) prevalece sobre «V-18 no cancelable»: V-18 avisa y admite salida forzada; V-05 sale con 41 sin rollback. **Puntero 2026-12-04:** [ADR-019](../adr/adr-019-asistente-cli-consola.md) §Enmienda 2026-12-04 (Accepted) deroga «scroll natural / sin Clear»: cada transición V-* limpia la misma terminal. **Puntero 2026-12-04 (b9):** §Enmienda 2026-12-04 (2) (Accepted) fija la **interfaz en inglés** y Esc en cajas de texto ⇒ menú. | D-006 (TUI full-screen) |
| D-012 | Embedders sin default + descarga agnóstica del modelo (Fisherk2, 2026-12-01) | Default preseleccionado MiniLM con `presets.toml` (ADR-006 §4.1 / D7.1, US-H9); catálogo sugerido sin preselección | **Sin modelo default preseleccionado**: el usuario escribe el ID de HuggingFace o elige API (OpenCode Go); el catálogo solo sugiere para trabajos pesados — `mistralai/Mistral-Multimodal-Embed-1B` (1.241.620.224 params BF16 ⇒ ~2,48 GB; etiqueta HF `embeddings`; `custom_code` ⇒ requiere `trust_remote_code`; `lastModified` 2026-12-01 ⇒ repo mutable, pineo por SHA obligatorio) y `Qwen/Qwen3-Embedding-8B` (7.567.295.488 params BF16 ⇒ ~15,1 GB en 4 shards; etiqueta `text-embeddings-inference`; 4096 dims ⇒ re-index completo; excede el prerequisito F1 de RAM ≥ 8 GB); descarga con `huggingface_hub` 1.33.0 en proceso, **sin reanudación entre procesos**, total del % por `dry_run=True` (nunca `size_mb` del preset) | ADR-020 **Accepted 2026-12-01**; mediciones R-019/R-020. El filtro de etiquetas de V-11 (`other=embeddings`, `text-embeddings-inference`, `text-embeddings`, `embedding`) queda como requisito **y** como límite declarado: no es una guarda de seguridad. | ADR-006 §4.1 / D7.1 (default preseleccionado en US-H9) |
| D-013 | Config del usuario en la raíz del runtime (Fisherk2, 2026-12-01) | `.tepochcalli/config/tepochcalli.toml` (layout D2); `.tepochcalli/tepochcalli.toml` en la raíz | `tepochcalli.toml` se genera en `.tepochcalli/tepochcalli.toml`: el directorio `config/` desaparece del layout; `api_key` del proveedor en claro, permisos `600`, gitignored por fichero; V-12 muestra dónde queda la clave para rotarla; el modelo se instala en `.tepochcalli/models/` | ADR-021 **Accepted 2026-12-01**. Nota de ambigüedad: el dueño identifica la ubicación sustituida como «la `config/` de D11»; §4 no tiene fila D-011 previa y el D11 registrado en `docs/WORKFLOW.md` concierne a la CLI de cocoindex — se toma como la ubicación `.tepochcalli/config/` del layout D2 (`specs/spec-vault-structure.md`, `specs/spec-embeddings.md`). | `.tepochcalli/config/` (layout D2, spec-vault-structure) |

Filas antiguas sin reescribir: D-006 queda **sustituida por D-011** en la interfaz (la columna
`Replaces` de D-011 lo consigna) y permanece en la tabla como histórico; D-005, D-007, D-008 y
D-009 siguen vigentes para el flujo consola (canal `uvx`, versión canónica, alcance
Update/Remove, resiliencia offline), adaptadas al teclado de consola. ADR-019/020/021 en
`docs/adr/` están **Accepted 2026-12-01**; citar aquí como Accepted, nunca como Proposed.

### Anexo — Mapeo de módulos de Codice a Rust (requisito, no implementado)

Requisito de organización (no implementado, R-016) que mapea `cli/`, `application/`, `domain/` y `adapters/`, separando lo común de lo propio.

| Responsabilidad | Referencia en Codice | Destino en Rust |
| :-------------- | :------------------- | :-------------- |
| Detección de versión (`.tepochcalli/pyproject.toml`) | `versionContext.ts` | contexto de `cli/` |
| Comparador semver | `VersionComparator.ts` | service de `domain/` |
| Caso de uso de `update` | use-case de `application/` | `application/` |
| TUI full-screen con estados de botón | `ClackPromptsAdapter.ts` | `adapters/` |
| Cliente de release/versión última | `GitHubRestClient.ts` | `adapters/` |

**Diferencia propia de Tepochcalli:** el wizard gestiona embeddings (selección, instalación y swap en `.tepochcalli/models/`, o API key), sin equivalente en Codice; va en `application/` + `adapters/`.

> **Materializado como requisito (2026-12-01):** el anexo queda vigente con los nombres reales
> de los módulos en `crates/tepochcalli/src/` — `cli/`, `application/`, `domain/`, `adapters/`
> (verificado en el checkout de la rama `fix/tui-issues`; conviven además `config/` y `ports/`).
> Su consumo por el flujo consola se declara en
> [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md) §Dependencias declaradas. La fila «TUI
> full-screen con estados de botón» se relee para el flujo 2026-12-01 como «prompts CLI con
> estados de opción» (D-011 sustituye la interfaz; la ubicación `adapters/` del adaptador de
> prompts no cambia).
