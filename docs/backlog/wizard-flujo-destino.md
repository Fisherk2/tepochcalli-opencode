# Wizard de instalación: flujo destino (2026-11-18) — US-H5…US-H11

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md). Tabla canónica de estas historias:
> §2 en [historias-base.md](historias-base.md). Filas US-H5…US-H11 con estado `deferred`.
>
> **Sustituido en la interfaz (2026-12-01):** la TUI full-screen de este bloque (D-006) fue
> reemplazada por el wizard CLI de consola: pantallas V-01…V-18 e historias formales
> US-V01…US-V18 en [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md), con
> D-011/D-012/D-013 en [decisiones.md](decisiones.md) y ADR-019/020/021 **Proposed**
> (2026-12-01). El bloque NO se borra: conserva el requisito fuente y sigue vigente en lo
> no-interfaz (canal `uvx` D-005, versión canónica D-007, alcance Update/Remove D-008,
> resiliencia offline D-009), adaptado al teclado de consola (Esc / Ctrl+C en lugar de
> botones).

## Wizard de instalación: flujo destino (2026-11-18)

Estado objetivo del wizard de instalación (`tepochcalli`), documentado como DESTINO — no como código vigente. Las decisiones de canal, interfaz y alcance que siguen son requisitos de estas HU y quedan pendientes de formalización: no se implementan ni se aprueban aquí.

- **Canal único `uvx` (decisión de Fisherk2, 2026-11-18):** el instalador se publica en PyPI como paquete Python que empaqueta el binario Rust como script (patrón maturin `bindings = "bin"`). El usuario ejecuta `uvx tepochcalli` y se abre el wizard directo: sin binario del proyecto en PATH y sin descargas en runtime. El wheel permanece en la caché de uv hasta su limpieza. Se retira `cargo binstall` / cargo-dist como canal recomendado. El comando de refresco a mostrar en el TUI es `uvx --refresh tepochcalli` (alternativa `uvx tepochcalli@latest`). Inspiración: Codice usa `bunx @fisherk2-dev/codice` y `bunx --fresh @fisherk2-dev/codice`.
- **ADR-014 futuro (dependencia, NO creado aquí):** este flujo exige un ADR-014 que supere el canal de ADR-013 (que rechazó uv/PyPI) y el backend de ADR-003 (cargo-dist), además de una enmienda de `specs/spec-installer-wizard.md`. Queda escrito como requisito pendiente, no como decisión aprobada.
- **TUI full-screen (dependencia):** botones reales con estados deshabilitados (p. ej. `ratatui`) sustituyen al `dialoguer` line-based actual (D23). Todo bloqueo se muestra como botón deshabilitado con razón visible. Exige enmienda de spec/ADR futura (no se realiza en este lote).
- **Versión:** la versión instalada se detecta leyendo `.tepochcalli/pyproject.toml`; la versión del wizard es la del paquete/release publicado (gestionada por `uvx`). Comparación semver. Hoy divergen (`Cargo.toml = 0.1.0-beta.1` frente a `pyproject.toml = 0.1.0`): deben alinearse antes de implementar.
- **Alcance destino de `Update` / `Desinstall`:** `Update` sobrescribe `.opencode/`, `.tepochcalli/`, `.gitignore`, `opencode.json` y `AGENTS.md`; `Desinstall` remueve `.opencode/`, `.tepochcalli/` y `opencode.json`. Esto amplía el alcance frente al código vigente (F3 no sobrescribe; uninstall hoy solo `.tepochcalli/`) y exige enmienda futura.

## US-H5 — Inicio del wizard: versión, estado y navegación

Como usuario quiero que el wizard me muestre la versión que gestiona, el estado de mi instalación y mis opciones disponibles antes de actuar.

