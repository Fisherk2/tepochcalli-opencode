# Justfile — punto de entrada canónico de comandos de Tepochcalli.
#
# `just` sin argumentos ejecuta `quality`: el gate local de corrección
# (lint + formato + tipos + tests rápidos). `just ci` es el gate de integración:
# añade `sync`, el smoke de Δ y `rust-ci`.
#
# La cobertura NO está en `ci` (decisión del dueño 2026-11-12): `just coverage`
# es una corrida LOCAL de desarrollo, la más cara del repo, y se hace al cierre
# de fase. Ni `quality` ni `ci` la ejecutan, así que ambos caben en el día a
# día y coinciden con `.github/workflows/` (que tampoco la ejecuta). GitHub
# Actions nunca ha corrido en este repo (M6).
#
# REGLAS DEL DUEÑO (esquema 2026-11-17; reemplaza al de 2026-11-16):
#   1. Suites de DESARROLLO por módulo (`test-mcp-tools`/`test-mcp-wire`/
#      `test-engine`/`test-converter`/`test-acceptance`)
#      ≤ 10 min (600 s): solo INFORMAN su tiempo, sin gate que falle.
#   2. La suite COMPLETA solo corre al cierre de fase, vía `just coverage`.
#   3. `just coverage` dura < 30 min.
# Medido 2026-11-16 con pytest-xdist -n 3: suite completa 20:58 (914 tests),
# coverage 50m46s / 97 % ⇒ la regla 3 todavía NO se cumple (sin maquillar).
# El gate `suite-budget` (regla de 5 min) se retiró: su regla fue reemplazada.
#
# Se exporta UV_PROJECT_ENVIRONMENT=venv porque uv 0.13.16 (y 0.12.9) ignora la
# clave `[tool.uv] project-environment` del pyproject.toml ("unknown setting"
# medido con el binario 0.13.16): la única forma de que uv reutilice
# obsidian-workspace/.tepochcalli/venv (en vez de crear `.venv`) es la variable
# de entorno. Exportarla aquí evita que cada persona la recuerde y garantiza
# paridad local ↔ CI, donde el workflow la fija exactamente igual.
#
# Contrato de nombres: `python-*` toca SOLO Python (venv del vault), `rust-*`
# toca SOLO el wizard Rust, y las recetas SIN prefijo son el punto de entrada
# agnóstico que conviene llamar (reparten a ambos lenguajes). Rust no tiene
# split `slow`/coverage/bench (`cargo tarpaulin` no está instalado): `test-unit`,
# `test-slow`, `test-file`, `coverage`, `bench`, `bench-smoke` y `bench-search`
# son solo-Python, y sus homónimas sin prefijo delegan únicamente en Python.
#
# Uso: `just --list` (recetas + descripción), `just --dry-run <receta>`.

# Falla ruidosamente en el primer error: ni pipes silenciosos ni variables vacías.
set shell := ["bash", "-euo", "pipefail", "-c"]

# Quirk uv 0.13.16 (ver cabecera): el venv del proyecto SOLO se honra por env var.
export UV_PROJECT_ENVIRONMENT := "venv"

# Raíz del proyecto Python (pyproject.toml + uv.lock + venv).
flow_dir := "obsidian-workspace/.tepochcalli"
# Ruff pineado a la misma versión que CI; corre desde la raíz para usar .ruff.toml.
ruff := "uvx ruff@0.17.7"

# Gate local completo por defecto: equivale a `just quality`.
default: quality

# --- Python: flow + MCP (todo lo `python-*` es exclusivo de este lenguaje) ---

# Sincroniza dependencias exactas de uv.lock dentro del venv del proyecto.
# `--extra cpu` (ADR-026): torch vive en extras en conflicto y el venv de
# desarrollo lleva la variante CPU. Lo llevan también todos los `uv run`
# de este fichero: sin él, la resolución por defecto instala la variante
# cu130 sobre la CPU (medido: 20 paquetes CUDA y ~4 min de copia en NTFS).
python-sync:
    cd {{flow_dir}} && uv sync --frozen --extra cpu

