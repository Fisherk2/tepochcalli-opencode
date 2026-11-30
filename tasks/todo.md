# TODO — Fase 6.10: Fiabilidad del wizard (beta.5, Fase A)

> Checklist derivado de `tasks/plan.md` y de la fila 6.10 de `docs/WORKFLOW.md` §2 «Fases pendientes». Todo se marca aquí al ejecutarse; el summary solo vive en esa fila y se moverá a «Fases terminadas» al cerrar, sin sección de cierre. Justfile-first, `/tmp/opencode`, commits ≤72 con trailer, sin procesos en segundo plano.

## T1 — Timeout tipado y causal (ALTO, orden 1)

- [ ] RED: `timeout_gate_devuelve_46_y_conserva_stderr_del_gate` antes de tocar `domain/error.rs`
- [ ] `GATE_TIMEOUT` 300→900 en `flow_cli.rs:26-27`; `WizardError::Timeout` con salida 46, tabla 15→16 filas y banda `40..=46`
- [ ] `std_proc.rs:217-224` preserva el stderr del gate antes del kill; `flow_cli.rs:65-71` propaga `Timeout`
- [ ] `cli/install.rs:459` conserva `take_gate_cause()`; panel «gate timeout tras N s», nunca «compensated»
- [ ] `tests/e2e_ui.rs:187` solo cambia `40..=44` → `40..=46`; `provider=none` sigue siendo compensación de salida 5

## T2 — Cancelación cooperativa extremo a extremo (ALTO, orden 2)

- [ ] RED: `tests/int_cancel_compartido.rs` (nuevo) con token compartido y refresh
- [ ] Token de `install_phases.rs:85` en las cuatro `run_cancellable` (`:213`/`:292`/`:315`/`:388`); sin `CancelToken::new()` en `:215`/`:294`/`:317`/`:390`
- [ ] `spawn_refresh` gana `cancel: &CancelToken`; lo pasan `swap.rs:659-660` e `install_phases` F7
- [ ] `is_cancelled()` en los siete hitos (`:255`/`:309`/`:329`/`:360`/`:365`/`:412`/`:436`) devuelve `UserAborted` con rollback
- [ ] `ui_ratatui.rs:285-287`: estado cancelado + `continue`, frame «Cancelación registrada — aplicando compensación, no cierres la terminal» ≤200 ms; `domain/` intacto salvo T1 y `ui_selection.rs` si se pasan 500 líneas

## T3 — SIGINT al mismo token y muerte de grupo (ALTO, orden 3)

- [ ] RED: `cancel_por_sigint_usa_el_token_compartido_y_mata_al_grupo`
- [ ] `signal-hook` y `libc` como dependencias directas en `Cargo.toml` (ya en `Cargo.lock:1662`/`829`); `just rust-lock-refresh` + `just third-party`
- [ ] Handler SIGINT en el composition root (`main.rs:27`) con el token de T2, cleanup/rollback y exit 41 canónico (no 130)
- [ ] `.process_group(0)` en `std_proc.rs:47` bajo `cfg(unix)`; `libc::kill(-pid, SIGKILL)` en `:149-173`/`:217-224`; Windows conserva `guard.kill()`; doble de `CommandRunner` con descendientes y `ps` sin `uv` vivo

## T4 — Caché HF estable y reanudable (MEDIO, orden 4)

- [ ] RED: `just python-test-file model_store` con loader falso que falla y reanuda desde la misma ruta (assert de ruta, no de red)
- [ ] `model_store.py:96-118`: `<models>/.cache/<model_slug(config.embedding.model, config.embedding.revision)>` con `mkdir(parents=True, exist_ok=True)`, reutilizando `model_slug` de `config.py`
- [ ] Staging temporal por intento; `os.replace` e `is_materialized()` byte-a-byte; `finally` borra solo staging, nunca `.cache/`
- [ ] `embedder_gate.rs:115-126` conserva `.cache/` y el snapshot canónico; shortcut comentado; sin `%` de bytes (queda para 6.11); al terminar `embedder: provider=local paraphrase-multilingual-MiniLM-L12-v2` y `find .tepochcalli/models -name '*.incomplete'` vacío

## T5 — Rollback paralelo medido y visible (ALTO, orden 5)

- [ ] RED: `rollback_tiempo_paralelo_conserva_verify_y_registra_elapsed_ms`
- [ ] `rollback.rs:173-178` e `installer.rs:583` consumen `removal.rs::remove_scope(vault, path, &cancel)`; sin nueva primitiva
- [ ] `verify()` y `RollbackReport{compensated,leftovers,preserved}` intactos; `elapsed_ms: u128` con `Instant` en `rollback_install` (`:142`)
- [ ] `cli/install.rs:338-368` emite como primera línea `install: rollback elapsed_ms=<N>`; mensaje «instalación revertida tras cancelar — inspecciona `<vault>`» solo con `CancelToken` y `installed_version()` igual a `None`; publicar mediana de 5 corridas en fuseblk, `<5 s` como objetivo a calibrar y sin aserción dura

## T6 — Contrato de frame de error y demo sin red (MEDIO-ALTO, orden 6)

