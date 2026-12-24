const { spawn } = require("child_process");
const vscode = require("vscode");

let clientProc = null;

function activate(context) {
  clientProc = spawn("xiao", ["lsp"], { stdio: ["pipe", "pipe", "pipe"] });
  context.subscriptions.push({
    dispose: () => {
      if (clientProc) clientProc.kill();
    },
  });
  vscode.window.setStatusBarMessage("Xiaolang LSP active", 3000);
}

function deactivate() {
  if (clientProc) {
    clientProc.kill();
    clientProc = null;
  }
}

module.exports = { activate, deactivate };