# Añade una dependencia al grupo dev del venv del vault. R1 (AGENTS.md):
# antes de ejecutar, verificar con `grep` en uv.lock/pyproject.toml que la
# capacidad no la aporta ya ninguna transitiva (nada de deps duplicadas).
# Ej.: `just python-add-dep pytest-xdist`.
python-add-dep name:
    cd {{flow_dir}} && uv add --group dev {{name}}

# ruff check desde la raíz del repo (aplica el .ruff.toml unificado).
python-lint:
    {{ruff}} check .

# ruff check con autofix; lo no mecánico se revisa a mano.
python-lint-fix:
    {{ruff}} check --fix .

# ruff format: reescribe los ficheros en sitio.
python-fmt:
    {{ruff}} format .

# ruff format --check: verifica sin escribir (modo CI).
python-fmt-check:
    {{ruff}} format --check .

# Sin argumentos: mypy usa `files = ["flow", "mcp"]` del pyproject — la
# superficie tipada que docs/CODE_STYLE.md anuncia desde la creación del
# paquete `tepochcalli_mcp` (Phase 2 T1). `python -m mypy` y no `mypy` a
# proposito: en este montaje NTFS el entrypoint venv/bin/mypy pierde el bit
# exec y `uv run mypy` cae en un mypy GLOBAL con otro Python, que no ve los
# tipos de terceros del venv (7 errores fantasma).
# Gate de tipos Python: mypy estricto sobre flow + mcp (misma forma que CI).
python-typecheck:
    cd {{flow_dir}} && uv run --extra cpu python -m mypy

# --- Suites por módulo (esquema del dueño 2026-11-17) ---
# Cada receta corre SOLO los tests de su módulo e INFORMA su tiempo: la regla es
# ≤ 10 min (600 s) por suite de desarrollo, sin gate que falle. La suite COMPLETA
# solo corre al cierre de fase, vía `just coverage`.
# `-c pyproject.toml` es OBLIGATORIO: con args posicionales pytest no lee el
# pyproject del vault y se perderían `-n 3` y `-m "not slow"` (medido 2026-11-16).
# Listas EXPLÍCITAS, no globs: `test_mcp_*.py` arrastraría los tests del
# conversor, que pertenecen a otro módulo.
# Nombres de test ÚNICOS entre los ficheros de una misma receta: con args
# sueltos pytest recorta el filename del nodeid (`::test_nombre`) y dos
# homónimos colisionan — xdist ejecuta solo uno (medido 2026-11-23: 82
# recolectados, 81 ejecutados en test-mcp-tools).
# Sin `set -e`: el tiempo se informa aunque la suite salga en rojo, y el exit
# code se propaga igual.

# mcp está partido en DOS desde 2026-11-17 (TD-38): con los 12 ficheros juntos
# medía **23:17**, muy por encima del tope de 10 min — `--dist loadfile` balancea
# mal cuando hay pocos ficheros pesados (los `setup` de índice cuestan 100-155 s).
# Cada mitad imprime SU tiempo. Los handlers unit siguen en `python-test-unit`.

# mcp-tools: las 8 suites de integración de tools/handlers (add_source, budget
# adverso + token, rag_status, refresh + progress, search, server).
test-mcp-tools:
    bash scripts/test-mcp-tools.sh

# mcp-wire: los 4 e2e que ejercen el contrato por stdio — contract, journey,
# transversal y la matriz de formatos del criterio 7.
test-mcp-wire:
    bash scripts/test-mcp-wire.sh

# Alias de las DOS mitades (≈24 min). Para iterar, corre UNA de las dos.
test-mcp: test-mcp-tools test-mcp-wire

# engine: el motor RAG — walk, indexación, Δ, lectura, verify y relevancia.
test-engine:
    bash scripts/test-engine.sh

# converter: markitdown en proceso — las 3 tools del conversor + su contract e2e.
test-converter:
    bash scripts/test-converter.sh

# Aceptación: los tests que NO pertenecen a ningún módulo — la guarda del
# criterio 6 (`support/test_corpus_manifest.py`, 5 tests) y el verificador T14
# (`e2e/test_methodology_evidence.py`, 5 tests). Sin esta receta `ci` saldría
# verde sin esas dos guardas: brecha detectada al medir los módulos (2026-11-17).
# Fuera de `ci` siguen solo los 3 tests marcados `slow` (`python-test-slow`).
test-acceptance:
    bash scripts/test-acceptance.sh

