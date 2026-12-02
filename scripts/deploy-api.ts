import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const repositoryRoot = resolve(import.meta.dir, "..");
const flyConfigPath = resolve(repositoryRoot, "fly.toml");
const dockerfilePath = resolve(repositoryRoot, "Dockerfile");
const dryRun = Bun.argv.includes("--dry-run");

function requiredTomlString(source: string, key: string): string {
  const match = source.match(new RegExp("^\\s*" + key + "\\s*=\\s*[\"']([^\"']+)[\"']\\s*(?:#.*)?$", "m"));
  if (!match) {
    throw new Error(`fly.toml must define a non-empty ${key}`);
  }
  return match[1]!;
}

let flyConfig: string;
try {
  flyConfig = readFileSync(flyConfigPath, "utf8");
} catch {
  throw new Error("Could not read fly.toml");
}

const app = requiredTomlString(flyConfig, "app");
const region = requiredTomlString(flyConfig, "primary_region");
if (!/^[-a-z0-9]+$/.test(app) || !/^[a-z]{3}$/.test(region)) {
  throw new Error("Fly app name or primary region in fly.toml is invalid");
}

const command = [
  "fly",
  "deploy",
  "--config",
  "fly.toml",
  "--dockerfile",
  "Dockerfile",
  "--remote-only",
];

console.log("123notes.now API deployment plan");
console.log(`  Fly app:     ${app}`);
console.log(`  Region:      ${region}`);
console.log("  HTTP port:   8080");
console.log("  Health path: /healthz");
console.log("  Config:      fly.toml");
console.log("  Dockerfile:  Dockerfile");
console.log("  Build:       remote (Fly builder)");
console.log("  Runtime configuration: PORT, BIND_ADDRESS, NOTES123_OWNER_TOKEN (required Fly secret), CLOUDFLARE_ACCOUNT_ID, CLOUDFLARE_AI_GATEWAY_NAME, CLOUDFLARE_WEBSOCKET_URL");
console.log("  Secrets are not read or printed by this script.");

if (dryRun) {
  console.log("\nDry run: no Fly command was executed and no remote resources were changed.");
  console.log(`Planned command: ${command.join(" ")}`);
  process.exit(0);
}

if (!Bun.which("fly")) {
  throw new Error("Fly CLI was not found. Install and authenticate it before deploying.");
}
if (!Bun.file(dockerfilePath).size || !Bun.file(flyConfigPath).size) {
  throw new Error("The Dockerfile and Fly configuration must both exist and be non-empty.");
}

console.log("\nStarting Fly deployment...");
const child = Bun.spawn(command, {
  cwd: repositoryRoot,
  stdin: "inherit",
  stdout: "inherit",
  stderr: "inherit",
});
const exitCode = await child.exited;
if (exitCode !== 0) {
  throw new Error(`fly deploy failed with exit code ${exitCode}`);
}
console.log("\nFly deployment command completed. Verify the deployed health endpoint before treating the release as live.");
