// Darl for VS Code: starts `darl lsp` for Darl files, and for the JSON,
// TOML, and YAML files the `darl.schemas` setting assigns a schema. The
// server leaves other files alone, so one client serves them all.

"use strict";

const vscode = require("vscode");
const { LanguageClient, TransportKind } = require("vscode-languageclient/node");

/** The settings section the server reads, as `darl.schemas`. */
const SECTION = "darl";
const SERVER_ARGS = ["lsp"];
/** Each language the client sends to the server, for files on disk. */
const LANGUAGES = ["darl", "json", "toml", "yaml"];

/** @type {LanguageClient | undefined} */
let client;

/** Starts the server; VS Code calls this on the first file it serves. */
async function activate(context) {
  const settings = vscode.workspace.getConfiguration(SECTION);
  const command = settings.get("path");
  client = new LanguageClient(
    SECTION,
    "Darl",
    { command, args: SERVER_ARGS, transport: TransportKind.stdio },
    {
      documentSelector: LANGUAGES.map((language) => ({ scheme: "file", language })),
      initializationOptions: { schemas: settings.get("schemas") },
      synchronize: { configurationSection: SECTION },
    },
  );
  context.subscriptions.push(client);
  try {
    await client.start();
  } catch (error) {
    const message = `Darl: cannot start \`${command} lsp\`; install it with \`cargo install darl\` or set darl.path. ${error}`;
    vscode.window.showErrorMessage(message);
  }
}

/** Stops the server when VS Code unloads the extension. */
function deactivate() {
  return client?.stop();
}

module.exports = { activate, deactivate };
