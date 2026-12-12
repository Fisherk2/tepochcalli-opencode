# Referencias externas — §5 (R-001…R-022)

> Índice y fuentes: [docs/BACKLOG.md](../BACKLOG.md). R-001…R-017 no se reescriben; R-018…R-022
> son las fuentes nuevas del flujo consola 2026-12-01 (historias en
> [wizard-cli-flujo-consola.md](wizard-cli-flujo-consola.md), decisiones en
> [decisiones.md](decisiones.md)).

## 5. External references and research

Repositorios de referencia del conversor (R-013 a R-016) y resto de fuentes consultadas:

| ID | Source | What was consulted | URL / citation | Related [story ID / question ID] |
| ---- | ------- | ------------------- | --------------- | ---------------------------------- |
| R-001 | Opencode V2 docs | documentación del harness (componente Agente y propósito general) | <https://opencode.ai/v2/docs> | US-001, US-004 |
| R-002 | CocoIndex (GitHub) | una de las 5 opciones de motor RAG | <https://github.com/cocoindex-io/cocoindex> | D-001 |
| R-003 | LEANN (GitHub) | una de las 5 opciones de motor RAG | <https://github.com/StarTrail-org/LEANN> | D-001 |
| R-004 | LightRAG (GitHub) | una de las 5 opciones de motor RAG | <https://github.com/HKUDS/LightRAG> | D-001 |
| R-005 | RAG-Anything (GitHub) | una de las 5 opciones de motor RAG | <https://github.com/HKUDS/RAG-Anything> | D-001 |
| R-006 | PageIndex (GitHub) | una de las 5 opciones de motor RAG | <https://github.com/VectifyAI/PageIndex> | D-001 |
| R-007 | CocoIndex docs | documentación leída del motor elegido; base de la tabla de comparación | <https://cocoindex.io/docs/> | D-001 |
| R-008 | Opencode MCP servers | cómo configurar un MCP en Opencode (en `obsidian-workspace/opencode.json`) | <https://opencode.ai/v2/docs/mcp-servers/> | US-003, US-006, US-005 |
| R-009 | Convertidor a Markdown (mcp/microsoft/markitdown) | convertidor a markdown como herramienta adicional | <https://github.com/mcp/microsoft/markitdown> | US-006, D-003 |
| R-010 | Guía de instalación markitdown-mcp | guía de instalación del convertidor | <https://mcp.directory/blog/markitdown-mcp-complete-guide-2026> | US-006, D-003 |
| R-011 | Opencode plugins | plugin/tool futuro para asegurar el uso del MCP y del RAG | <https://opencode.ai/v2/docs/build/plugins/> | US-005 |
| R-012 | codice-opencode | proyecto de referencia con la misma arquitectura de instalación y gestor de paquetes (`template/`, bunx) | <https://github.com/Fisherk2/codice-opencode> | US-005, D-005, D-006 |
| R-013 | firecrawl/anydoc | motor Rust de conversión, fallback del conversor | <https://github.com/firecrawl/anydoc> | US-H1 |
| R-014 | ofershap/mcp-server-anydoc | MCP anydoc de referencia/fallback | <https://github.com/ofershap/mcp-server-anydoc> | US-H1 |
| R-015 | microsoft/markitdown | conversor incumbente | <https://github.com/microsoft/markitdown> | US-H1 |
| R-016 | codice-opencode `src/` | mapeo de módulos de Codice a Rust (anexo de §4) | <https://github.com/Fisherk2/codice-opencode/tree/main/src> | D-006, anexo §4 |
| R-017 | tepochcalli-opencode | repositorio del proyecto; link e info de contacto del wizard | <https://github.com/Fisherk2/tepochcalli-opencode> | US-H5 |
| R-018 | huggingface_hub tag `v1.33.0` | implementación de la descarga en proceso: `src/huggingface_hub/_snapshot_download.py`, `file_download.py`, `constants.py` (sin reanudación entre procesos; `dry_run` para el total real) | <https://github.com/huggingface/huggingface_hub/releases/tag/v1.33.0> | US-V11, US-V13, D-012 |
| R-019 | huggingface_hub PR #4228 → #4306 | fin de la reanudación entre procesos: la caché de `1.33.0` no reanuda en un proceso nuevo; la descarga reinicia desde el principio | <https://github.com/huggingface/huggingface_hub/pull/4306> | US-V13, D-012 |
| R-020 | Hugging Face Hub — API viva, consultada 2026-12-01 | `mistralai/Mistral-Multimodal-Embed-1B`: 1.241.620.224 params, BF16 ≈ 2,48 GB, etiqueta `embeddings`, `custom_code` (⇒ `trust_remote_code`), `lastModified` 2026-12-01 (⇒ repo mutable, pineo por SHA obligatorio); `Qwen/Qwen3-Embedding-8B`: 7.567.295.488 params, BF16 ≈ 15,1 GB en 4 shards, etiqueta `text-embeddings-inference`, 4096 dims (⇒ re-index completo; excede F1 RAM ≥ 8 GB); repo completo MiniLM ≈ 4,62 GB frente a los ~470 MB del peso (⇒ el e calcula con `dry_run=True`, nunca con `size_mb` del preset) | <https://huggingface.co/mistralai/Mistral-Multimodal-Embed-1B> · <https://huggingface.co/Qwen/Qwen3-Embedding-8B> | US-V11, US-V13, D-012 |
| R-021 | Opencode docs — consola OpenCode Go (embedding models) | modo API: endpoint `https://opencode.ai/inference/go/openai/v1/embeddings`, `Bearer $OPENCODE_API_KEY`; modelos `text-embedding-3-small`, `qwen3-embedding-8b`, `gemini-embedding-2` (el ejemplo `qwen3-embedding-8b` de V-12 es un ID de Go, no de HF) | <https://opencode.ai/docs/console/go/#embedding-models> | US-V12, D-012 |
| R-022 | dev-solve — guía de descarga HF (DESCARTADA) | descartada por el dueño 2026-12-01: recomienda `huggingface-cli` (renombrado a `hf`) y el extra `hf_transfer`, inexistente en huggingface_hub 1.33.0; no fundamenta ningún requisito | <https://dev-solve.com/posts/4076cec> | — (antirreferencia de US-V13) |

Notas de 2026-12-01:

* **R-022 descartada:** queda registrada solo como antirreferencia (no usarla en specs ni código).
* **Ambigüedad registrada:** el dueño pegó dos veces la URL de OpenCode Go; se resuelve como una
  sola fuente (R-021). Si la segunda pegada pretendía apuntar a otra página, R-021 debe dividirse.
* **R-020:** shas y tamaños medidos contra la API viva el 2026-12-01; al ser `mistralai/...` un
  repo mutable, cualquier requisito de descarga debe pinear commit SHA antes de bajar pesos.