# Solo tests unitarios: iteración rápida sin integración ni e2e.
# `-c pyproject.toml` porque con un arg POSICIONAL (`../../tests/unit`) pytest
# busca la config en el ancestro común (raíz del repo, sin config) y NO lee el
# pyproject del vault: sin `-c`, unit se quedaría sin `-n 3` (medido 2026-11-16:
# sesión sin línea `configfile:` y sin workers gw*).
python-test-unit: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -c pyproject.toml ../../tests/unit
    @just --quiet logs-prune

# Tests marcados `slow` (mediciones de latencia): no pertenecen a CI.
python-test-slow: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -m slow
    @just --quiet logs-prune

# Tests que casan con un patrón -k: `just python-test-file delta`.
python-test-file name: logs-prune
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -k "{{name}}"
    @just --quiet logs-prune

# Duraciones top-40 de la suite COMPLETA (`--durations=40 -q`): auditoría de
# lentitud para la regla "suites de módulo ≤10 min" del dueño (2026-11-17).
# Corre TODO el repo ⇒ es una medición de CIERRE DE FASE, no del día a día
# (para el día a día están `test-mcp-tools`/`test-mcp-wire`/`test-engine`/
# `test-converter`).
# NO está en `ci` ni en `quality`.
python-test-durations *args:
    cd {{flow_dir}} && uv run --extra cpu python -m pytest -m "not slow" --durations=40 -q {{args}}

# Cobertura real con subprocesos (refresh/verify corren en hijos): gate >=95 %.
# Medido 2026-11-16: 50m46s, 97 % (regla 2 del dueño: <30 min — aún no cumplida).
python-coverage:
    bash scripts/python-coverage.sh

# Benchmark Δ completo con p95: medición local, nunca en CI.
python-bench:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_delta.py

# Smoke Δ de 1 corrida con umbral generoso: el mismo bench que corre CI.
python-bench-smoke:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_delta.py --smoke

# `just python-bench-search --smoke` = variante CI con umbral generoso (sin
# percentil); el p95 real NUNCA corre en CI (misma disciplina que bench, ver
# bench_search.py).
# Bench search p95 <500 ms (criterio 3) + presupuesto por etapa: medición LOCAL.
python-bench-search *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_search.py {{args}}

# Bench de ESCALA del criterio 3 (10k md + 1k pdf, n=100) + deriva FTS ES/EN
# (Phase 6 T4): medición LOCAL, POR FASES en primer plano — la indexación en frío
# dura ~10 min y no cabe en una llamada. `--phase prepare|index|queries|stages|
# legs|probe|report` (o `all`); ver bench_search_scale.py.
python-bench-search-scale *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_search_scale.py {{args}}

# Bench de extracción/indexación de documentos con markitdown (TD-2): medición LOCAL.
python-bench-documents *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_documents.py {{args}}

# Impacto de D54 (Phase 6 T10, TD-27): headings que markitdown SÍ entrega en PDFs
# reales vs los que la política descarta, y campos de cita de una query cuyo único
# material es un PDF. Medición LOCAL, por fases: `--phase extract|corpus-sample|
# query|report`; ver bench_pdf_heading.py.
python-bench-pdf-heading *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_pdf_heading.py {{args}}

# Criterio 1 (Phase 6 T9): no-interferencia sobre un vault INSTALADO por el
# wizard — `.obsidian/` byte-idéntico, 0 puertos nuevos, 0 basura oculta y
# vault válido tras `index_refresh`+`search`. Medición LOCAL.
# `--fault obsidian|port` demuestra que la guarda falla; `--evidence` archiva.
python-no-interference *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/e2e/verify_no_interference.py {{args}}

# Bench del criterio 6 a escala (Phase 6 T5): brazos 10 % vs 100 % (Δ p95 n=20 +
# search p95 n=100) y contraste btrfs vs fuseblk/NTFS-3G. Medición LOCAL, POR
# TRAMOS en primer plano: `--phase prepare|index10|search|walk|delta|ntfs|report`
# con `--arm b100|b10|ntfs --start N --cycles 5`; ver bench_scale_ratio.py.
python-bench-scale-ratio *args:
    cd {{flow_dir}} && uv run --extra cpu python ../../tests/benchmarks/bench_scale_ratio.py {{args}}

