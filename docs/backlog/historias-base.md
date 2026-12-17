# Historias base — §2 (US-001…US-010, US-H1…US-H4), §3 y §6

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md). El texto de estas secciones es la
> instantánea congelada de `docs/UH.md` (345 líneas) migrada el 2026-11-19, sin resumen.
> US-H5…US-H11 (flujo destino TUI) viven en [wizard-flujo-destino.md](wizard-flujo-destino.md);
> el flujo consola 2026-12-01 (US-V01…US-V18) en [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md).

## 2. User stories

| ID | As [role] | I want [action] | So that [benefit] | Priority [high/mid/low] | Complexity [S/M/L] | Status [open/accepted/deferred] | Source [question N] |
| ---- | ---------- | ---------------- | ------------------- | ------------------------- | -------------------- | --------------------------------- | -------------------- |
| US-001 | investigador | un vault Obsidian que no interfiera con mi flujo y con carpetas numeradas | trabajar con notas y PDFs con indexación automática de `00-Resources/` | high | M | accepted | UH §1 / C1, C2 |
| US-002 | investigador | indexación incremental de mis materiales | consultas semánticas con consumo mínimo de tokens | high | L | accepted | UH §1 / C2, C3 |
| US-003 | agente | el servidor MCP `tepochcalli-rag` | consultar el índice vectorial desde Opencode | high | M | accepted | UH §1 / C3, C4 |
| US-004 | usuario | Opencode V2 orquestando el LLM con contexto enriquecido | respuestas citadas sobre mis fuentes | high | M | accepted | UH §1 / C5 |
| US-005 | usuario | un wizard TUI Rust, atómico y versionado | instalar el workspace sin interferir con la meta-configuración del harness | high | L | accepted | Wizard de instalación |
| US-006 | usuario | un convertidor a Markdown vía MCP | convertir recursos propios o URLs a markdown y añadirlos al índice | mid | M | accepted | UH §1 / C7 |
| US-007 | usuario | que el wizard gestione las dependencias automáticamente | empezar a usar el workspace sin instalar nada en el host | high | L | deferred | Q-003, Q-004 |
| US-008 | investigador | los 9 comandos del workflow de investigación | cubrir definición, recolección, evaluación, análisis, citas, redacción, revisión, diseminación y mantenimiento | high | L | accepted | Agent Workflow |
| US-009 | investigador | 5 agentes primarios con roles y permisos definidos | delegar cada fase del workflow a un agente especializado | high | L | accepted | Agent Workflow |
| US-010 | agente | skills de investigación instaladas localmente | tener capacidades de research, OSINT, síntesis, gráficos y Obsidian | mid | M | accepted | UH §skills (14 categorías) |
| US-H1 | investigador | convertir documentos a Markdown con la misma semántica que `local-doc-to-markdown` | reutilizar la conversión conocida con anydoc como fallback | high | M | accepted | H1 (2026-10-30) |
| US-H2 | usuario | respuestas de conversión que no inunden el contexto del LLM | mantener ~200 tokens por respuesta de conversión | high | S | accepted | H2 (2026-10-30) |
| US-H3 | usuario | indicar qué directorio escanear o dónde escribir el resultado | dar órdenes directas de escaneo y conversión dentro del vault | high | M | accepted | H3 / B′ (2026-10-30) |
| US-H4 | agente | una skill espejo de `local-doc-to-markdown` | decidir cuándo y cómo convertir sin adivinar | high | M | accepted | H4 (2026-10-30) |
| US-H5 | usuario | ver versión, estado e instalación del embedder antes de actuar | saber qué gestiona el wizard y qué opciones tengo | high | M | deferred | H5 (2026-11-18) |
| US-H6 | usuario | instalar limpiamente el payload en mi workspace destino | tener el runtime `.tepochcalli/` listo con `cocoindex` y `markitdown` | high | M | deferred | H6 (2026-11-18) |
| US-H7 | usuario | actualizar un workspace con versión anterior | conservar mi trabajo mientras se actualiza el payload | high | M | deferred | H7 (2026-11-18) |
| US-H8 | usuario | remover solo los artefactos del instalador | limpiar el workspace sin tocar mis notas | mid | S | deferred | H8 (2026-11-18) |
| US-H9 | usuario | reinstalar o cambiar el modelo embedder sin reinstalar el workspace | gestionar modelos locales y API keys con transparencia de hardware | high | L | deferred | H9 (2026-11-18) |
| US-H10 | usuario | salir del wizard sin cambios | abortar sin materializar ni modificar nada | low | S | deferred | H10 (2026-11-18) |
| US-H11 | usuario | que el instalador se cierre de forma confirmada y amable | terminar la operación con agradecimiento a Tepochcalli | low | S | deferred | H11 (2026-11-18) |