- Mostrar la última versión disponible y que el wizard está gestionando dicha versión.
- Detectar la versión instalada en `.tepochcalli/pyproject.toml`; detectar cómo está instalado el embedder — API key externa o modelo local en `.tepochcalli/models/` — y mostrarlo en el TUI.
- Si NO está instalado: mensaje de que el directorio está listo para instalar; botones deshabilitados 🟢Update, 🟣Change Embedder y 🔴Desinstall; único disponible 🔵Install.
- Si YA está instalado, comparar instalada vs wizard (última release):
  - iguales ⇒ deshabilitados 🟢Update y 🔵Install;
  - instalada < wizard ⇒ deshabilitado 🔵Install;
  - instalada > wizard ⇒ **todos los botones deshabilitados excepto 🟠Exit**, con mensaje indicando al usuario que refresque la caché del comando `uvx` para obtener la última versión y el comando exacto para copiar en el TUI: `uvx --refresh tepochcalli`.
- Mostrar info de contacto y link del repositorio <https://github.com/Fisherk2/tepochcalli-opencode> y el correo `dev@fisherk2.com` para reportar bugs/issues.
- Todo bloqueo se presenta como botón deshabilitado con razón visible (TUI full-screen; ver dependencias de spec/ADR en el preámbulo).

## US-H6 — 🔵 Install

Como usuario quiero instalar limpiamente el payload en mi workspace de Obsidian destino.

- Tras confirmar el directorio destino, pasar por la fase de instalación del modelo embedding con las opciones ya establecidas (ver H9), aplicando la extracción de requisitos, la detección de hardware y la advertencia de H9 antes de continuar. Si se elige API key, la clave corresponde al endpoint preestablecido del proveedor que LiteLLM deriva del prefijo de `model`; el TOML no tiene campo de endpoint.
- Mensaje de confirmación de qué se instala y dónde, incluyendo el runtime `.tepochcalli/` con el motor `cocoindex` y el convertidor `markitdown`.
- Barra de progreso de descarga e instalación.

**Edge case 2026-11-20 (ADR-016, decisión §4 D-009):**

