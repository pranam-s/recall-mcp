## Summary

What changed and why.

## Scope

- [ ] Core (`recall-core`)
- [ ] Server (`recall-server`)
- [ ] CLI (`recall-cli`)
- [ ] Web
- [ ] Evals
- [ ] Release or docs

## Breaking changes and migration

List any response-shape, CLI, or config change, with the migration step. Write
"none" when there is none.

## Verification

Paste the exact commands you ran and their results. Do not mark a gate as passed
if it did not run. The canonical command list is in `CONTRIBUTING.md` under
Local gates.

- [ ] `.\scripts\with-msvc.ps1 cargo fmt --all -- --check`
- [ ] `.\scripts\with-msvc.ps1 cargo clippy --workspace --all-targets --all-features --locked '--' -D warnings`
- [ ] `.\scripts\with-msvc.ps1 cargo test --workspace --locked`
- [ ] `.\scripts\with-msvc.ps1 cargo test --workspace --doc --locked`
- [ ] `.\scripts\with-msvc.ps1 cargo llvm-cov -p recall-mcp-core --fail-under-lines 90 --fail-under-regions 90 --summary-only --locked`
- [ ] `cargo audit`
- [ ] `cargo deny check`
- [ ] `cargo +stable-x86_64-pc-windows-gnu test --workspace --target x86_64-pc-windows-gnu --locked`
- [ ] `cd web && npm ci && npm audit --audit-level=high && npm run build && npx playwright test`
- [ ] ONNX eval (if the `onnx` feature changed)

## Known gaps

Anything not run, blocked, or deferred. Say plainly what is missing.

## Notes for the reviewer

Risky areas, design decisions, and links to the relevant ADR.
