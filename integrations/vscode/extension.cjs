const vs = require("vscode"),
  path = require("node:path");
const source_id = "vscode:" + process.pid;
const post = (body) =>
  fetch("http://127.0.0.1:47621/v1/events/editor", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(900),
  }).catch(() => {});
const stop = () => post({ source_id, stop: true });
exports.activate = (ctx) => {
  const update = () => {
    const editor = vs.window.activeTextEditor;
    if (
      !editor ||
      !vs.window.state.focused ||
      editor.document.uri.scheme !== "file"
    )
      return stop();
    const uri = editor.document.uri;
    const folder = vs.workspace.getWorkspaceFolder(uri);
    const git = vs.extensions
      .getExtension("vscode.git")
      ?.exports?.getAPI?.(1)
      ?.getRepository(uri);
    const pos = editor.selection.active;
    return post({
      source_id,
      category: "editor",
      provider: "vscode",
      app: vs.env.appName,
      project: folder?.name,
      branch: git?.state.HEAD?.name,
      filename: vs.workspace.getConfiguration("aioRpc").get("shareFilename")
        ? path.basename(uri.fsPath)
        : undefined,
      language: editor.document.languageId,
      line: pos.line + 1,
      column: pos.character + 1,
      diagnostics: vs.languages.getDiagnostics(uri).length,
    });
  };
  const timer = setInterval(update, 15000);
  ctx.subscriptions.push(
    vs.window.onDidChangeActiveTextEditor(update),
    vs.window.onDidChangeWindowState(update),
    { dispose: () => clearInterval(timer) },
  );
  update();
};
exports.deactivate = stop;
