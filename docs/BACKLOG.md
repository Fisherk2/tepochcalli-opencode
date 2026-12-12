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
> fichero enlaza de vuelta a este índice, que mantiene §1 (propósito y criterios C1–C7) y §7
> (política). El registro de cambios vive en [CHANGELOG.md](../CHANGELOG.md).

| Fichero | Secciones y contenido | Líneas (2026-12-01) |
| ------- | ---------------------- | ------------------- |
| [backlog/historias-base.md](backlog/historias-base.md) | §2 (tabla completa US-001…US-010 y US-H1…US-H11; detalle de US-001…US-010 y US-H1…US-H4), §3 Q&A (Q-001…Q-006), §6 FAQs | 235 |
| [backlog/wizard-flujo-destino.md](backlog/wizard-flujo-destino.md) | §2 «Wizard de instalación: flujo destino (2026-11-18)»: preámbulo de decisiones (canal `uvx`, TUI full-screen) + US-H5…US-H11; **sustituido en la interfaz por el flujo consola 2026-12-01** (se conserva sin borrar) | 110 |
| [backlog/wizard-cli-flujo-consola.md](backlog/wizard-cli-flujo-consola.md) | **Requisito principal 2026-12-01**: US-V01…US-V18 con criterios por pantalla, grafo de transiciones, reglas transversales (consola, Ctrl+C, `remove`, embedders, descarga, config) y dependencias declaradas | 380 |
| `backlog/wizard-cli-instantanea-dueno-2026-12-01.md` (enlace retirado: fichero borrado) | Apéndice: instantánea congelada del pegado del dueño 2026-12-01 (pantallas V-01…V-18 + bloque `**Workflow**`), íntegra byte a byte en bloque `text` — **ELIMINADA por orden del dueño 2026-12-07 (Q7)**; el fichero está borrado del árbol y su referencia se retira como guía vigente (D-020): la norma visual pasa a ser `wizard-cli-vistas.md`; el registro histórico vive en [CHANGELOG.md](../CHANGELOG.md) y en git | 499 |
| [backlog/decisiones.md](backlog/decisiones.md) | §4 D-001…D-010 (histórico sin reescribir) + D-011/D-012/D-013 nuevas (Proposed) + anexo «Mapeo de módulos de Codice a Rust (R-016)», materializado como requisito con `cli/`, `application/`, `domain/`, `adapters/` | 53 |
| [backlog/referencias.md](backlog/referencias.md) | §5 R-001…R-017 (sin reescribir) + R-018…R-022 (huggingface_hub 1.33.0, no-resume, API viva HF, OpenCode Go; guía dev-solve **descartada**) | 43 |
| [backlog/wizard-cli-vistas.md](backlog/wizard-cli-vistas.md) | Guía visual del dueño 2026-12-07: pantallas V-01…V-19 (entra V-19 «Gestión de dependencias») + Appflow por operación; **norma visual vigente** | 539 |
| [backlog/wizard-etapas-instalacion.md](backlog/wizard-etapas-instalacion.md) | Solicitud del dueño 2026-12-07 + cuestionario Q1–Q7 **respondido**: etapas por operación, `MODEL_DIR` canónico (plural), CLI de HF vía `uvx`, backup de Update, acumulación de modelos, log por niveles (tracing autorizado), vistas = norma; decisiones D-014…D-020 | 305 |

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
  sustituciones se registran en la columna `Replaces` de §4 y en [CHANGELOG.md](../CHANGELOG.md).
- Todo fichero del split enlaza de vuelta a este índice con ruta relativa.
- Si una sección supera de nuevo el umbral, se subdivide y se registra en
  [CHANGELOG.md](../CHANGELOG.md), sin tocar IDs.

Estado `frozen`: instantánea congelada de `docs/UH.md` (345 líneas) por orden de Fisherk2; §2 conserva el texto original y §4 fue resumido el 2026-11-25 conservando los 10 IDs de decisión.
Adenda 2026-11-19: formalización vía [ADR-014](adr/adr-014-distribucion-uvx-pypi.md)/[ADR-015](adr/adr-015-dispositivo-inferencia-wizard.md) *Accepted* y enmiendas *Accepted* de `spec-installer-wizard`/`spec-embeddings`.
Adenda 2026-11-20: edge cases R-offline-1..4 en US-H6/H7/H9, decisión D-009 y [ADR-016](adr/adr-016-resiliencia-offline-y-rollback.md), aprobados sin reescribir la instantánea.
Citas con número de línea retiradas a anclas de este fichero; el contenido es el mismo, solo cambia el contenedor.

Adenda 2026-12-01: split de §2–§6 a `docs/backlog/` (§7 reescrita con la medición real; ver
tabla de índices arriba). La instantánea del dueño 2026-12-01 (flujo consola V-01…V-18 + bloque
`**Workflow**`) fue eliminada por orden del dueño 2026-12-07 (D-020); la norma visual es
`docs/backlog/wizard-cli-vistas.md`. Notas anteriores intactas.
