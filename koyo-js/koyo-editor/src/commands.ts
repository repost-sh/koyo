import * as vscode from "vscode";

import type { Command } from "./protocol";

/**
 * Does what Koyo asks: opens a file in an editor that stays, the cursor where Koyo says and
 * the keyboard in it, as any editor type the file has; or shows what changed in VS Code's own
 * Source Control view, which takes the keyboard.
 */
export async function perform(command: Command): Promise<void> {
  switch (command.kind) {
    case "open": {
      const options: vscode.TextDocumentShowOptions = { preview: false, preserveFocus: false };
      if (command.line !== null) {
        const at = new vscode.Position(command.line - 1, (command.column ?? 1) - 1);
        options.selection = new vscode.Range(at, at);
      }
      await vscode.commands.executeCommand("vscode.open", vscode.Uri.file(command.path), options);
      break;
    }
    case "changes":
      await vscode.commands.executeCommand("workbench.view.scm");
      break;
  }
}
