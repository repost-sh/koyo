import * as vscode from "vscode";

/** What the profile keeps once its Explorer has been set as it comes. */
const SET = "koyo.explorer.set";

/** The views the Explorer comes without. */
const WITHOUT = ["outline", "timeline"];

/**
 * Sets the Explorer as it comes in Koyo, once for a profile: without Outline and Timeline. VS
 * Code keeps whether a view shows with the profile, not in a setting, so the two are hidden
 * with the workbench's own Hide, which acts on a view while the Explorer shows. From then on
 * they're the person's, to bring back from the Explorer's menu.
 */
export async function setExplorer(profile: vscode.Memento): Promise<void> {
  if (profile.get<boolean>(SET) === true) {
    return;
  }
  await vscode.commands.executeCommand("workbench.view.explorer");
  for (const view of WITHOUT) {
    await vscode.commands.executeCommand(`${view}.removeView`);
  }
  await profile.update(SET, true);
}