Los detalles literales de cada historia se conservan en las subsecciones siguientes; el texto de H1–H11 y de las tablas y diagramas del workflow es el de la fuente original, sin resumen. (Split 2026-12-01: las subsecciones US-H5…US-H11 viven en [wizard-flujo-destino.md](wizard-flujo-destino.md); las filas US-V01…US-V18 del flujo consola 2026-12-01, en [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md).)

### US-005 — Wizard de instalación

Utilizaremos un TUI en forma de instalador atomico y versionado para descargar el workspace de obsidian, en el cual incluirá todo lo mencionado anteriormente, desarrollado en Rust.
Esto con el fin de no interferir con la meta-configuración del harness de desarrollo, tengo un proyecto con la misma arquitectura de instalación con un gestor de paquetes:

<https://github.com/Fisherk2/codice-opencode>

En el, los archivos que se instalan están en un directorio llamado `template/`, nosotros haremos lo mismo, todo el contenido que este en `obsidian-workspace/` se instalara al usuario con los requisitos mencionados

El directorio `obsidian-workspace/` debe contener obligatoriamente los siguientes directorios:

- `00-Resources/`: Es donde el usuario debe añadir sus recursos que deben ser embebidos, podríamos dejarlo vacio o con un markdown y un PDF con información de muestra para testear el RAG, es mas que nada un placeholder
- `.opencode/`: Es donde se configurara el harness, debe incluir el directorio de skills, comandos y agentes (Proximamente un [plugin](https://opencode.ai/v2/docs/build/plugins/) o tool para asegurar la utilizacion del MCP)
- `opencode.json`: Es el archivo de configuración general del harness, solo de tu parte, me vas a ayudar como añadir el [MCP](https://opencode.ai/v2/docs/mcp-servers/) de forma local.
- `.<Directorio con el nombre del motor RAG>/`: Es donde estará el motor RAG.
- `AGENTS.md`: Es el archivo de instrucciones para los agentes de IA, que servirá como system prompt. En el debe estar establecido como usar el Vault, que herramientas debe utilizar y que recursos debe consultar para entregarle al usuario la mejor respuesta a sus peticiones. Debe priorizar primero usar el MCP que se diseñara para conectar el motor RAG con Opencode, después puede utilizar las herramientas restantes u otros MCPs que el usuario pueda configurar. Este archivo puede ser modificable por el usuario al gusto, así que en ese sentido no podemos restringir su modificación (Para implementaciones futuras, dejaremos este fichero solo con un placeholder cuando añadamos un [plugin](https://opencode.ai/v2/docs/build/plugins/) o tool que pueda utilizar el RAG con Opencode)

### US-007 — Instalación de dependencias

La gestión de dependencias y su instalación automática por el wizard se plantea en la deuda cognitiva (Q-003 y Q-004, §3): el usuario no debe instalar dependencias en su host nativamente y el instalador debe ser ready-to-use para Opencode. La fuente no cierra estas preguntas, por lo que la historia queda `deferred`; las decisiones de canal y runtime que sí están documentadas se registran en §4.

### US-008 — Agent Workflow: 9 comandos del workflow de investigación

Para enriquecer el flujo de trabajo del workspace tenemos que diseñar estos comandos y agentes para la metodologia de investigacion general

| Comando       | Fase Metodológica         | Descripción y Propósito Formal                                                                                                                                                  |
| :------------ | :------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `/rubric`     | **Definición**            | Genera la matriz de investigación: define la pregunta central, objetivos, alcance, criterios de inclusión/exclusión de fuentes y la metodología a aplicar.                      |
| `/research`   | **Recolección**           | Ejecuta la búsqueda exhaustiva de información en fuentes autorizadas, extrayendo datos, citas y contextos relevantes según la rúbrica.                                          |
| `/validate`   | **Evaluación Crítica**    | Analiza la información recopilada para detectar contradicciones, sesgos, obsolescencia y verifica la autoridad de las fuentes. Genera un informe de calidad de datos.           |
| `/synthesize` | **Análisis**              | Estructura la información validada en ejes temáticos, identifica patrones y genera el esquema lógico (outline) que guiará la redacción.                                         |
| `/cite`       | **Gestión Bibliográfica** | Compila, formatea (APA, MLA, Chicago, etc.) y vincula todas las referencias utilizadas, asegurando la trazabilidad de cada afirmación.                                          |
| `/draft`      | **Redacción**             | Redacta el documento inicial siguiendo el esquema de `/synthesize`, integrando las citas gestionadas por `/cite`.                                                               |
| `/review`     | **Refinamiento**          | Simula una revisión por pares. Evalúa el borrador en busca de faltas ortográficas, coherencia argumentativa, claridad y sugiere mejoras sustantivas.                            |
| `/transform`  | **Diseminación**          | Convierte la investigación en formatos específicos solicitados: hoja de cálculo (CSV/Excel para datos), cuaderno de Python (Jupyter para análisis), presentación o mapa mental. |
| `/update`     | **Mantenimiento**         | Permite inyectar nueva información o corregir datos específicos en el documento final sin tener que reiniciar todo el flujo de trabajo.                                         |

```mermaid
graph TD
    A[Usuario: Define tema] -->|/rubric| B(Matriz de Investigación)
    B -->|/research| C[Recolección Exhaustiva de Datos]
    C -->|/validate| D{¿Datos válidos y sin contradicciones?}
    D -->|No| C
    D -->|/synthesize| E[Estructuración y Análisis]
    E -->|/cite| F[Gestión de Referencias Bibliográficas]
    E -->|/draft| G[Redacción del Borrador Inicial]
    G -->|/review| H{¿Cumple estándares de calidad?}
    H -->|No: Correcciones| E
    H -->|Sí| I[Documento Final Validado]
    I -->|/transform| J[Salidas Múltiples: CSV, Python, Markdown, PDF]
    I -->|/update| K[Actualización Puntual de Contenido]

    style B fill:#e1f5fe,stroke:#01579b
    style D fill:#fff9c4,stroke:#fbc02d
    style H fill:#fff9c4,stroke:#fbc02d
    style I fill:#e8f5e9,stroke:#2e7d32
```

```mermaid
graph TD
    subgraph "Fases de la Revisión Sistemática (Metodología Profunda)"
        F1[1. Definición del Protocolo]
        F2[2. Búsqueda Exhaustiva de Literatura]
        F3[3. Selección y Evaluación Crítica]
        F4[4. Extracción y Síntesis de Datos]
        F5[5. Redacción y Reporte]
        F6[6. Revisión por Pares y Publicación]
    end

    subgraph "Comandos del Workspace Opencode"
        C1(/rubric)
        C2(/research)
        C3(/validate)
        C4(/synthesize)
        C5(/cite)
        C6(/draft)
        C7(/review)
        C8(/transform)
    end

    F1 === C1
    F2 === C2
    F3 === C3
    F4 === C4
    F5 === C5
    F5 === C6
    F6 === C7
    F6 === C8

    style F1 fill:#f3e5f5,stroke:#4a148c
    style F3 fill:#f3e5f5,stroke:#4a148c
    style F6 fill:#f3e5f5,stroke:#4a148c
```

### US-009 — Agentes Primarios

| Nombre del Agente Primario                      | Justificación Histórica                                                                                                                                                                                                                    | Propósito en el Workflow                                                                                                                                                                                                                 | Comandos Asignados                                               | Permisos                                                                                                                                                                                                            |
| :---------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Kukulkán**<br>*(Agente General / Orquestador)*| En la mitología maya, es el dios supremo, creador y patrono del conocimiento, la escritura y la sabiduría. Actúa como la fuente primordial de guía y el puente entre lo divino (el sistema) y los sacerdotes (los agentes especializados). | Es la interfaz principal con el usuario. Resuelve dudas generales, ofrece sugerencias contextuales, explica el estado del workspace y enruta las solicitudes hacia los agentes especializados sin ejecutar el pipeline de investigación. | **Ninguno**<br>*(Gestión de interacción general y enrutamiento)* | **Lectura/Escritura (Contexto):** Puede leer el estado general del workspace para ofrecer sugerencias informadas y hacer revisiones.                                                                                |
| **Nezahualcóyotl**<br>*(El Arquitecto)*         | Rey poeta de Texcoco, reconocido por su profunda filosofía, su genialidad en la ingeniería hidráulica y la codificación de leyes. Representa la visión estratégica, el diseño estructural y el orden lógico.                               | Define el alcance de la investigación, diseña la metodología y estructura el esqueleto lógico (outline) del conocimiento antes de su ejecución.                                                                                          | `/rubric`<br>`/synthesize`                                       | **Lectura/Escritura (Planificación):** Puede crear y modificar documentos de planificación (rúbricas, esquemas, planes de estructura). Sin acceso a la web ni a la redacción final.                                 |
| **Pochteca**<br>*(El Explorador)*               | Mercaderes de larga distancia del Imperio Mexica. Su función secundaria y más crítica era actuar como los "ojos y oídos" del Tlatoani, recopilando inteligencia y datos de territorios lejanos sin alterar su propio entorno.              | Navega la web, busca información y extrae datos crudos de fuentes externas según los parámetros estrictos definidos por Nezahualcóyotl.                                                                                                  | `/research`                                                      | **Solo Lectura (Workspace) / Navegación (Externo):** Acceso total a MCPs y herramientas de búsqueda, navegadores y lectores de documentos. **Estrictamente sin permisos de escritura** en el workspace del usuario. |
| **Chilam**<br>*(El Auditor)*                    | Título del sumo sacerdote y profeta maya. Los *Chilam Balam* eran los libros sagrados donde estos sabios compilaban, validaban y preservaban el conocimiento histórico, astronómico y médico, filtrando la verdad.                         | Evalúa la calidad de los datos, detecta contradicciones, formatea las citas bibliográficas y realiza la revisión por pares del contenido para asegurar su veracidad y coherencia.                                                        | `/validate`<br>`/cite`<br>`/review`                              | **Lectura (Total) / Escritura (Auditoría):** Lee todos los datos y borradores. Solo puede escribir en archivos de registro de auditoría, bases de datos de citas o notas de revisión.                               |
| **Tlacuilo**<br>*(El Ingeniero)*                | El escriba y artesano náhuatl (*tlacuiloa*: escribir/pintando). Era el maestro de los formatos, los pigmentos y el plasmar físicamente el conocimiento en los códices, adaptándolo a la materia (piedra, papel amate, piel).               | Materializa la investigación. Redacta el texto final, formatea los documentos y transforma los datos en los artefactos técnicos solicitados (Markdown, CSV, cuadernos de Python).                                                        | `/draft`<br>`/transform`<br>`/update`                            | **Lectura/Escritura (Workspace):** Permisos exclusivos para crear, sobrescribir y modificar los archivos finales en el workspace (documentos, hojas de cálculo, código). Sin acceso a la navegación web.            |

### US-010 — Skills de investigación (14 categorías)

Para las skills, necesitamos que cargues la skill `find-skills` para encontrar las skills mas apropiadas:

- Research
- Investigacion
- OSINT de busqueda exhaustiva de información y recursos
- Seleccion y evaluacion critica
- Extraccion y sintesis de datos
- Redacción y Reporte de investigación
- Definición de protocolo de investigación
- Revisión por pares
- Transformación de datos a hojas de calculo
- Graficación y Analisis de datos (Jupyter Notebook y R)
- LaTeX
- Administración de Vaults de Obsidian
- Sintaxis Markdown
- Diagramas Mermaid, Graphviz y PlantUML

Instala las skills de forma local, no global, en el proyecto y lo que se descargo muevelo al directorio `obsidian-workspace/.opencode/skills`.

Revisa que no halla skills redundantes o duplicadas.

### Historias de conversión Markdown + skill tepochcalli-mcp (2026-10-30)

### US-H1 — Paridad anydoc

Como investigador quiero convertir documentos a Markdown con la misma semántica que la skill `local-doc-to-markdown`.

- La tool expone `convert_document(path[, output_path, format])`, `convert_base64` y `list_formats` con la misma semántica que `local-doc-to-markdown`.
- La conversión masiva (bulk) escribe a disco vía `output_path` y por el wire viaja solo un resumen.
- anydoc actúa como FALLBACK del conversor.
- Documento escaneado sin capa de texto ⇒ respuesta «OCR no soportado».

### US-H2 — Summary-only

Como usuario quiero respuestas de conversión que no inunden el contexto del LLM.

- La tool devuelve solo `{written_to, source_uri, bytes/chars, preview≤500, truncated}`.
- Coste aproximado de ~200 tokens por respuesta.
- Fallo de fuente ⇒ `SOURCE_UNREACHABLE` con guía de solución, sin parciales al LLM.

### US-H3 — Directorios parametrizados

Como usuario quiero indicar qué directorio escanear o dónde escribir el resultado.

- «Escanea `sources/` e indexa» e «convierte `prueba.docx` a `convertidos/prueba.md`» funcionan como órdenes directas.
- `00-Resources/` sigue siendo el convenio default cuando no se indica otro directorio.
- Decisión de Fisherk2 (2026-10-30, por question tool): **B′ — frontera = el vault completo, nada fuera.** El conversor escanea/escribe en CUALQUIER directorio del vault, jamás en directorios externos; fuera del vault ⇒ error tipado (`VALIDATION_ERROR`, mismo estilo D16). `00-Resources/` sigue siendo el convenio default para fuentes indexables (MCP-first/D9.1); la escritura con `output_path` explícito puede apuntar a cualquier ruta interna del vault. La extensión del dominio D16 al OUTPUT del conversor se formaliza como enmienda spec (`spec-markitdown` §Security + `spec-mcp-server` §Security, cuyo wording D16 sigue pendiente del FTR) o ADR nuevo al aterrizar en Phase 3.5 — las HU se implementan en esa fase.

### US-H4 — Skill `tepochcalli-mcp`

Como agente quiero una skill espejo de `local-doc-to-markdown` para decidir cuándo y cómo convertir.

- La skill incluye Tools, Workflow, Defaults, Error, Rules, tabla de decisión, fallback y summary-only.
- Aterriza local-first; el payload congelado (`obsidian-workspace/`, Phase 4/5) no se toca.
- Catálogo completo de tools que la skill debe indexar (conversor = estado objetivo H1; el standalone se retiró — ver `spec-markitdown.md:58`):

| MCP / servidor | Tool | Para qué sirve |
| :------------- | :--- | :------------- |
| `tepochcalli-rag` | `search` | Búsqueda semántica citada sobre el índice |
| `tepochcalli-rag` | `index_refresh` | Reindexar deltas (solo archivos nuevos/modificados) |
| `tepochcalli-rag` | `add_source` | Convertir URI→markdown, escribir en `00-Resources/` e indexar |
| `tepochcalli-rag` | `rag_status` | Diagnóstico de embedder e índice |
| conversor markitdown (objetivo H1) | `convert_document` | Convertir por ruta (`path` + `output_path`; el MCP escribe a disco) |
| conversor markitdown (objetivo H1) | `convert_base64` | Convertir bytes ya en contexto (requiere `format` o nombre) |
| conversor markitdown (objetivo H1) | `list_formats` | Consultar formatos soportados |
| fallback | anydoc | Solo si el conversor propio falla |

- La sección Tools de la skill lista el catálogo completo anterior con una regla de decisión por tool (cuándo usar cada una sin adivinar); todo futuro MCP/tool del proyecto debe añadirse a esa tabla (única fuente de verdad para el agente).

## 3. Open questions and answers

| ID | Question | Answer | Asked by | Resolved [yes/no] | Date | Affects [story ID] |
| ---- | --------- | ------- | --------- | ------------------- | ----- | ------------------- |
| Q-001 | ¿Que gestor de paquetes me recomiendas utilizar? el en repositorio que te proporcione, he utilizado bunx ya que el instalador funciona con Typescript, pero me gustaria saber si puedo usar el mismo, pnpm, o cargo. | Canal único `uvx tepochcalli` (ADR-014, Accepted 2026-11-19; refresco `uvx --refresh tepochcalli`), en sustitución de bunx/pnpm/cargo; publicado en PyPI: `0.1.0b1` (2026-11-24), `0.1.0b2` (2026-11-25) y `0.1.0b3` (2026-11-25, latest). | Fisherk2 | yes | 2026-10-21 | US-005, US-H5 |
| Q-002 | En caso de utilizar cargo, ¿que condiciones extra debo tener para utilizar su gestor de paquetes? ¿Debo registrarme en algun sitio web para hostear el paquete como lo que se hace con Bunx con npmjs? | Sin objeto: la duda nació de cargo, canal retirado por D-005/ADR-014; el hosting pasó a PyPI (paquete `tepochcalli`, owner Fisherk2), así que no hay registro de cargo que responder. | Fisherk2 | yes | 2026-10-21 | US-005, US-H5 |
| Q-003 | Tanto el MCP como el motor RAG en si mismo puede contener o es en si mismo, una dependencia, ¿Que podemos hacer para gestionar las dependencias a la hora de el usuario instale el workspace? Mi intencion es evitar lo maximo posible que el usuario tenga que instalar dependencias en su host nativamente, preferiblemente como lo que se hace con .venv cuando se desarrolla con Python, pero tampoco hay que hacer que el usuario ejecute comandos extras para comenzar a utilizar el workspace. | uv + venv aislado en `<vault>/.tepochcalli/venv/` con deps pineadas (`uv sync --frozen`); ADR-004 y ADR-017: el usuario no instala Python ni dependencias en el host. | Fisherk2 | yes | 2026-10-21 | US-007 |
| Q-004 | ¿Podemos hacer que el wizard de instalación gestione las dependencias que se instalan de forma automatica sin que el usuario intervenga o instale manualmente las dependencias necesarias para ejecutar el MCP o el motor RAG? El instalador debe ser ready-to-use para Opencode, ¿Es posible que el wizard realiza esa instalacion incluyendo las dependencias o tendremos que establecer en el README del proyecto el paso extra de instalar las dependencias en un entorno seguro (o directamente en el host)? te lo menciono en caso de que el punto anterior no se pueda implementar un entorno virtual y seguro | Sí: F4/F5 instalan y validan Python gestionado, venv y dependencias, y F8 deja el MCP apuntando al venv; único paso del usuario: `uvx tepochcalli`, sin paso extra en el README. | Fisherk2 | yes | 2026-10-21 | US-007 |
| Q-005 | El MCP ¿En que directorio lo estariamos añadiendo en `obsidian-workspace/`? ¿Dentro de `.<Directorio con el nombre del motor RAG>/`? Si es asi, me gustaria que ese directorio estuviera dividido en 2, uno para el mcp, otro para el motor del RAG. No es opcion crear un directorio llamado `.mcp/` o similar en la raiz del directorio `obsidian-workspace/` para que el usuario final no manipule su contenido. | Sí: `.tepochcalli/mcp/tepochcalli_mcp/` (servidor) y `.tepochcalli/flow/tepochcalli_flow/` (motor), bajo el directorio oculto engine-neutral D2 de spec-vault-structure; no existe `.mcp/` en la raíz (verificado en checkout y `git ls-files`). | Fisherk2 | yes | 2026-10-21 | US-003, US-005 |
| Q-006 | ¿Como podemos gestionar los embebidos para que procese los documentos en el RAG? ¿Donde podemos hacer que el usuario configure y coloque sus modelos locales para embebidos? ¿Es posible hacerlo en un directorio llamado `.<Directorio con el nombre del motor RAG>/models`? si es asi ¿Es posible crear un archivo de configuración donde el usuario pueda añadir una API key de modelos para embebidos externos? ¿Si el modelo es local, cual seria los requisitos minimos para que el usuario pueda utilizar el workspace? | Sí: modelos locales en `.tepochcalli/models/` desde `presets.toml`, API key externa por `env_name_api_key` y `[embedding].device` electivo aplicado a indexación y búsqueda (ADR-015). | Fisherk2 | yes | 2026-10-21 | US-H9 |

> Estado revisado 2026-11-25 contra ADRs, código y registro público de PyPI: las seis preguntas están cerradas.
> Lo que queda abierto es operativo (Windows/VM limpia y e2e real de Change Embedder), no conceptual; se registra en `docs/TECH_DEBT.md`.

Las siguientes cuestiones son dudas mías acerca de como tenemos que llevar el proyecto, la experiencia de usuario y como es que el wizard de instalación se presentará:

Las preguntas surgieron en la sección «Deuda cognitiva» de la fuente: «Me gustaría que respondieras estas preguntas primero antes de tomar decisiones concretas y continuar, investiga en la web para que me proporciones respuestas actualizadas.»

## 6. FAQs

Sin FAQs aún: la fuente no contiene preguntas frecuentes con respuesta estable. Las preguntas abiertas y sus respuestas (o su estado `pending`) están en §3.

| ID | Question | Answer | Last reviewed |
| ---- | --------- | ------- | -------------- |
| — | Sin FAQs con respuesta estable en la fuente; véanse las preguntas de §3 | — | 2026-11-19 |
