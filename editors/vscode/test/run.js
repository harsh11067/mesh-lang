// Starts a real, separate Visual Studio Code with this extension in it and runs suite.js there.
// Usage: MESH=/path/to/mesh npm test
const { runTests } = require("@vscode/test-electron");
const { mkdtempSync, copyFileSync, mkdirSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");

const here = resolve(__dirname, ".."), folder = mkdtempSync(join(tmpdir(), "mesh-vscode-"));
copyFileSync(resolve(here, "../../examples/room.mesh"), join(folder, "room.mesh"));
mkdirSync(join(folder, ".vscode"));
writeFileSync(join(folder, ".vscode/settings.json"), JSON.stringify({ "mesh.path": resolve(process.env.MESH ?? "mesh") }));
runTests({
  version: process.env.VSCODE_VERSION ?? "stable",
  extensionDevelopmentPath: here,
  extensionTestsPath: join(__dirname, "suite.js"),
  launchArgs: [folder, "--disable-extensions", "--disable-workspace-trust", "--user-data-dir", join(folder, "user"), "--disable-gpu"],
}).catch((e) => { console.error(String(e)); process.exit(1); });
