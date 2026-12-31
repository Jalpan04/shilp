const { spawn } = require("child_process");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");

let proc = null;
let diagCollection = null;
let shilpTerminal = null;
let pending = new Map();
let nextId = 1;
let buf = Buffer.alloc(0);

function resolveShilpBin() {
  const cfg = vscode.workspace.getConfiguration("shilp");
  const configured = cfg.get("lsp.path", "shilp");
  if (configured && configured !== "shilp" && fs.existsSync(configured)) {
    return configured;
  }
  const folders = vscode.workspace.workspaceFolders || [];
  for (const f of folders) {
    const candidates = [
      path.join(f.uri.fsPath, "target", "debug", "shilp.exe"),
      path.join(f.uri.fsPath, "target", "release", "shilp.exe"),
      path.join(f.uri.fsPath, "Project 3", "shilp", "target", "debug", "shilp.exe"),
      path.join(f.uri.fsPath, "Project 3", "shilp", "target", "release", "shilp.exe"),
      path.join(f.uri.fsPath, "target", "debug", "shilp"),
      path.join(f.uri.fsPath, "target", "release", "shilp")
    ];
    for (const c of candidates) {
      if (fs.existsSync(c)) return c;
    }
  }
  return configured || "shilp";
}

function getShilpTerminal() {
  if (shilpTerminal && shilpTerminal.exitStatus === undefined) {
    return shilpTerminal;
  }
  shilpTerminal = vscode.window.createTerminal("Shilp");
  return shilpTerminal;
}

function formatCmd(bin, subcmd, filePath) {
  const isWin = process.platform === "win32";
  const shell = (vscode.env.shell || "").toLowerCase();
  const isPs = isWin && (shell.includes("powershell") || shell.includes("pwsh") || shell === "");
  if (isPs) {
    return `& "${bin}" ${subcmd} "${filePath}"`;
  }
  return `"${bin}" ${subcmd} "${filePath}"`;
}

async function runShilpSubcmd(subcmd, uri) {
  const targetUri = uri || (vscode.window.activeTextEditor && vscode.window.activeTextEditor.document.uri);
  if (!targetUri) {
    vscode.window.showErrorMessage("Open a .slp file first.");
    return;
  }
  const doc = await vscode.workspace.openTextDocument(targetUri);
  if (doc.isDirty) await doc.save();
  const bin = resolveShilpBin();
  const term = getShilpTerminal();
  term.show(true);
  if (subcmd === "build") {
    const dir = path.dirname(targetUri.fsPath);
    const projectDir = path.basename(dir).toLowerCase() === "examples" ? path.dirname(dir) : dir;
    const isWin = process.platform === "win32";
    const shell = (vscode.env.shell || "").toLowerCase();
    const isPs = isWin && (shell.includes("powershell") || shell.includes("pwsh") || shell === "");
    term.sendText(isPs ? `Set-Location "${projectDir}"` : `cd "${projectDir}"`);
  }
  term.sendText(formatCmd(bin, subcmd, targetUri.fsPath));
}

function send(msg) {
  if (!proc || !proc.stdin.writable) return;
  const body = Buffer.from(JSON.stringify(msg), "utf8");
  const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii");
  proc.stdin.write(Buffer.concat([header, body]));
}

function handleData(chunk) {
  buf = Buffer.concat([buf, chunk]);
  while (true) {
    const sep = buf.indexOf("\r\n\r\n");
    if (sep === -1) return;
    const header = buf.slice(0, sep).toString("ascii");
    const m = /content-length:\s*(\d+)/i.exec(header);
    if (!m) { buf = buf.slice(sep + 4); continue; }
    const len = parseInt(m[1], 10);
    if (buf.length < sep + 4 + len) return;
    const body = buf.slice(sep + 4, sep + 4 + len).toString("utf8");
    buf = buf.slice(sep + 4 + len);
    let msg;
    try { msg = JSON.parse(body); } catch { continue; }
    if (msg.id && pending.has(msg.id)) {
      const resolve = pending.get(msg.id);
      pending.delete(msg.id);
      resolve(msg.result);
    } else if (msg.method === "textDocument/publishDiagnostics" && msg.params) {
      const uri = vscode.Uri.parse(msg.params.uri);
      const diags = (msg.params.diagnostics || []).map((d) => {
        const range = new vscode.Range(
          d.range.start.line, d.range.start.character,
          d.range.end.line, d.range.end.character
        );
        return new vscode.Diagnostic(range, d.message, vscode.DiagnosticSeverity.Error);
      });
      diagCollection.set(uri, diags);
    }
  }
}

function request(method, params) {
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    send({ jsonrpc: "2.0", id, method, params });
  });
}

function activate(context) {
  diagCollection = vscode.languages.createDiagnosticCollection("shilp");
  context.subscriptions.push(diagCollection);

  context.subscriptions.push(
    vscode.commands.registerCommand("shilp.runFile", (uri) => runShilpSubcmd("run", uri)),
    vscode.commands.registerCommand("shilp.buildFile", (uri) => runShilpSubcmd("build", uri))
  );

  try {
    const bin = resolveShilpBin();
    proc = spawn(bin, ["lsp"], { stdio: ["pipe", "pipe", "ignore"] });
    proc.stdout.on("data", handleData);
    proc.on("error", () => { proc = null; });
    send({ jsonrpc: "2.0", id: nextId++, method: "initialize", params: { capabilities: {} } });
  } catch {
    proc = null;
  }

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.languageId === "shilp") {
        send({
          jsonrpc: "2.0",
          method: "textDocument/didOpen",
          params: { textDocument: { uri: doc.uri.toString(), languageId: "shilp", version: doc.version, text: doc.getText() } }
        });
      }
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (ev.document.languageId === "shilp") {
        send({
          jsonrpc: "2.0",
          method: "textDocument/didChange",
          params: { textDocument: { uri: ev.document.uri.toString(), version: ev.document.version }, contentChanges: [{ text: ev.document.getText() }] }
        });
      }
    }),
    vscode.languages.registerHoverProvider("shilp", {
      async provideHover(doc, pos) {
        const res = await request("textDocument/hover", {
          textDocument: { uri: doc.uri.toString() },
          position: { line: pos.line, character: pos.character }
        });
        if (res && res.contents && res.contents.value) {
          return new vscode.Hover(new vscode.MarkdownString(res.contents.value));
        }
        return null;
      }
    })
  );
}

function deactivate() {
  if (proc) {
    try { send({ jsonrpc: "2.0", id: nextId++, method: "shutdown", params: null }); } catch {}
    proc.kill();
    proc = null;
  }
}

module.exports = { activate, deactivate };
