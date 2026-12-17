# Diagnóstico beta.20 — límites de extracción PDF

> Cierre del hotfix de campo post-beta.20: los PDFs grandes válidos que indexaban
> antes de beta.20 dejaron de indexar en beta.20. Este documento registra el
> síntoma, la causa raíz, el fix base, el frente combinado que lo acompaña,
> la verificación realizada y los residuales honestos. Prosa en español;
> nombres técnicos exactos según el contrato (`index_refresh`, `PdfLimits`,
> `tepochcalli.toml`, `markitdown`).

## 1. Síntoma de campo beta.20

En campo con beta.20, `index_refresh` indexa los PDFs de 16, 335 y 444 páginas,
pero falla de forma determinista con los de 952 y 1313 páginas. El error
reportado es `PDF total character limit exceeded`, envuelto como «documento
corrupto, cifrado o no soportado» (`app_chunks.py:451`, según el log de campo
de 60 líneas). El fallo es repetible, no transitorio: los mismos ficheros
fallan siempre y los demás indexan siempre.

## 2. Causa raíz

El pin `markitdown` 0.1.9→0.1.10 (commit `e1e0631`, [ADR-029](../adr/adr-029-refresco-pins-beta20.md))
añadió `PdfLimits` con un default `max_total_chars=2_000_000`. Ese contador
cuenta glifos en dos pasadas (pdfplumber por página + pdfminer por documento;
`markitdown/_pdf_limits.py` y `markitdown/_pdf_converter.py`), así que el
default equivale en la práctica a ~1M caracteres de salida. Nuestro
`parsers.py` no pasaba `pdf_limits=` y heredó el default sin saberlo.

No era corrupción ni OCR: eran PDFs válidos que indexaban sin problema antes
de beta.20. El mensaje «documento corrupto, cifrado o no soportado» era la
traducción genérica de una excepción de límite, no un diagnóstico del fichero.

## 3. Fix base `a1c74c2`

El commit `a1c74c2` aplica el fix mínimo:

- `PdfLimits(max_total_chars=20_000_000)` en `parsers.py` y en los 3 sitios de
  `convert.py`; el resto de defaults de `PdfLimits` queda intacto.
- `ResourceLimitExceeded` con mensaje honesto en `parsers.py`: el error nombra
  el límite alcanzado en lugar de insinuar corrupción del documento.
- Anclas de versión actualizadas de 0.1.9 a 0.1.10.
- Tests: kwargs de los 4 sitios en unitarios y un PDF sintético denso de más
  de 1M glifos ejercitado por la ruta real de extracción.

Con 20M de glifos en dos pasadas, el techo efectivo de salida sube a ~10M
caracteres: los PDFs de campo de 952 y 1313 páginas (2.278.941 y 3.344.734
caracteres; véase §4) quedan por debajo del límite.

## 4. Frente combinado `887fa0f`

Sobre el fix base, el commit `887fa0f` (46 ficheros, +1241/−165) convierte
esos límites en configuración del usuario, los sanitiza, hace honesto el
feedback y corrige el ejemplo de configuración. Sin ADR nuevo: es
configuración aditiva al estilo de `[chunking]`, no una decisión de
arquitectura. Las specs actualizadas quedan todas por debajo de 500 líneas
(465, 489, 463 y 200).

### 4.1 `[extraction]` configurable y sanitizado

La sección `[extraction]` de `tepochcalli.toml` expone los tres límites por
documento, con defaults del motor y rangos de aceptación:

| Límite | Default del motor | Rango aceptado |
| --- | --- | --- |
| Peso en bytes | 100 MiB | [1048576, 1073741824] |
| Glifos (`max_total_chars`) | 20M | [1000000, 200000000] |
| Salida en caracteres | 10M | [1000000, 100000000] |

`PdfLimits.max_input_bytes` sigue al valor configurado: un solo número manda
en el corte por peso y en el límite que pasa a markitdown.

### 4.2 `[chunking]` acotado

`[chunking]` queda acotado: tamaño en [256, 32768] y overlap en [0, 32767],
con la pareja `overlap < size`. Si la pareja no cumple esa condición, ambos
valores vuelven a sus defaults en lugar de aceptar un chunking imposible.

### 4.3 `[embedding]` sanitizado y rename de la clave de entorno

`[embedding]` se sanitiza en la carga:

- `device` solo admite `cpu`, `cuda`, `cuda:N`, `mps` o `auto`; cualquier otro
  valor produce warning y cae a `cpu`.
- El nombre de la variable de entorno de la API key solo admite el patrón
  `^[A-Za-z_][A-Za-z0-9_]*$`; si no casa, warning y valor por defecto.
- `api_key`: se valida el tipo y se aplica `strip`; nunca se loguea.

La clave se renombra de `api_key_env` a `env_name_api_key`, sin alias de
compatibilidad: 0 menciones funcionales tras el rename; quedan 2 líneas
históricas en ADR-015/020 intactas a propósito, y `crates/` no tenía
menciones.

### 4.4 Feedback honesto en `files[]` y en el conversor

El `index_refresh` devuelve ahora el límite efectivo que falló, dentro de
`files[]`:

- Caso `oversized` (peso): `size_bytes` y `limit_bytes` del tamaño y del
  límite efectivo.
- Límite PDF (caracteres): `limit_kind` y `limit_chars`.

No se inventa una N de caracteres intentados: markitdown no expone su
contador, así que el feedback da el tipo y el valor del límite, no un
consumo que no podemos medir (§5).

