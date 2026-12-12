# Decisiones — §4 (D-001…D-020) y anexo de módulos

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md). Las filas D-001…D-010 no se reescriben:
> quedan como histórico. D-011/D-012/D-013 son decisiones del dueño del 2026-12-01,
> formalizadas en ADR-019/ADR-020/ADR-021 (**Accepted 2026-12-01**, FTR concedido por el dueño).
> D-014…D-020 son decisiones del dueño del 2026-12-07 (ola «etapas por operación»,
> [wizard-etapas-instalacion.md](wizard-etapas-instalacion.md)), formalizadas en
> [ADR-023](../adr/adr-023-instalacion-por-etapas.md)/[ADR-024](../adr/adr-024-update-backup-merge.md)
> **Accepted 2026-12-07** (FTR del dueño concedido el 2026-12-07).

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
| D-011 | Interfaz del wizard: CLI de consola con prompts inline (Fisherk2, 2026-12-01) | TUI full-screen (`ratatui 0.30`/`crossterm 0.29`, D-006); CLI inline (`dialoguer 0.12` + `indicatif`) | **CLI de consola**: bloques secuenciales con limpieza entre pantallas (`\x1b[H\x1b[2J\x1b[3J`, misma terminal, sin alternate-screen ni espera de tecla), ↑/↓/Tab/Enter en menús, **Esc** ⇒ menú principal (en cajas de texto y vistas de operación ⇒ V-18), Ctrl+C ⇒ exit 41 en prompt / rollback si escribe o descarga | [ADR-019](../adr/adr-019-asistente-cli-consola.md) Accepted 2026-12-01 + enmiendas 2026-12-02/04: V-18 avisa y admite salida forzada, V-05 sale 41 sin rollback, **UI en inglés**, Esc en cajas de texto ⇒ menú | D-006 (TUI full-screen) |
| D-012 | Embedders sin default + descarga agnóstica (Fisherk2, 2026-12-01) | MiniLM preseleccionado (`presets.toml`, ADR-006 §4.1/D7.1); catálogo sugerido sin preselección | **Sin modelo default**: el usuario teclea el ID de HuggingFace o elige API; catálogo solo sugerente; descarga `huggingface_hub` 1.33.0 **sin reanudación entre procesos**, `%` por `dry_run=True` (nunca `size_mb` de preset) | [ADR-020](../adr/adr-020-catalogo-embedders-sin-default.md) Accepted 2026-12-01; R-019/R-020; los ejemplos Mistral/Qwen son solo sugerencias del prompt (gate `test-embed`) | ADR-006 §4.1 / D7.1 (default en US-H9) |
| D-013 | Config en la raíz del runtime (Fisherk2, 2026-12-01) | `.tepochcalli/config/tepochcalli.toml` (layout D2); `.tepochcalli/tepochcalli.toml` | `tepochcalli.toml` en la raíz de `.tepochcalli/`; `api_key` en claro con permisos `600`, gitignored por fichero; modelos en `.tepochcalli/models/` | [ADR-021](../adr/adr-021-config-tepochcalli-toml.md) Accepted 2026-12-01 | `.tepochcalli/config/` (layout D2) |
| D-014 | Etapas por operación del wizard CLI (Fisherk2, 2026-12-07) | conservar F1–F8 reetiquetado; etapas I/U/C/D/R con literales UI en inglés | **Install** I1–I5 (`Copying workspace files…` → `Downloading embedding model…` → `Writing configuration…` → `Creating virtual environment…` → `Installing dependencies…`); **Update** U1–U5 (`Backing up configurations…` / `Updating configuration…` / `Copying workspace files…` / `Updating virtual environment…` / `Updating dependencies…`); **Change** C1–C3 (`Scanning installed models…` / `Downloading embedding model…` / `Writing configuration…`); **Delete** D1–D3 (`Scanning installed models…` / `Deleting embedding model…` / `Clearing configuration…`); **Remove** R1–R4 (`Scanning installed models…` / `Removing harness files…` / `Removing embedding models…` / `Removing runtime files…`) | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) Accepted 2026-12-07; V-01…V-19 intactas; `--non-interactive` acepta V-19 con WARN, `--skip-model` omite I2 | Orden F1–F8 y parte de D-012 |
| D-015 | `MODEL_DIR` canónico (Fisherk2, 2026-12-07) | literal de código `.tepochcalli/models/`; variable en `tepochcalli.toml`; variable en el `environment` de `opencode.json` | `MODEL_DIR` vive en `opencode.json → mcp.servers["tepochcalli-rag"].environment`; default **`.tepochcalli/models`** (plural); relativa al vault o absoluta dentro (B′: escape ⇒ `VALIDATION_ERROR`); lo leen wizard, MCP y flow; layout `<MODEL_DIR>/<slug>@<sha>/` | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.3 Accepted 2026-12-07 (TD-84 corregida en implementación) | none (resucita la variable muerta del `opencode.json`) |
| D-016 | Descarga del modelo vía CLI de HuggingFace (Fisherk2, 2026-12-07) | conservar `snapshot_download` en proceso; subprocess `hf download` vía `uvx` | `uvx --from "huggingface_hub==1.33.0" hf download <id> --revision <sha-40> --exclude onnx/*,openvino/*,openvino_model.*,*.h5,*.onnx,*.msgpack --local-dir <MODEL_DIR>/<slug>@<sha>` desde `state_dir()`; tqdm del stderr ⇒ barra; total por `--dry-run` (sin red ⇒ sin `%`); sin reanudación entre procesos | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.4 Accepted 2026-12-07; errata: el extra `huggingface_hub[cli]` no existe en v1.33.0 | D-012 en su vehículo de descarga (ADR-020 §4.3/§4.6) |
| D-017 | Backup de Update, merge Install con payload ganando y alcance de 3 gestionados (Fisherk2, 2026-12-07) | backup universal; sin backup (ADR-022 íntegro); backup acotado a Update | U1 copia `tepochcalli.toml`+`opencode.json` a `.tepochcalli-backup-<UTC>/` (gitignored) antes de pisarlos; Update solo `.tepochcalli/`+`.opencode/`+`opencode.json` (AGENTS.md/.gitignore fuera, salvo las 2 líneas staging/backup solo si faltan); Install = unión de árboles con payload ganando y extras del usuario sobreviven; sin backup en Install/Remove; `MODEL_DIR` nunca tocado | [ADR-024](../adr/adr-024-update-backup-merge.md) Accepted 2026-12-07; reemplazo parcial de ADR-022 | ADR-022 §2 (solo Update) y D-008 |
| D-018 | Log por niveles estilo syslog (Fisherk2, 2026-12-07) | `install-<pid>.log` plano (b10); stack `tracing` con capas archivo+trail | `tracing 0.1.44` + `tracing-subscriber 0.3.23` + `tracing-appender 0.2.5` (**autorizadas por el dueño**): archivo en `state_dir()/tepochcalli/`, trail `[HH:MM:SS.mmm LEVEL etapa]`, betas ⇒ DEBUG / estables ⇒ WARN, override `RUST_LOG`/`TEPOCHCALLI_LOG`, scrub de `hf_`/`sk-` en archivo y trail | Sin ADR (observabilidad reversible); contrato en `specs/spec-installer-wizard.md` §Enmienda 2026-12-07 | none (deps aprobadas 2026-12-07) |
| D-019 | Acumulación de modelos: retiro del auto-GC D8.4 (Fisherk2, 2026-12-07) | auto-GC post-swap con `--keep-previous`; acumulación sin GC | Los modelos **se acumulan** en `MODEL_DIR`; `Delete model` (D2) y `Remove` (R3) son las únicas rutas de borrado; `--keep-previous` **muere**; V-17 lista modelos y avisa «índice obsoleto hasta `index_refresh`» (`E_MODEL_MISMATCH` vigente) | [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.5 Accepted 2026-12-07; retiro de `embedder_gc.rs` (TD-85) | D8.4 §5 de ADR-008 (auto-GC) |
| D-020 | Vistas normativas V-01…V-19 y muerte de la instantánea (Fisherk2, 2026-12-07) | conservar instantánea congelada 2026-12-01 como guía; nombrar norma visual el fichero de vistas | **`docs/backlog/wizard-cli-vistas.md` (V-01…V-19) es la norma visual definitiva** (entra V-19); la instantánea del dueño 2026-12-01 queda **ELIMINADA** (Q7) y su referencia se retira; `wizard-cli-flujo-consola.md` y `docs/APPFLOW.md` se corrigen a las vistas | [wizard-etapas-instalacion.md](wizard-etapas-instalacion.md) §6 D-020/Q7; refs en [ADR-023](../adr/adr-023-instalacion-por-etapas.md) §4.1 | instantánea `wizard-cli-instantanea-dueno-2026-12-01.md` (eliminada) |

Filas antiguas sin reescribir: D-006 queda **sustituida por D-011** (columna `Replaces`) y
D-005/D-007/D-008/D-009 siguen vigentes, adaptadas al teclado de consola. **D-011…D-013 son
Accepted 2026-12-01** y **D-014…D-020 Accepted 2026-12-07** (FTR del dueño; ADR de la ola:
[ADR-023](../adr/adr-023-instalacion-por-etapas.md)/[ADR-024](../adr/adr-024-update-backup-merge.md)).
D-016/D-017/D-019 reemplazan **partes** de D-012/ADR-020, ADR-022/D-008 y D8.4 §5, siempre con
enmienda-puntero al final del ADR Accepted afectado (ninguno se re-edita).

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
