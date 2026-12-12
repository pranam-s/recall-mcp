# Recall-MCP evaluation: 0.5.0

The measured results on this page come from runs on 2026-12-12 in a Windows MSVC build with rustc 1.100.0 against commit `deef228`, the parent of the commit that pins these numbers, unless a row names another toolchain. No external
benchmark is claimed.

## Test suite

`cargo test --workspace --locked`: 242 passed, 0 failed, 3 ignored.

| Suite | Passed | Covers |
|---|---:|---|
| recall-core unit | 132 | models, validation, views, crypto, embedders, scorer, store CRUD, update, recall ranking and ties, tag filters, packed cache, `data_version`, encryption upgrade and forensic cleanup, embedder guard, schema version, export/import, capture chunking, OpenAI request/dimension/redaction |
| recall-core golden eval | 2 | 100-query golden gate and hash semantic diagnostic |
| recall-core proptests | 4 | crypto roundtrip/AAD, FTS syntax, chunking invariants, scorer linearity and bounds |
| recall-core ignored | 3 | FTS query-plan probe, p95 harness, cost breakdown (manual gates) |
| recall-server unit | 53 | error/status mapping, JSON error contract, auth, rate limiting and bucket bound, Host/Origin scheme, security headers, slow-embedder responsiveness, MCP info, list cap/offset, capture, OpenAPI drift, metrics |
| recall-server API | 12 | REST CRUD, auth matrix, pagination, compact/full views, 400/404/405/413/415/429 JSON errors, security headers, origin scheme, capture rollback |
| recall-server MCP HTTP | 6 | initialize/tools/list/tools/call, stateless 2026-07-28 discover/list/call, API key, tools/list byte budget, compact vs full vs text sizes |
| recall-server metadata | 3 | version pins across server.json/CITATION/README/release notes; six MCP tools in source and OpenAPI; auth schemes; README contents and internal-note guard |
| recall-server proptest | 1 | token-bucket partition and burst bound |
| recall-cli unit | 15 | config precedence, embedder selection, origin validation, BOM tolerance |
| recall-cli e2e | 12 | remember/recall/export/import, update, encryption, backup/vacuum, compact defaults, text format, list page, stats, capture, keygen, forget, `recall` alias, env fallbacks |
| recall-cli stdio | 2 | legacy initialize conformance and stateless 2026-07-28 discover/list/call |

Doc tests: `cargo test --workspace --doc --locked` passed (0 doc tests defined).

Optional features: `cargo test -p recall-mcp-core --features 'onnx openai' --lib`
with onnxruntime 1.28.0 and a model cache: 141 passed, 2 ignored (the
feature-gated ONNX and OpenAI tests plus the default suite). The full
`cargo test --workspace --all-features` run measured 250 passed, 0 failed,
4 ignored.

Formatting and lints:

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`:
  0 warnings.

## Coverage

`cargo llvm-cov -p recall-mcp-core --fail-under-lines 90 --fail-under-regions 90
--summary-only --locked`, in a Windows MSVC build on 2026-12-12:

- recall-core: 95.63% lines, 93.36% regions, above the 90% gate.
- Branch coverage is unmeasured: cargo-llvm-cov 0.9.1 has no branch fail-under
  on stable (D-010 amendment).

Per-file lines: capture 95.92%, crypto 98.82%, embed 100%, error 100%, export 100%, lib 76.92%, models 93.39%, scorer 100%, sqlite 94.16%, store 0.00%, util 100%, validation 98.35%, views 99.32%.

`llvm-cov` cannot run on windows-gnu (D-010), so coverage is measured in a
Windows MSVC build.

## Retrieval quality

Corpus: 100 memories across `product`, `ops`, and `research`. Golden set: 100
queries (50 lexical, 30 tag-scoped, 20 temporal), gate hit-rate@5 >= 0.85 and
MRR@10 >= 0.80.

```text
golden: 99/100 hit-rate@5 = 0.990 (gate >= 0.85), MRR@10 = 0.985
  embedder: hash-256
semantic (diagnostic): 34/50 hit-rate@5 = 0.680 (gate >= 0.85), MRR@10 = 0.525
  embedder: hash-256
semantic: 50/50 hit-rate@5 = 1.000 (gate >= 0.85), MRR@10 = 0.740
  embedder: onnx:all-minilm-l6-v2-q
```

The ONNX run used fastembed 7.6.1 and onnxruntime 1.28.0 through
`ORT_DYLIB_PATH`, one test thread, and a fresh model cache. The semantic gate
is hit-rate@5; MRR is reported for the record. The hash diagnostic is expected
to be weak on paraphrases and does not gate.

Labelling rules and file descriptions live in [evals/README.md](../evals/README.md).

## Recall latency at 10k

The design target is 25 ms p95 at 10,000 memories. The harness seeds 10,000
embedded memories, runs 100 untimed warm-up recalls, then times 1,000 recalls.
p95 is the 95th percentile of those timed recalls: 95% finish at or below that
value.

Command:

```sh
cargo test -p recall-mcp-core --release --test p95_latency -- --ignored --nocapture --test-threads=1
```

Run it with `--test-threads=1`: the cost-breakdown test seeds its own 10k store
and distorts p95 when both ignored tests run in parallel. The harness runs only
when invoked manually.

## Token budgets

`cargo test -p recall-mcp-server --test mcp_http -- --nocapture` measures the
budgets: `tools/list` stays at 3,370 bytes against a 4,600-byte budget, and one
compact recall hit is 598 bytes, with the full table and method in
[TOKEN-EFFICIENCY.md](TOKEN-EFFICIENCY.md).

## Web UI

`cd web && npm run build && npx playwright test`: 8 passed, including a keyed
server on a second port. `@axe-core/playwright` runs WCAG 2.1 A/AA on the
loaded page, the expanded metrics state, and the open delete dialog: 0 violations. The suite covers
create/recall with breakdowns, keyboard paging, capture, metrics, stats with the
embedder identity, pin/unpin and delete with a native dialog and focus return,
and API-key save/clear with sessionStorage persistence.

## Dependency and security gates

- `cargo audit`: 0 vulnerabilities. Two allowed unmaintained warnings: `chrono`
  (transitive through rmcp/schemars) and `paste` (transitive through fastembed's
  tokenizers), recorded in `audit.toml` and `deny.toml` with a 2026-12-11 review
  date. Neither has a known vulnerability or upstream fix.
- `cargo deny check`: advisories, bans, licenses, and sources pass. Licenses are
  permissive and MIT-compatible.
- npm: `npm audit --audit-level=high` reports 0 vulnerabilities on the refreshed
  lockfile.
- The web dependency refresh targeted Vite 8.3.6, React 19.3.1, Playwright 1.65,
  and axe 4.14; the committed lockfile records what resolved.

## Toolchains

- Primary: windows-msvc through `scripts/with-msvc.ps1` (vcvars64).
- Secondary: `cargo +stable-x86_64-pc-windows-gnu test --workspace --target
  x86_64-pc-windows-gnu --locked`.
- MSRV: 1.89 default features, 1.92 all features. Run both checks locally.

## Gaps and unmeasured areas

- No Docker image is published. The Dockerfile is in the repository, and
  `server.json` does not list an OCI package yet.
- Branch coverage: no stable fail-under flag.
- OpenAI calls: the embedder has never been called live; no API key was
  available.
- Client integrations: transport tests exist, but the six client snippets are
  starting points and have not been verified against every client.
