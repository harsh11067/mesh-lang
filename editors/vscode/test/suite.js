// Runs inside Visual Studio Code. Everything goes through the editor's own commands, the way a
// person's clicks and keys would.
const vscode = require("vscode");
const assert = require("node:assert");
const { join } = require("node:path");

const until = async (what, f, ms = 30000) => {
  for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 100))) {
    const v = await f();
    if (v) return v;
  }
  throw new Error(`waited too long for ${what}`);
};

exports.run = async () => {
  console.log(`Visual Studio Code ${vscode.version}`);
  const step = async (name, f) => { await f(); console.log(`ok     ${name}`); };
  const uri = vscode.Uri.file(join(vscode.workspace.workspaceFolders[0].uri.fsPath, "room.mesh"));
  const doc = await vscode.workspace.openTextDocument(uri), editor = await vscode.window.showTextDocument(doc);
  const find = (s) => doc.positionAt(doc.getText().indexOf(s));
  const lenses = () => vscode.commands.executeCommand("vscode.executeCodeLensProvider", uri, 50);
  const ask = (l) => /^Ask/.test(l.command?.title ?? "");

  await step("a .mesh file is recognised", () => assert.equal(doc.languageId, "mesh"));
  await step("the extension starts", () => until("the extension", () => vscode.extensions.getExtension("harsh11067.mesh-lang")?.isActive));
  await step("every question has an Ask button", async () => {
    const l = await until("the buttons", async () => { const l = await lenses(); return l?.some(ask) && l; });
    assert.equal(l.filter(ask).length, (doc.getText().match(/^(why|find)\b/gm) ?? []).length);
  });
  await step("hovering explains a name", async () => {
    const h = await vscode.commands.executeCommand("vscode.executeHoverProvider", uri, find("leak   ["));
    assert.match(h.flatMap((x) => x.contents).map((c) => c.value ?? c).join(" "), /leak/);
  });
  await step("completion offers the parameters", async () => {
    const c = await vscode.commands.executeCommand("vscode.executeCompletionItemProvider", uri, find("window * (warm"));
    assert.ok(c.items.some((i) => (i.label.label ?? i.label) === "window"));
  });
  await step("a definition is found", async () => {
    const d = await vscode.commands.executeCommand("vscode.executeDefinitionProvider", uri, find("glass\n      - leak"));
    assert.equal((d[0].range ?? d[0].targetRange).start.line, find("let glass").line);
  });
  await step("Ask answers, with a verdict", async () => {
    const l = (await lenses()).filter(ask)[0];
    const text = await vscode.commands.executeCommand(l.command.command, ...l.command.arguments);
    assert.match(text, /Desk at the end is 9\.447 degC/);
    assert.match(text, /I tried to break this answer/);
  });
  await step("a mistake is underlined where it is", async () => {
    const at = find("leak * (warm");
    await editor.edit((e) => e.replace(new vscode.Range(at, at.translate(0, 4)), "leek"));
    const d = await until("the mistake", () => { const d = vscode.languages.getDiagnostics(uri); return d.length && d; });
    assert.equal(d[0].range.start.line, at.line);
    assert.match(d[0].message, /leek/);
  });
  await step("and the mark goes away once it is fixed", async () => {
    await vscode.commands.executeCommand("undo");
    await until("a clean file", () => !vscode.languages.getDiagnostics(uri).length);
  });
  await step("renaming changes every use", async () => {
    const edit = await vscode.commands.executeCommand("vscode.executeDocumentRenameProvider", uri, find("glass"), "pane");
    await vscode.workspace.applyEdit(edit);
    assert.ok(!/\bglass\b/.test(doc.getText()));
    await vscode.commands.executeCommand("undo");
  });
};