- [ ] RED: `tests/int_failure_frame_contract.rs` con `Ui` falso que cuenta `panel(...)`, nunca `contains`
- [ ] Exactamente un panel por fallo con causa tipada y contexto; cuatro filtros del gate verdes; evidencia medida de frame ≤200 ms, grupo <250 ms, `ps` sin `uv`, `provider=local`, sin `*.incomplete`
- [ ] Demo con dobles de `CommandRunner`: A timeout→46+contexto, B Esc en F7→frame→rollback medido→mensaje→detección revertida; salvedad HF real declarada
- [ ] `HeadlessUi`/`--non-interactive` sin regresión (`e2e_ui.rs:288-323`); `git diff --stat` solo con ficheros intencionados, sin `venv`/`db`/`models`/`.cache`

## T7 — Cierre documental y bump beta.5 (ÚLTIMO)

- [ ] Enmienda de `specs/spec-installer-wizard.md` (timeout 46, cancelación compartida, SIGINT, caché reanudable, rollback medido) sin ADR y con D1-D8 intactas
- [ ] Fila en `docs/BACKLOG.md` §8; mover fila 6.10 de `WORKFLOW.md` §2 a terminadas y borrar su summary
- [ ] Bump one-version a `0.1.0-beta.5` en los 11 ficheros de `git show --stat 9b29a4c`; Fase B 6.11 sin segundo bump
- [ ] `just rust-lock-refresh` → `just payload-lock` → `just payload-lock-check` → `just third-party` → `just rust-ci` → `just quality` → `just md-lint` → `just ci` (solo local, nunca en GitHub Actions)
- [ ] `git tag --list` sin tag nuevo; sin Release ni PyPI; sin tocar `README.md`, `LICENSE`, `opencode.json` raíz ni `obsidian-workspace/.opencode/`

## Checkpoints

- [ ] CP1 tras T1: `just rust-test-filter timeout_gate` + `just rust-test-filter exit_code_table_is_pinned_per_variant` + `just rust-ci`; código 46, 16 filas, `e2e_ui.rs` `40..=46`, stderr vivo; revisión de `code-reviewer`
- [ ] CP2 tras T2 (+T4 si acabó): `just rust-test-filter cancel_compartido` + `just rust-test-filter int_ui_screen_ownership` + `just rust-ci` + `just python-test-file model_store`; un solo token, 7 `is_cancelled()`, frame ≤200 ms
- [ ] CP3 tras T3: `just rust-test-filter cancel` + `just rust-lock-refresh` + `just third-party` + `just rust-ci`; `ps` sin `uv`, grupo <250 ms, deps directas, exit 41
- [ ] CP4 tras T4: `just python-test-file model_store` + `just python-test-file embedder_gate` + `just quality`; reanudación en `.cache/`, sin `*.incomplete`, sin `%`
- [ ] CP5 tras T5: `just rust-test-filter rollback_tiempo` + `just rust-test-filter int_rollback_integrity` + `just rust-ci`; `verify()` intacto, `elapsed_ms`, mediana publicada, mensaje visible
- [ ] CP6 tras T6: 4 filtros (`timeout_gate`, `cancel_compartido`, `cancel`, `rollback_tiempo`) + `just rust-ci` + `just quality`; un panel, demo sin red, métricas registradas, salvedad HF
- [ ] CP7 tras T7: locks + `just rust-ci` + `just quality` + `just md-lint` + `just ci`; 11 ficheros en `0.1.0-beta.5`, WORKFLOW movido, BACKLOG/spec alineados, sin tag/Release/PyPI/ADR

> `rust-test-filter` filtra por nombre de función: comprobar siempre `running N tests` con N ≥ 1. `test-file` es Python, no usarlo para Rust.

## Cierre (sin deploy)

**Recordatorio: sin deploy sin autorización explícita** — no crear tag, GitHub Release ni publicar en PyPI; sin ADR nuevo; la Fase B 6.11 continúa en `0.1.0-beta.5` sin segundo bump.

## Cierre de la ronda QA de beta.6 — 2026-11-30 (sin deploy)

Los checkboxes de beta.5 se conservan como registro histórico; esta ronda cerró en
`0.1.0-beta.6` las observaciones heredadas (commits `8a8e292` y `9c73cd8`):

- [x] A1 — ruta resuelta en `MenuView`/`HomeView`, `📂 <ruta>` en la franja inferior,
  `sin instalar` en el header; banner duplicado y placeholder retirados.
- [x] A2 — navegación ↑/↓/Tab; `k`/`j` fuera de leyenda, menú, `dialog_key` y docs del puerto,
  conservados como texto en inputs.
- [x] B1 — `network_preflight` con `probe_asset` (HEAD ~8 s, status-aware) sobre el sidecar de F3;
  404 ⇒ salida 20 con URL antes del primer write, sin F3 ni rollback. Install sigue fallando
  hasta que exista el asset (404 verificado para beta.5).
- [x] B2 — `Notice` con `Cancel ⇒ Aborted`, watcher que resuelve con SIGINT, cuerpo multi-línea
  con `Clear` previo y H11 sin espera de tecla; 300,7 ms al resolver el diálogo.
- [x] Bump one-version a `0.1.0-beta.6` (11 ficheros + default de `pypi-publish-beta`) y
  `just rust-ci` verde (565 tests). Sin tag, Release, PyPI ni ADR nuevo.

Abiertos para una ronda posterior: Change Embedder y `%` de progreso HF; la mediana de rollback
de 15,0 s sigue siendo riesgo aceptado, no SLA.