# --- Rust wizard (Phase 3, T18): nada de `cargo` crudo fuera de estas recipes ---
# `crate_dir` + `cd ... &&`: mismo patrón que `flow_dir` arriba (una línea
# por receta, porque `just` no conserva `cd` entre líneas).
crate_dir := "crates/tepochcalli"

# CARGO_TARGET_DIR (decisión del dueño 2026-11-16): en este montaje el repo
# vive en fuseblk/NTFS-3G, que no soporta el bit de ejecución, así que `cargo`
# muere compilando dependencias con `Permission denied (os error 13)` al lanzar
# el build-script de `libc` (verificado 2026-11-12; ver AGENTS.md).
# El directorio que pases DEBE estar en un filesystem que soporte ejecución
# (ext4, btrfs, tmpfs…): NUNCA en NTFS ni en ningún montaje fuseblk. `sudo` no
# lo arregla — es un límite del filesystem, no de permisos — y solo dejaría
# artefactos de root que después nadie puede limpiar.
# Sintaxis: receta primero y argumentos posicionales después,
# `just rust-test <directorio>`.
# REGLA DEL DUEÑO (2026-11-16): en ESTE entorno el directorio externo debe estar
# SIEMPRE bajo `/tmp/opencode/` — único directorio aprobado para uso externo.
# El agente NO debe crear directorios en ninguna otra ruta del sistema; si
# necesitas otro directorio de compilación, usa `/tmp/opencode/<nombre>`. El
# default de abajo ya cumple la regla. Fuera de este entorno, cualquier ruta que
# soporte ejecución vale, menos NTFS/fuseblk.
# El argumento es OPCIONAL (default abajo): sin él usamos este directorio, y así
# `just`, `just quality` y `just ci` —que encadenan a estas recetas sin reenviar
# argumentos— siguen funcionando. `rust-fmt` no lo necesita (`cargo fmt` no
# compila); solo lo necesitan las recetas que invocan `cargo build/test/clippy/
# run/publish`.
cargo_target := "/tmp/opencode/cargo-target"

# rustfmt en sitio: mismo comando que `rust-fmt`, pero escribiendo.
rust-fmt-fix:
    cd {{crate_dir}} && cargo fmt

# Compila el wizard (debug) para los scripts de aceptación.
rust-build target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo build --locked

# Resuelve Cargo.lock conservando las versiones ya fijadas (solo añade las
# deps nuevas); las recetas de gate siguen en --locked.
rust-lock:
    cd {{crate_dir}} && cargo metadata --format-version 1 >/dev/null

# Refresca `Cargo.lock` (no es un gate; requiere red). Usar tras cambiar deps.
rust-update name target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo update -p {{name}}

# Reescribe la entrada del propio crate en `Cargo.lock` tras cambiar `version`
# (no es un gate; `--locked` no lo detecta solo). Es exactamente `rust-lock`.
rust-lock-refresh: rust-lock

# Regenera el uv.lock del payload tras cambiar su versión (no es un gate).
payload-lock:
    cd {{flow_dir}} && uv lock

# Verifica que el uv.lock del payload está al día (no es un gate).
payload-lock-check:
    cd {{flow_dir}} && uv lock --check

# Formato del wizard (falla si algo habría que reescribir). No compila, así que
# no necesita el directorio de destino.
rust-fmt:
    cd {{crate_dir}} && cargo fmt --check

# Clippy estricto sobre lib + bins + tests (falla con el primer warning).
rust-lint target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo clippy --locked --all-targets -- -D warnings

# Borra los artefactos Rust del target externo. Necesario cuando dos checkouts
# (p. ej. un worktree de verificación) comparten CARGO_TARGET_DIR: los
# fingerprints reutilizan un rlib con el mismo nombre de paquete y el binario
# recompilado puede enlazar contra una API obsoleta. Nunca se ejecuta en gates.
rust-clean target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo clean

# Suite del wizard (cubre los 5 caminos del menú con fakes, sin red).
rust-test target_dir=cargo_target: logs-prune
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked
    @just --quiet logs-prune

# Suite completa SIN fail-fast: recorre todos los targets y lista todos los
# rojos en una sola corrida (auditorías: ¿la suite depende de red real?).
rust-test-nofail target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked --no-fail-fast

