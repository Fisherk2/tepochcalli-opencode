## beta.20 — Pins-first, batch API acotado, 429 honesto, Update sin flip diferido

**Plan:** `tasks/plan.md` §Phase 6.14 (beta.20). Fuente: `docs/diagnosis/beta19-field-report.md`.
**Orden cerrado:** S-pins → S-batch → S-gate429 → S-update → S-close. Sin tag, sin Release, sin
PyPI, sin `push`.

* [x] T00 Scratch worktrees `/tmp/opencode/beta20-<SPn>`, recetas `just` desde scratch, retirada al
      cerrar
* [x] T01 (SP2) Cancelación real del pin medida (fake 18276 ms): veredicto registrado
* [x] T02 (SP3) `num_retries=0` en litellm 1.110.4 y 1.113.5: forma 3a/3b elegida
* [x] T03 (SP4) Imports privados cocoindex 1.4.0 confirmados o rutas nuevas listadas
* [x] T04 (SP5) Índices torch: versión por extra y rangos CC fijados
* [x] T05 (SP1) ⛔ Solo el dueño con su clave: probe batch gateway 64/128, resultado sin clave, no
      bloquea (ejecutado por agente con autorización del dueño: primero OpenRouter 429 no
      concluyente, después Go 64/128 aceptados vía curl UA-httpx)

**CP-B20-1** · [x] informe SP2–SP5 sin secretos · [x] SP1 anotado o pendiente del dueño ·
[x] `git status --porcelain` vacío · [x] worktrees retirados · sin commit

* [x] T06 (FZ-1) Contraer + enmienda `spec-mcp-server`; `wc -l` <500
* [x] T07 (FZ-2) `spec-rag-engine` batch32/conteo lote; `wc -l` <500
* [x] T08 (FZ-3) `spec-embeddings` hub2.x/litellm/torch; `wc -l` <500
* [x] T09 (FZ-4) `spec-installer-wizard` marker/V-19/config-solo-TOML/uv; `wc -l` <500
* [x] T10 (FZ-5) ADR-029 *Proposed* + fila en ARCHITECTURE

**CP-B20-2 ⛔** · [x] `just md-lint` verde · [x] `wc -l` <500 ×4 specs · [x] preguntar al dueño:
¿acepta ADR-029 (FTR→Accepted)? sin aceptación no T11 · [x] commit tanda documental

* [x] T11 maturin 1.16 ×3 + shortcut `Justfile:458-462`
* [x] T12 hub 2.7.0 venv+`HF_PIN`
* [x] T13 ruff 0.17.7 doble pin
* [x] T14 torch divergente + rocm 7.14.1, diff `uv.lock` inspeccionado
* [x] T15 litellm 1.113.5 + suelos
* [x] T16 mypy 2.4.1 strict verde o revert documentado + dev últimas
* [x] T17 cocoindex 1.4.0 + markitdown 0.1.10, SP2 re-medido
* [x] T18 Rust crate a crate `rust-update`
* [x] T19 uv 0.13.16 commit separado, quirk re-verificado

**CP-B20-3** · [x] `just quality` · [x] `just test-converter` · [x] `just test-engine` ·
[x] `just rust-ci` · [x] `just rust-wheel-verify` · [x] `just payload-lock-check` ·
[x] `just bench-smoke` · [x] `just third-party` sin diff

* [x] T20 S-batch gather ordenado batch32, golden verde, `app_chunks` ≤500 — 920a410; 150 chunks golden ⇒ 6 requests [1,63]×2+[1,21], concurrencia 1; quality 920, engine 85, bench Δ1705 ms
* [x] T21 gate single-shot 429⇒`rate_limited` 1 intento + bound SP2, fakes 18276/429 — d037463; `latency_gate.py` nuevo (`app.py` 812→712)
* [x] T22 `search` 3a/3b ⇒ `rate_limited` sin 120 s — 9cd702e; forma 3b (`_DirectLiteLLMOp`)

**CP-B20-4** · [x] `just quality` 941 (930→941) · [x] `just test-engine` 85 · [x] `just test-converter` 12 ·
[x] `just test-mcp-tools` 82 · [x] `just test-mcp-wire` 33 · [x] golden verde · [x] commits separados
(d037463, 9cd702e; T20 920a410)

* [x] T23 `installed_extra.rs` marker/derivado/re-sonda, `installer_venv` no crece — 429143f; 1226 líneas
* [x] T24 V-19 flip visible + `config` solo TOML (grep `run_deps_sync`) — 7146d5b; `update` 449 líneas

**CP-B20-5** · [x] `just rust-ci` · [x] `just rust-smoke` · [x] vault divergente sin cambio ⇒ 0 flip
torch

* [x] T25 bump espejo 16 ficheros — 4bb5aee
* [x] T26 CHANGELOG §beta.20; README solo con OK CP-B20-6 — 1ee8113
* [x] T27 (alcance aprobado por el dueño: revisión final GO + md-lint 0/92 + mermaid-check OK + test-acceptance 10 + bench-smoke Δ2591 ms PASS + rust-wheel-verify OK rueda 0.1.0b20 14924359 B/payload 956; just ci completo y coverage omitidos por decisión expresa del dueño al publicar solo PyPI)

**CP-B20-6 ⛔** · [x] revisión GO 2.ª pasada (code/security/test/deps/a11y) · [x] README autorizado · [x] publicación solo PyPI `0.1.0b20` (14.924.359 B, 2026-12-16T22:38:31Z, probe uvx OK) sin tag/Release/push · [x] decisión dueño: publicar sin just ci/coverage (omitidos declarados)
· evidencia: `4bb5aee` bump, `1ee8113` docs T26, `1d9b769` Rust (F-1 flip→U5/a11y V-19/symlink/marker/tests), `4db3332` Python (gate headroom/pre-import, tests G1/G2/G5/G6/G14/G16/G12, spec local), `5e10eff` docs corrector, `ae85c0f` T27 parcial; `test-mcp-wire` 33 por composición desde CP-B20-4
