# benchmarks/ — working data of the measurements

**Local** directory, not versioned (everything here is in `.gitignore` except this
README). It only holds what a bench **materializes on disk**: temporary vaults,
copies of the corpus, indexes. They are disposable artifacts of 10-150 M; you can
delete them without losing anything.

Distribution of responsibilities, so as not to confuse three things that are
called similarly:

| What | Where |
| --- | --- |
| **Code** of the benches | `tests/benchmarks/` |
| Published **evidence** (report + JSON with n, method, host and command) | `docs/diagnosis/` |
| **Working data** (vaults, copied corpus, indexes) | `benchmarks/` ← here |

Rule: if a file here serves to reproduce a figure in `docs/`, it is **not**
committed — the command and the JSON result are committed, which is what the
evidence hierarchy (D8: `medido > estimado > declarado`) requires.