# Suite completa SIN red real (gate «sin red» de Phase 6.6; Linux): namespace
# de red con solo loopback + sin CAP_DAC_OVERRIDE para que los fixtures
# `chmod 000` se comporten como un usuario normal. Requiere `unshare`/`setpriv`
# (util-linux). Windows/macOS: deuda declarada, no medido.
rust-test-nonet: logs-prune
    unshare -rn sh -c 'ip link set lo up && exec setpriv --bounding-set -dac_override,-dac_read_search,-fowner just rust-test-nofail'
    @just --quiet logs-prune

# Tests Rust filtrados por subcadena del nombre (iteración sin re-ejecutar
# toda la suite): `just rust-test-filter f8_real_venv`. El directorio, si quieres
# pasarlo, va DESPUÉS del nombre: `just rust-test-filter f8_real_venv /ruta/dir`.
rust-test-filter name target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked {{name}}

# Chequeo de RED bajo demanda (FUERA del gate): comprueba que la descarga del
# modelo default no es un enlace roto (API HF + snapshot pineado, con red real).
# Los tests van `#[ignore]`d — sin `--ignored` la suite por defecto no los ve,
# así que `rust-test`/`rust-ci` siguen sin depender de la red.
rust-model-check target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo test --locked --test int_model_availability -- --ignored --nocapture

# Gate Rust local: fmt + clippy + tests. El job `rust` de `.github/workflows/ci.yml` invoca esta misma receta.
# Reenvía el directorio a las dos recetas que compilan; `rust-fmt` no lo usa.
rust-ci target_dir=cargo_target: rust-fmt (rust-lint target_dir) (rust-test target_dir)

# Verifica el paquete tal como lo verá crates.io (metadata, .crate, build de
# verificación) SIN subir nada. Requiere red para el índice de crates.io.
# `--allow-dirty` porque el flujo normal es publicar desde un árbol con el
# cambio de versión aún sin commitear; no afecta a lo que se empaqueta.
rust-publish-dry-run target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo publish --dry-run --locked

# Publica la versión actual en crates.io (requiere `cargo login` antes).
# NUNCA en `ci`: publicar no es un gate.
rust-publish target_dir=cargo_target:
    cd {{crate_dir}} && CARGO_TARGET_DIR="{{target_dir}}" cargo publish --locked

# Detalle: `maturin[patchelf]` vía `uvx` porque el host no tiene `patchelf` y el
# binario enlaza libs del sistema (sin él, maturin muere con `Failed to execute
# 'patchelf'`); el canal se verifica con la rueda local, nunca publicando.
# Construye la rueda PyPI del wizard (maturin, `bindings = "bin"`). NO publica.
# El payload se stagea en `wheel-data/data/` (exclusiones idénticas a las de
# `release.yml`): maturin lo coloca en `<rueda>.data/data/` y `uvx` lo deja en
# `<venv>/obsidian-workspace/`, de donde lo lee el wizard por defecto.
rust-wheel target_dir=cargo_target:
    bash scripts/rust-wheel.sh "{{target_dir}}"

# Acepta las dos formas de maturin: ELF directo en `*.data/scripts/` o stub
# Python + binario en `tepochcalli.scripts/` (lo que pasa cuando el binario
# enlaza libs externas). La versión sale de `Cargo.toml` (one-version rule):
# maturin la normaliza a PEP 440 en el nombre (`0.1.0-beta.2` -> `0.1.0b1`).
rust-wheel-verify: rust-wheel
    bash scripts/rust-wheel-verify.sh

# --- Publicación a PyPI (betas): NO es un gate, jamás en ci/quality ---
# SOLO se ejecuta con autorización explícita del autor del proyecto. IRREVERSIBLE:
# PyPI no reutiliza filenames. Salta el environment `release` de CONTRIBUTING.md.
# Token desde `.env` (gitignorado), nunca en argv (`--token` se ve en `ps`).
# Uso: `just pypi-publish-beta` o `just pypi-publish-beta 0.1.0-beta.21`.
pypi-publish-beta version="0.1.0-beta.21": rust-wheel-verify
    bash scripts/pypi-publish-beta.sh "{{version}}"

