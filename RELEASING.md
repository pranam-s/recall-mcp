# Releasing Recall-MCP

This is the maintainer checklist for a tagged release. The repository has three
Rust crates, a web UI, and release archives.

## Shipped assets

A tagged release carries three archives (`recall-mcp-linux-x86_64.tar.gz`,
`recall-mcp-windows-x86_64.zip`, `recall-mcp-macos-aarch64.tar.gz`), one
CycloneDX SBOM per crate, and `SHA256SUMS.txt` over the assets. Each archive
contains `recall` and `recall-cli` (`.exe` on Windows), `LICENSE`, and
`README.md`. The release workflow builds and uploads them; the manual
fallback is under Tag and GitHub release below.

## Publishing setup

Distribution is GitHub release archives and building from source. The
crates are not published to crates.io, and no registry token or release
environment is part of releasing. `server.json` therefore carries no
`packages` entry by design: a cargo entry would point at crates.io, where
these packages do not exist. The website-only `server.json` can be listed
in the MCP registry later without publishing any package (D-022).

The workflow is optional maintainer automation. When it is enabled, a `v*` tag
push or a manual run with an existing tag starts it. It verifies the pins, runs
the gates, builds Linux, Windows, and macOS archives, generates an SBOM and
provenance attestations, and creates the GitHub release from the notes file.
A manual run can set the `dry_run` input to verify and build only, skipping
GitHub release creation. Release creation is idempotent: an existing GitHub
release receives its assets with `gh release upload --clobber`, and every
workflow-created release includes a collision-checked `SHA256SUMS.txt` over
its assets.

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
| OCI package entry in `server.json`, once added back after the image is published | cargo test metadata guard, when the entry is present |
| `web/package.json` | workflow grep |
| README status line | workflow grep and cargo test metadata guard |
| `CHANGELOG.md` heading | workflow grep; the entries are manual |
| `releases/NOTES-X.Y.Z.md` exists | workflow check |
| `releases/NOTES-X.Y.Z.md` content | manual |
| Hardcoded version literal in `crates/recall-server/tests/metadata.rs` | cargo test metadata guard |
| Healthz reply version in `docs/clients.md` | cargo test metadata guard |

The release workflow checks every pin above before it builds
anything: the `Cargo.toml` workspace and path-dependency versions, the
`Cargo.lock` workspace blocks, OpenAPI, MCP, CITATION (version and
`date-released` format), `server.json`, `web/package.json`, the README status
line, the `CHANGELOG.md` heading, and that the release notes file exists. The
`server.json` check counts exactly one version pin: the file has no
packages entry by design (see Publishing setup above).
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

3. Let the workflow build the release assets. A `v*` tag push (or a manual
   run with `dry_run` false) verifies the pins, runs the gates, builds the
   Linux, Windows, and macOS archives, generates SBOMs and provenance
   attestations, and creates the GitHub release from
   `releases/NOTES-X.Y.Z.md` with `SHA256SUMS.txt`.
4. Check the release assets: three archives, three SBOMs, and
   `SHA256SUMS.txt` (`sha256sum -c SHA256SUMS.txt` on the downloaded assets).
   To assemble a release by hand instead, upload the same assets with
   `gh release create` and the notes file as the body.


## Source-build smoke

After a release, smoke-test the source install in a clean directory:

```sh
cargo install --path crates/recall-cli --locked
recall --version
recall remember --db smoke.db --namespace smoke --text "release smoke"
recall recall --db smoke.db --namespace smoke --query release
```

The tagged variant installs the same binaries from the release tag:

```sh
cargo install --locked --git https://github.com/pranam-s/recall-mcp --tag vX.Y.Z recall-mcp-cli
```

## Docker

The `Dockerfile` is in the repository, but no image is published, and `server.json`
carries no OCI package entry yet. Add the OCI package entry back only after an
image is published under the release tag, with identifier
`ghcr.io/pranam-s/recall-mcp:X.Y.Z`, stdio transport, a `docker` runtime hint,
`serve --stdio` arguments, and the Dockerfile's
`io.modelcontextprotocol.server.name` label value as the server name.

## Rollback

Release tags are protected against deletion and rewrites. If a release is
broken:

1. leave the faulty tag and release in place;
2. fix forward with a patch tag and a new GitHub release (for example,
   `v0.5.1` fixes `v0.5.0`);
3. note the problem and the replacement in `CHANGELOG.md` and the new
   release notes.

To replace assets on an existing release, re-run the workflow: the release
step uploads with `--clobber` and regenerates `SHA256SUMS.txt`.
