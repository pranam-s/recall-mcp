# Releasing Recall-MCP

This is the maintainer checklist for a tagged release. The repository has three
Rust crates, a web UI, and release archives.

## Shipped assets

The v0.5.0 GitHub release carries `recall-mcp-windows-x86_64.zip` and
`SHA256SUMS.txt`. The zip contains `recall.exe`, `recall-cli.exe`, `LICENSE`, and
`README.md`. Those assets were built and uploaded by hand; the release workflow
has not produced a release yet.

## Publishing setup

The crates.io packages have not been published. `server.json` carries no
`packages` entry until they are published. Add the cargo package entry back
only after the crates.io publish resolves, with identifier `recall-mcp-cli`,
the published version, stdio transport, and `serve --stdio` arguments. Do not
submit `server.json` to the MCP registry until then: a cargo package entry
points at crates.io and will not resolve before then.
The release workflow's publish job needs:

- a crates.io API token with publish rights for `recall-mcp-core`,
  `recall-mcp-server`, and `recall-mcp-cli`, stored as the
  `CARGO_REGISTRY_TOKEN` repository secret;
- a GitHub environment named `release`.

The workflow is optional maintainer automation. When it is enabled, a `v*` tag
push or a manual run with an existing tag starts it. It verifies the pins, runs
the gates, builds Linux, Windows, and macOS archives, generates an SBOM and
provenance attestations, and creates the GitHub release from the notes file.
A manual run can set the `dry_run` input to stop after verification and
builds, skipping the crates.io publish and the GitHub release. Publishing and
release creation are idempotent: already-published crate versions are
skipped, an existing GitHub release receives its assets with
`gh release upload --clobber`, and every workflow-created release includes a
collision-checked `SHA256SUMS.txt` over its assets.

## Version pins

Set the version to `X.Y.Z` in each place below. The Check column names what
verifies it. Workflow grep is the release workflow verify job. Cargo test is
the metadata guard in `crates/recall-server/tests/metadata.rs`. Manual means
a person checks it before tagging, because no automated check covers it yet.

| Place | Check |
|---|---|
| `[workspace.package] version` in `Cargo.toml` | workflow grep and cargo test metadata guard |
| Path-dependency `version` fields in `Cargo.toml` | workflow grep |
| `Cargo.lock` workspace blocks (run `cargo check --locked` after the manifest change) | workflow grep and the `--locked` builds |
| `info.version` in `crates/recall-server/src/openapi.json` | workflow grep |
| MCP `version` literal in `crates/recall-server/src/mcp.rs` | workflow grep |
| `CITATION.cff` `version` | workflow grep and cargo test metadata guard |
| `CITATION.cff` `date-released` | workflow grep (format); the date value itself is manual |
| `server.json` top-level `version` | workflow grep and cargo test metadata guard |
| Cargo package entry `version` in `server.json`, once added back after publish | cargo test metadata guard, when the entry is present |
| OCI package entry in `server.json`, once added back after the image is published | cargo test metadata guard, when the entry is present |
| `web/package.json` | workflow grep |
| README status line | workflow grep and cargo test metadata guard |
| `CHANGELOG.md` heading | workflow grep; the entries are manual |
| `releases/NOTES-X.Y.Z.md` exists | workflow check |
| `releases/NOTES-X.Y.Z.md` content | manual |
| Hardcoded version literal in `crates/recall-server/tests/metadata.rs` | cargo test metadata guard |
| Healthz reply version in `docs/clients.md` | cargo test metadata guard |

The release workflow checks every pin above before it publishes or builds
anything: the `Cargo.toml` workspace and path-dependency versions, the
`Cargo.lock` workspace blocks, OpenAPI, MCP, CITATION (version and
`date-released` format), `server.json`, `web/package.json`, the README status
line, the `CHANGELOG.md` heading, and that the release notes file exists. The
`server.json` check counts one version pin while no packages entry exists;
update it to two when the cargo package entry is added back after publish.
The CITATION date value itself, the changelog entries beyond the heading,
and the release notes content still need a manual check.