# Path 5: `--skip-model`, sin descargar modelos de 470 MB; la red solo se usa
# para `uv` y `uv sync`, con el payload local del repo.
# Smoke local del instalador en un vault efímero.
rust-smoke target_dir=cargo_target:
    bash scripts/rust-smoke.sh "{{target_dir}}"

# Se conserva porque `.github/workflows/release.yml`, CHANGELOG.md y los
# registros de tareas citan el nombre antiguo; retirar tras actualizarlos.
# Alias obsoleto de `rust-smoke`.
wizard-smoke: rust-smoke

# --- Punto de entrada agnóstico: reparte a Python y Rust (las de un solo
# lenguaje se quedan abajo, documentadas como tales) ---

# Dependencias exactas del venv Python.
sync: python-sync

# Lint de ambos lenguajes: ruff + clippy.
lint: python-lint rust-lint

# Autofix Python. Rust no ofrece autofix: `clippy --fix` reescribe código en silencio.
lint-fix: python-lint-fix

# Formatea ambos lenguajes: ruff format + rustfmt en sitio.
fmt: python-fmt rust-fmt-fix

# Verifica formato sin escribir: ruff format --check + cargo fmt --check.
fmt-check: python-fmt-check rust-fmt

# Gate de tipos Python. El de Rust es `rust-lint`: clippy compila todo con `-D warnings`.
typecheck: python-typecheck

# Tests rápidos de ambos lenguajes: se sustituyó por las suites por módulo
# (`test-mcp-tools`/`test-mcp-wire`/`test-engine`/`test-converter`) +
# `python-test-unit` (2026-11-17).
# El alias `test` desapareció con `python-test`: ver cabecera del Justfile.

# Solo unitarios Python: Rust no tiene split unit/integración a este nivel.
test-unit: python-test-unit

# Solo tests `slow` Python (latencia): Rust no tiene marca equivalente.
test-slow: python-test-slow

# Tests Python que casan con -k: `just test-file delta`.
test-file name: (python-test-file name)

# Cobertura Python con umbral 95 %: Rust no tiene equivalente (falta cargo tarpaulin).
coverage: python-coverage

# Benchmark Δ completo Python (p95).
bench: python-bench

# Smoke Δ Python de 1 corrida (el que corre CI).
bench-smoke: python-bench-smoke

# Destino del bench de búsqueda desde la raíz (`python-bench-search`).
# `args=` en vez de `*args`: just 1.59 no reenvía variádicos a una dependencia.
# `just bench-search --smoke` = variante CI del bench de búsqueda.
bench-search args="": (python-bench-search args)

# Bench de escala del criterio 3 (10k/1k, n=100) + deriva FTS ES/EN — por fases.
bench-search-scale args="": (python-bench-search-scale args)

# Destino del bench del criterio 6 (brazos 10 % vs 100 % + fuseblk) desde la raíz.
bench-scale-ratio args="": (python-bench-scale-ratio args)

# Markdown lint de docs/specs/AGENTS.md/SPEC.md/README.md/CHANGELOG.md (markdownlint-cli2 vía npx).
# Globs explícitos *.md: un directorio desnudo haría lintear también los PNG de docs/img/.
md-lint:
    npx --yes markdownlint-cli2 "docs/**/*.md" "specs/**/*.md" "tasks/**/*.md" AGENTS.md SPEC.md README.md CHANGELOG.md

# Chequeo estático de los bloques Mermaid de docs/*.md, specs/*.md, AGENTS.md,
# SPEC.md y README.md: sin CLI nueva, corre scripts/mermaid-check.sh (awk).
mermaid-check:
    bash scripts/mermaid-check.sh

# `git ls-files` excluye por construcción los gitignored (venv/, db/, models/, target/) y
# se filtra además el payload congelado `.opencode/`; se mide el árbol de trabajo.
# Cuenta una línea si tiene `//` o `#` al inicio O precedido de espacio (inline).
# Limitaciones: no cuenta docstrings Python ni bloques `/* */`; el recuento varía con
# `///`/`//!` y `#[…]`. Banda 10–15 %; >15 % = watch (fix04 §Política de comentarios).
# Mide la densidad de comentarios de TODO el codebase versionado (.rs/.py), sin compactar.
comment-density:
    bash scripts/comment-density.sh

