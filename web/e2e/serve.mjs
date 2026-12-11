// Starts one production-shaped Recall-MCP server: the Rust binary serving the
// built UI (web/dist) and the API from a throwaway database. Playwright's
// webServer waits on /healthz before running tests.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, "..", "..");
const exe = join(repoRoot, "target", "debug", process.platform === "win32" ? "recall-cli.exe" : "recall-cli");
const webDir = join(repoRoot, "web", "dist");

// Preflight: fail with the remedy, not a spawn ENOENT or a missing-page 404.
if (!existsSync(exe)) {
  console.error(
    `recall-cli binary not found at ${exe}. ` +
      "Build it first: cargo build -p recall-mcp-cli --locked",
  );
  process.exit(1);
}
if (!existsSync(join(webDir, "index.html"))) {
  console.error(
    `web build not found at ${webDir}. ` +
      "Build it first: npm ci && npm run build (run npm inside web/)",
  );
  process.exit(1);
}

const tempDir = mkdtempSync(join(tmpdir(), "recall-e2e-"));
const db = join(tempDir, "e2e.db");
const port = process.env.RECALL_E2E_PORT ?? "8799";
const apiKey = process.env.RECALL_E2E_API_KEY;
const args = ["serve", "--bind", `127.0.0.1:${port}`, "--db", db, "--web-dir", webDir];
if (apiKey) args.push("--api-key", apiKey);

const cleanup = () => {
  try {
    rmSync(tempDir, { recursive: true, force: true });
  } catch {
    // Best effort: the OS reclaims tmpdir eventually; never mask the real exit.
  }
};

const child = spawn(exe, args, {
  stdio: ["ignore", "inherit", "inherit"],
});

child.on("error", (error) => {
  console.error(`failed to start ${exe}: ${error.message}`);
  cleanup();
  process.exit(1);
});

child.on("exit", (code, signal) => {
  cleanup();
  if (signal) {
    console.error(`recall-cli terminated by signal ${signal}`);
    process.exit(1);
  }
  process.exit(code ?? 1);
});

const shutdown = () => {
  child.kill();
  cleanup();
  process.exit(1);
};
process.on("SIGINT", shutdown);
process.on("SIGTERM", shutdown);