- **R-offline-1 (preflight):** Antes de escribir cualquier fichero, el wizard comprueba la conectividad mínima que la operación necesita. Si no hay red, cancela la operación con rollback y deja el workspace del usuario exactamente como estaba; muestra error tipado con razón y acción correctiva. No hay modo degradado ni instalación parcial en tiempo de instalación.
- **R-offline-2 (cancelación en progreso):** Durante la descarga del modelo, el usuario puede cancelar en cualquier momento desde el TUI y con Ctrl+C. La cancelación detiene la descarga, elimina los artefactos parciales y compensa todo cambio ya aplicado (rollback), cancelando la instalación completa. No queda modelo a medias en `.tepochcalli/models/`.
- **R-offline-3 (integridad):** El rollback **descarta el staging atómico** de la operación (`.tepochcalli-staging/`; sin journal ni backup) y deja el destino intacto ([ADR-022](../adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; el mecanismo original de backup + journal se conserva como historial en [ADR-016](../adr/adr-016-resiliencia-offline-y-rollback.md) §Enmienda 2026-12-04). Notas, PDFs, `.obsidian/` y configuración propia del usuario nunca se tocan. Tras el rollback se verifica que no quedan restos.

## US-H7 — 🟢 Update

Como usuario quiero actualizar un workspace que ya tiene una versión anterior.

- Sobrescribir `.opencode/` y `.tepochcalli/`; advertir que también `.gitignore`, `opencode.json` y `AGENTS.md` se sobrescribirán y que el usuario debe respaldarlos si hace falta.
- Mostrar el directorio objetivo; tras confirmar, actualización con barra de progreso.
- Alcance destino (amplía el código vigente: F3 no sobrescribe) — requiere enmienda futura (ver preámbulo).

**Edge case 2026-11-20 (ADR-016, decisión §4 D-009):**

- **R-offline-1 (preflight):** Antes de escribir cualquier fichero, el wizard comprueba la conectividad mínima que la operación necesita. Si no hay red, cancela la operación con rollback y deja el workspace del usuario exactamente como estaba; muestra error tipado con razón y acción correctiva. No hay modo degradado ni instalación parcial en tiempo de instalación.
- **R-offline-2 (cancelación en progreso):** Durante la descarga del modelo, el usuario puede cancelar en cualquier momento desde el TUI y con Ctrl+C. La cancelación detiene la descarga, elimina los artefactos parciales y compensa todo cambio ya aplicado (rollback), cancelando la instalación completa. No queda modelo a medias en `.tepochcalli/models/`.
- **R-offline-3 (integridad):** El rollback **descarta el staging atómico** de la operación (`.tepochcalli-staging/`; sin journal ni backup) y deja el destino intacto ([ADR-022](../adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; el mecanismo original de backup + journal se conserva como historial en [ADR-016](../adr/adr-016-resiliencia-offline-y-rollback.md) §Enmienda 2026-12-04). Notas, PDFs, `.obsidian/` y configuración propia del usuario nunca se tocan. Tras el rollback se verifica que no quedan restos.

## US-H8 — 🔴 Desinstall

Como usuario quiero limpiar el workspace removiendo solo los artefactos del instalador.

- Remover `.opencode/`, `.tepochcalli/` y `opencode.json` — nada más.
- Advertir antes de continuar y mostrar el directorio objetivo; tras confirmar, desinstalación con barra de progreso.
- Alcance destino (hoy uninstall solo `.tepochcalli/`) — requiere enmienda futura (ver preámbulo).

## US-H9 — 🟣 Change Embedder

Como usuario quiero reinstalar o cambiar el modelo embedder sin reinstalar el workspace.

- Al elegir un modelo local, el catálogo del wizard (`presets.toml`, D7.2) **presenta filas sin preselección** (corrección 2026-12-02, [ADR-020](../adr/adr-020-catalogo-embedders-sin-default.md)): IDs de ejemplo como `paraphrase-multilingual-MiniLM-L12-v2` (~470MB) o `BAAI/bge-m3` (~2300MB, GPU recomendada), sin marca de default. El usuario escribe un ID de HF o elige API; el catálogo es dato y puede ampliarse sin tocar la UI.
- Ofrecer también una opción de ID libre de HuggingFace: el usuario inserta el ID del modelo embedder que desea descargar en `.tepochcalli/models/`. El wizard estima el peso vía API y aplica el portero `test-embed` ya establecido (descarga de frase de prueba, validación de respuesta, dimensiones y nombre; rechazo de modelos no-embedding), con campo opcional `HF_TOKEN` para modelos gated.
- La rama de API externa sigue disponible: API key para el endpoint preestablecido del proveedor (sin descarga local). No se pide ni se escribe un endpoint: LiteLLM deriva el proveedor y su endpoint por defecto del prefijo de `model` (p. ej. `openai/` → `https://api.openai.com/v1`). `env_name_api_key` es el NOMBRE de la variable de entorno y `api_key` la clave literal; el loader bloquea URLs dentro de `model` por anti-exfiltración. Un endpoint custom (Ollama/vLLM/proxy) se declara como variable de entorno de LiteLLM en `opencode.json`, fuera del TOML y del wizard.
- Extraer y mostrar, ANTES de que el usuario elija, los requisitos de cada opción local: 💾 disco en MB, 🧠 RAM requerida y 🎮 estado de GPU. Cada cifra se etiqueta con su procedencia — `declarado` (catálogo `presets.toml`), `estimado` (API pública de HuggingFace para IDs libres) o `medido` (pico de RAM muestreado por el portero `test-embed` al ejercitar el modelo) — para no presentar una estimación como promesa.
- Para un ID libre de HuggingFace, la estimación previa a la descarga consulta la API del modelo (parámetros, tamaño de blobs, campo `gated` y tags de embedding) y calcula la RAM residente como parámetros × 4 bytes × 1,3 (fp32). Si la API no responde, se muestra `sin dato` sin fallar la instalación.
- Detectar el hardware del dispositivo: RAM total y disco libre, y presencia de GPU por sonda opcional (`nvidia-smi`/`rocm-smi`; ausencia silenciosa = sin GPU). Con eso se calcula un badge por opción: `recomendado` (cabe con ≥50% de margen), `viable` (cabe con margen bajo) o `no recomendado` (excede la RAM disponible o requiere GPU y no hay). Si el sondeo falla, se muestran solo los valores declarados, sin veredicto, y la instalación continúa.
- Tras detectar el hardware y antes del resumen, ofrecer la elección explícita del dispositivo de inferencia para los modelos locales: `cpu` (preseleccionado) o `cuda`/`cuda:N` cuando la sonda haya detectado GPU. La elección se escribe en `[embedding].device` de `tepochcalli.toml` y se aplica tanto a la indexación como a las búsquedas, que comparten el mismo embedder.
- La detección de GPU NO selecciona el dispositivo automáticamente: la opción GPU se presenta deshabilitada con la razón `GPU no detectada` cuando la sonda no la encuentra (la autoselección en runtime está rechazada en spec-embeddings por no-determinismo del índice). Si el usuario la fuerza y el dispositivo no está disponible, se advierte con procedencia `medido`, nunca se bloquea; el fallo efectivo se produciría al cargar el modelo, no al configurar.
- El cambio de dispositivo se ofrece también en la re-entrada `tepochcalli config embedder`, preservando el valor existente como preselección para no sobrescribir una elección manual. Dependencia: este paso amplía el contrato actual (el catálogo `Preset` no tiene campo `device`, el wizard no pregunta y la re-entrada hoy escribe `device = "cpu"`), por lo que exige enmienda de `specs/spec-embeddings.md` y ADR nuevo, sin reabrir la decisión de autoselección automática ya rechazada.
- Un badge `no recomendado` es una ADVERTENCIA, nunca un bloqueo: antes de continuar se informa al usuario y se le invita a elegir un modelo más apropiado para su hardware; si acepta el riesgo, puede confirmar la instalación del modelo elegido. El resumen previo incluye las cifras de memoria/disco y el badge resultante (D8.1-D8.3).
- Resumen de las opciones elegidas antes de aplicar.
- Instalación/reinstalación con barra de progreso.

**Edge case 2026-11-20 (ADR-016, decisión §4 D-009):**

- **R-offline-1 (preflight):** Antes de escribir cualquier fichero, el wizard comprueba la conectividad mínima que la operación necesita. Si no hay red, cancela la operación con rollback y deja el workspace del usuario exactamente como estaba; muestra error tipado con razón y acción correctiva. No hay modo degradado ni instalación parcial en tiempo de instalación.
- **R-offline-2 (cancelación en progreso):** Durante la descarga del modelo, el usuario puede cancelar en cualquier momento desde el TUI y con Ctrl+C. La cancelación detiene la descarga, elimina los artefactos parciales y compensa todo cambio ya aplicado (rollback), cancelando la instalación completa. No queda modelo a medias en `.tepochcalli/models/`.
- **R-offline-3 (integridad):** El rollback **descarta el staging atómico** de la operación (`.tepochcalli-staging/`; sin journal ni backup) y deja el destino intacto ([ADR-022](../adr/adr-022-instalacion-staging-atomico.md), Accepted 2026-12-04; el mecanismo original de backup + journal se conserva como historial en [ADR-016](../adr/adr-016-resiliencia-offline-y-rollback.md) §Enmienda 2026-12-04). Notas, PDFs, `.obsidian/` y configuración propia del usuario nunca se tocan. Tras el rollback se verifica que no quedan restos.
- **R-offline-4 (distinción crítica):** El modo degradado de **runtime** (ADR-007 / `rag_status`) NO cambia: en instalación/cambio de embedder, **sin red = cancelación, no degradación**. El texto vigente de esta US-H9 «Si la API no responde, se muestra `sin dato` sin fallar la instalación» aplica **solo a la estimación previa de requisitos**, no a la descarga real: si falla la API de estimación se muestra `sin dato` y el flujo continúa, pero si no hay red en la descarga real la operación se cancela con rollback (R-offline-1).

## US-H10 — 🟠 Exit

Como usuario quiero salir del wizard sin que se realice ningún cambio.

- Salir del wizard sin más; no se materializa ni modifica nada del workspace.

## US-H11 — Cierre

Como usuario quiero que el instalador se cierre de forma confirmada y amable tras la operación.

- Tras cualquier opción excepto 🟠Exit, cerrar el instalador previa confirmación del usuario presionando cualquier tecla.
- Agradecimiento a Tepochcalli en el mensaje de cierre.
