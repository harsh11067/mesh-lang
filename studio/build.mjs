// Builds the Studio into dist/. Usage: node build.mjs [--serve]
import { build, context } from "esbuild";
import { copyFileSync, existsSync, mkdirSync } from "node:fs";

const root = new URL("..", import.meta.url).pathname, target = process.env.CARGO_TARGET_DIR ?? root + "target";
const wasm = process.env.MESH_WASM ?? target + "/wasm32-unknown-unknown/web/mesh_web.wasm";
if (!existsSync(wasm)) {
  console.error(`No compiler at ${wasm}. Build it first:\n  cargo build --profile web -p mesh-web --target wasm32-unknown-unknown`);
  process.exit(1);
}
mkdirSync("dist", { recursive: true });
copyFileSync(wasm, "dist/mesh.wasm");
for (const f of ["index.html", "icon.svg", "card.png"]) if (existsSync("src/" + f)) copyFileSync("src/" + f, "dist/" + f);
const options = {
  entryPoints: [{ in: "src/app.ts", out: "app" }, { in: "src/worker.ts", out: "worker" }, { in: "src/style.css", out: "app" }],
  entryNames: "[name]", outdir: "dist", bundle: true, format: "esm", target: "es2022", minify: true, sourcemap: true,
  loader: { ".mesh": "text", ".woff2": "file", ".woff": "empty" }, assetNames: "fonts/[name]", logLevel: "info",
};
if (process.argv.includes("--serve")) {
  const c = await context(options);
  await c.watch();
  const s = await c.serve({ servedir: "dist", port: 5173 });
  console.log(`http://localhost:${s.port}`);
} else await build(options);