## Gates

Run the local gates from a clean checkout before tagging. The canonical list is
in `CONTRIBUTING.md` under Local gates, with the MSVC wrapper as the primary
Windows run. Run that list locally before you tag. This file does not repeat
the commands, so the two lists cannot drift apart.

Record the measured results in `docs/EVALUATION.md`: tests, coverage, the golden
and semantic evals, and the web and axe results. The ignored 10k p95 harness
is a manual gate with a 25 ms design target. Record its result there too. The
web build must keep axe WCAG 2.1 AA at 0 violations.

When the release workflow is used, its verify job runs these exact commands on
the tag:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --doc --locked
cargo audit
cargo deny check
cargo llvm-cov -p recall-mcp-core --fail-under-lines 90 --fail-under-regions 90 --summary-only --locked
cargo +1.89.0 check --workspace --all-targets --locked
cargo +1.92.0 check --workspace --all-targets --all-features --locked
npm ci && npm run build   (in web/)
```

That verify step is the workflow check. The fuller local list in
`CONTRIBUTING.md` additionally covers the windows-gnu test run and the
Playwright suite with its axe scans; the workflow's web gate builds the UI
but does not run the browser suite.

## Tag and GitHub release

1. Merge the release commit to `master`.
2. Create an annotated tag and push it:

   ```sh
   git tag -a vX.Y.Z -m "Recall-MCP X.Y.Z"
   git push origin vX.Y.Z
   ```

3. Build the release assets for the platforms you ship. The v0.5.0 release was
   assembled by hand: the Windows x86_64 zip and `SHA256SUMS.txt` were uploaded
   to the GitHub release, with the body taken from `releases/NOTES-X.Y.Z.md`.
4. Check the release assets. The v0.5.0 release carries
   `recall-mcp-windows-x86_64.zip` with `recall.exe`, `recall-cli.exe`, `LICENSE`,
   and `README.md`, plus `SHA256SUMS.txt`.

The release workflow, when used, verifies the pins, runs the gates, builds Linux,
Windows, and macOS archives, generates an SBOM and provenance attestations, and
creates the GitHub release from `releases/NOTES-X.Y.Z.md`.

The publish job in the workflow handles crates.io in the order below. It needs
the token and environment described above and has not been run yet.

## Crates.io

The manifests use the names `recall-mcp-core`, `recall-mcp-server`, and
`recall-mcp-cli`, and no version is on the registry. If you decide to publish,
use this order and wait for the index between steps:

```sh
cargo publish -p recall-mcp-core --locked
cargo publish -p recall-mcp-server --locked
cargo publish -p recall-mcp-cli --locked
```

The workflow's publish job does the same thing with `CARGO_REGISTRY_TOKEN` and
the `release` environment. After publishing, smoke-test the crates in a clean
directory:

```sh
cargo install recall-mcp-cli --version X.Y.Z
recall --version
recall remember --db smoke.db --namespace smoke --text "release smoke"
recall recall --db smoke.db --namespace smoke --query release
```

## Docker

The `Dockerfile` is in the repository, but no image is published, and `server.json`
carries no OCI package entry yet. Add the OCI package entry back only after an
image is published under the release tag, with identifier
`ghcr.io/pranam-s/recall-mcp:X.Y.Z`, stdio transport, a `docker` runtime hint,
`serve --stdio` arguments, and the Dockerfile's
`io.modelcontextprotocol.server.name` label value as the server name.

## Rollback

Crates.io versions cannot be overwritten. If a published crate is broken:

1. yank the affected version with `cargo yank --version X.Y.Z <crate>`;
2. publish a patch version with the fix;
3. note the yank and the replacement in `CHANGELOG.md` and the release notes.

Never delete a tag that has a published crate behind it. Document the problem and
ship a new tag.
