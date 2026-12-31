// Connects Visual Studio Code to `mesh lsp`, which does all the work.
const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");

let client;

function activate(context) {
  const command = vscode.workspace.getConfiguration("mesh").get("path", "mesh");
  const answers = vscode.window.createOutputChannel("MESH answers");
  context.subscriptions.push(answers);
  client = new LanguageClient("mesh", "MESH", { command, args: ["lsp"] }, { documentSelector: [{ language: "mesh" }] });
  client.start().catch(() => {
    vscode.window.showErrorMessage(`I couldn't start "${command}". Install it with "cargo install --path crates/mesh-cli", or set mesh.path.`);
  });

  // The "Ask" buttons above questions.
  context.subscriptions.push(
    vscode.commands.registerCommand("mesh.ask", async (...args) => {
      const text = await vscode.window.withProgress({ location: vscode.ProgressLocation.Window, title: "MESH is working it out" }, () =>
        client.sendRequest("workspace/executeCommand", { command: "mesh.answer", arguments: args }));
      answers.appendLine(typeof text === "string" ? text : JSON.stringify(text, null, 2));
      answers.appendLine("");
      answers.show(true);
      return text;
    }),
    vscode.commands.registerCommand("mesh.run", async () => {
      const doc = vscode.window.activeTextEditor?.document;
      if (!doc) return;
      await doc.save();
      const task = new vscode.Task({ type: "mesh" }, vscode.TaskScope.Workspace, "run", "mesh", new vscode.ProcessExecution(command, ["run", doc.fileName]));
      vscode.tasks.executeTask(task);
    }));
}

exports.activate = activate;
exports.deactivate = () => client?.stop();