En el conversor, el exceso de límite se devuelve como `VALIDATION_ERROR` con
`details`, en vez del `SOURCE_UNREACHABLE` genérico que sugería un fichero
inaccesible.

### 4.5 Ejemplo deduplicado y README

El ejemplo de configuración queda deduplicado: un solo `provider` y un solo
`model` en una línea (`HF|proveedor`), con los rangos admisibles en comentarios
mínimos junto a cada clave.

El README gana la sección «Per-document extraction limits»: documenta los
defaults configurables de `[extraction]` y las equivalencias de campo —
952 págs = 2.278.941 caracteres y 1313 págs = 3.344.734 caracteres, es decir
~4.000 páginas a ~2.500 caracteres/página; el rango completo es de
~2.500–6.600 páginas según la densidad de texto, y en los PDFs-imagen el cap
de 100 MB se alcanza antes que el de caracteres.

## 5. Detección: peso antes, caracteres durante

Los dos límites se detectan en momentos distintos de la ingesta:

| Límite | Momento de detección | Señal reportada |
| --- | --- | --- |
| Peso (100 MiB por defecto) | Antes de extraer: walk de `source.py` (F5) con `stat` | `size_bytes` / `limit_bytes` |
| Caracteres | Durante la extracción: contador interno de markitdown | `limit_kind` / `limit_chars` |

El peso se conoce por adelantado y el fichero ni siquiera entra en extracción.
Los caracteres solo se conocen al alcanzarlos durante la extracción, y el N
exacto intentado no se expone porque markitdown no lo devuelve: el feedback
da el tipo de límite y su valor efectivo, que es lo verificable.

## 6. Verificación

Cifras del informe del commit `887fa0f`:

| Comprobación | Resultado | Alcance / nota |
| --- | --- | --- |
| `ruff format --check` + `ruff check` + `mypy --strict` | ✔ | fmt/lint/typecheck strict en verde |
| Tests unitarios | ✔ 1034 | Incluye los kwargs de `PdfLimits` en los 4 sitios |
| Tests wire | ✔ 33 | Post-rename de `env_name_api_key` |
| Tests engine | ✔ 86 | Incluye el PDF sintético denso (>1M glifos) por ruta real |
| `md-lint` | ✔ 0 issues / 92 ficheros | Informe de `887fa0f` |
| Tests converter (12) y mcp-tools (82) | ✔ POST-rename | Re-corrida en verificación final del orquestador sobre HEAD `887fa0f`: `just test-converter` 12 passed (131 s pared) y `just test-mcp-tools` 82 passed (979 s pared), EXIT 0, cero secretos |
| `rust-ci` | No corrido | El frente no tocó Rust: `crates/` sin cambios en FU4 |

## 7. Residuales honestos

- Un documento con más de 10M de caracteres de salida sigue fallando por
  `max_output_chars`. Ahora el límite efectivo es configurable en
  `[extraction]` y el mensaje es honesto, pero el techo existe.
- Extraer un libro grande tarda minutos, y el cap de caracteres solo se
  conoce al alcanzarlo durante la extracción: no hay rechazo anticipado
  posible para ese límite (§5).
- Un `tepochcalli.toml` real con la clave vieja `api_key_env` personalizada
  no se migra solo: al no existir alias, la carga emite warning y usa el
  default. Hay que renombrar la clave a mano a `env_name_api_key`.
- `verify.py` (CLI de desarrollo, solo lectura) usa los defaults del motor,
  no los valores de `[extraction]` del vault.
- Si el mensaje de excepción del pin instalado no se reconoce como error de
  límite, `convert` cae al fallback `SOURCE_UNREACHABLE` anterior.
- La suite `test-engine` (86 tests, 36 min) supera el límite informativo de
  600 s de las suites de módulo: deuda TD-38 ya conocida, no introducida
  por este hotfix.

## 8. Estado

Publicado solo en PyPI como `0.1.0-beta.21` (por orden expresa del dueño,
canal `just pypi-publish-beta`; bump `44aaa97` sobre `78395d3`):

- Rueda `tepochcalli-0.1.0b21-py3-none-manylinux_2_39_x86_64.whl`
  (14.930.820 B, `upload_time` 2026-12-17T03:57:05Z,
  sha256 `cc5db8b57bff7df2402ae57035adc207b5792e7d9990012d6b5e24c130086cfc`).
- Probe independiente `uvx --refresh --from tepochcalli==0.1.0b21
  tepochcalli --version` → `tepochcalli 0.1.0-beta.21` (1.er intento
  fallido por propagación del índice; 2.º OK tras 20 s).
- Sin tag, sin GitHub Release y sin push; gates pre-publicación verdes
  (`quality` 1034, `md-lint` 0/93, `mermaid-check`, `test-acceptance` 10,
  `bench-smoke` Δ 2078 ms, `rust-wheel-verify` con payload 956 =
  `git ls-files`). `just ci` completo y `just coverage` omitidos por
  decisión expresa del dueño, como en beta.20 (evidencia de suites de la
  serie en §6).

### Referencias

- Log de campo beta.20: fichero en la raíz del repo, no versionado
  (60 líneas; origen del síntoma de §1 y de `app_chunks.py:451`).
- [beta19-field-report.md](beta19-field-report.md) §9 (diagnóstico previo).
- [ADR-029](../adr/adr-029-refresco-pins-beta20.md) (refresco de pins
  beta.20 que introdujo el límite nuevo de markitdown).
- Specs actualizadas por `887fa0f` (§4: 465/489/463/200 líneas, todas <500).