# Genera THIRD-PARTY.md desde el grafo del binario (licencias del `Cargo.lock`).
# Se regenera al subir de versión; el fichero va commiteado.
third-party target_dir=cargo_target:
    bash scripts/third-party.sh "{{target_dir}}"

# --- Hooks de git y etiquetas del repo (soporte de CI/CD) ---

# Instala el hook de commit mínimo (ruff check + format --check): el script
# versionado vive en `.githooks/pre-commit` y se activa vía core.hooksPath
# (cero dependencias extra). OJO: en este montaje fuseblk/NTFS el bit exec no
# se puede fijar, así que git lo salta con un hint — limitación del filesystem
# (ver AGENTS.md); en cualquier clone normal el hook sí dispara.
hooks-install:
    git config core.hooksPath .githooks

# Desinstala el hook: git vuelve a mirar `.git/hooks/`.
hooks-uninstall:
    git config --unset core.hooksPath || true

# Sincroniza las etiquetas del repo vía gh (hotfix, release, ci, dependencies);
# idempotente con --force. NO corre en gates: muta el remoto bajo demanda.
labels-sync:
    bash scripts/create-labels.sh

# Gate local: lint → fmt-check → typecheck → unit (corta en el primer fallo).
# Cubre los dos lenguajes (Python + wizard Rust): no hay gate parcial de un solo lado.
# La suite de integración/e2e NO entra aquí: es de 76 s de unit para iterar;
# el módulo que toque se corre aparte (`just test-mcp-tools`, etc.) y la suite
# completa, al cierre de fase con `coverage` (regla del dueño 2026-11-17).
quality: lint fmt-check typecheck python-test-unit

# Espejo local del gate de integración: sync → quality (lint → fmt-check →
# typecheck → **unit**) → las 4 suites de módulo (`test-mcp-tools`,
# `test-mcp-wire`, `test-engine`, `test-converter`) → `test-acceptance` →
# smoke → rust-ci.
# `quality` entra como dependencia y NO como lista suelta: así el unit no se
# puede olvidar al cambiar la composición (fallo que tuvo esta receta el
# 2026-11-17, detectado por la revisión de docs).
# La COBERTURA no entra (decisión del dueño 2026-11-12): `just coverage` corre la
# misma suite instrumentada (50m46s y 97 % medidos el 2026-11-16 con pytest-xdist
# -n 3 — fuera aún de la regla <30 min del dueño), subprocesos incluidos; es una
# medición local que se hace al cierre de fase, no en cada gate.
# Rust no tiene coverage: su lado corre `rust-ci` (= fmt + clippy + test).
# Las 4 suites de módulo cubren TODO integración/e2e salvo la aceptación (10
# tests); con el unit de `quality` y `test-acceptance` suman los 914 tests de la
# suite completa, sin invocarla de golpe.
ci: python-sync quality test-mcp-tools test-mcp-wire test-engine test-converter test-acceptance bench-smoke rust-ci

# Poda best-effort de logs del state dir del wizard (GNU/Linux, bash 4+). Conserva los 100
# ficheros `.log` regulares de primer nivel más recientes por mtime y borra el
# resto con `rm -f`. La resolución replica `state_dir_from`: XDG_STATE_HOME no
# vacío → `<xdg>/tepochcalli`; si no, HOME → `$HOME/.local/state/tepochcalli`;
# si no, `${TMPDIR:-/tmp}/tepochcalli-$$`. En Windows el equivalente es
# `%LOCALAPPDATA%\tepochcalli` (esta receta POSIX no aplica). Sin directorio,
# no-op; si no se puede listar, aviso en stderr y exit 0 igualmente: la poda
# nunca rompe una receta de test. El log abierto es el más nuevo por mtime, así
# que la poda no lo alcanza (heurística: no hay garantía si el reloj salta).
logs-prune:
    bash scripts/logs-prune.sh

# Cualquier `.venv` accidental lo crea un `uv` invocado a mano sin
# UV_PROJECT_ENVIRONMENT. No toca fuentes ni `venv/`.
# DESTRUCTIVO: borra caches locales y `.venv` accidentales.
clean: logs-prune
    rm -r -f .pytest_cache .ruff_cache .mypy_cache {{flow_dir}}/.venv
    find . -name .git -prune -o -type d -name __pycache__ -prune -exec rm -r -f {} +
