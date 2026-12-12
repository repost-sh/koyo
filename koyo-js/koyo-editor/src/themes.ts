import palette from "./palette.json";

/**
 * One appearance of Koyo's palette, as `palette.json` holds it: the colours of
 * koyo-rs/koyo/src/theme.rs, each `#rrggbbaa`.
 */
export type Palette = typeof palette.dark;
export type Appearance = "dark" | "light";

/** Both appearances, which the type holds to the same colours. */
export const PALETTES: Readonly<Record<Appearance, Palette>> = palette;

/** A colour's channels, each 0 to 255. */
interface Rgba {
  readonly r: number;
  readonly g: number;
  readonly b: number;
  readonly a: number;
}

/** A rule of a theme's `tokenColors`: the colour code in these TextMate scopes is drawn in. */
interface TokenRule {
  readonly scope: readonly string[];
  readonly settings: { readonly foreground: string };
}

/** A colour theme file, as VS Code reads one. */
export interface ThemeFile {
  readonly name: string;
  readonly type: Appearance;
  readonly semanticHighlighting: boolean;
  readonly colors: Readonly<Record<string, string>>;
  readonly tokenColors: readonly TokenRule[];
}

const HEX = /^#[\da-f]{8}$/;

function rgba(colour: string): Rgba {
  if (!HEX.test(colour)) {
    throw new TypeError(`${colour} is no #rrggbbaa colour`);
  }
  const channel = (at: number): number => Number.parseInt(colour.slice(at, at + 2), 16);
  return { r: channel(1), g: channel(3), b: channel(5), a: channel(7) };
}

function hex({ r, g, b, a }: Rgba): string {
  const channels = a === 255 ? [r, g, b] : [r, g, b, a];
  return `#${channels.map((channel) => channel.toString(16).padStart(2, "0")).join("")}`;
}

/** `top` laid over the opaque `base`, as one opaque colour. */
function over(top: Rgba, base: Rgba): Rgba {
  const alpha = top.a / 255;
  const mix = (front: number, back: number): number =>
    Math.round(front * alpha + back * (1 - alpha));
  return { r: mix(top.r, base.r), g: mix(top.g, base.g), b: mix(top.b, base.b), a: 255 };
}

/**
 * The card made opaque, as Koyo's floating cards fill (`Palette::floating`): the editor's
 * background, and what Koyo's translucent colours are laid over.
 */
function cardMadeOpaque(p: Palette): Rgba {
  return { ...rgba(p.card), a: 255 };
}

/** `colour` at `share` of its own opacity, for what VS Code lays over text and lines. */
function thinned(colour: Rgba, share: number): Rgba {
  return { ...colour, a: Math.round(colour.a * share) };
}

/**
 * Koyo's code colours by the TextMate scopes its own highlighter gives each
 * (koyo-rs/koyo/src/chat/output/highlight.rs), so code reads the same in both.
 */
function tokenColors(code: Palette["code"], solid: (hex: string) => string): TokenRule[] {
  const rule = (colour: string, ...scope: string[]): TokenRule =>
    ({ scope, settings: { foreground: solid(colour) } });
  return [
    rule(code.comment, "comment"),
    rule(code.string, "string", "constant.character.escape"),
    rule(code.number, "constant"),
    rule(code.keyword, "keyword", "keyword.operator", "storage.type", "storage.modifier"),
    rule(code.function, "entity.name.function", "support.function"),
    rule(code.kind, "entity.name.type", "entity.name.class", "support.type"),
    rule(code.tag, "entity.name.tag"),
    rule(code.attribute, "entity.other.attribute-name"),
  ];
}

/**
 * VS Code's colours, from Koyo's palette as the editor sits in Koyo's card: the card made
 * opaque is the background of every part, what Koyo lays thin over it is laid over that, and
 * what floats over the parts is raised from it, as Koyo's floating cards are.
 */
function workbenchColors(p: Palette): Record<string, string> {
  const base = cardMadeOpaque(p);
  const solid = (colour: string): string => hex(over(rgba(colour), base));
  const thin = (colour: string, share: number): string => hex(thinned(rgba(colour), share));
  const raised = over(rgba(p.raised), base);
  const widget = hex(raised);
  const onWidget = (colour: string): string => hex(over(rgba(colour), raised));
  const background = hex(base);
  const text = solid(p.text);
  const muted = solid(p.muted);
  const line = solid(p.hairline);
  const accent = solid(p.accent);
  const danger = solid(p.danger);
  const added = solid(p.added);
  const removed = solid(p.removed);
  const modified = solid(p.modified);
  const working = solid(p.working);
  const onText = solid(p.on_text);
  const selection = thin(p.accent, 0.3);
  return {
    "foreground": text,
    "descriptionForeground": muted,
    "disabledForeground": muted,
    "errorForeground": danger,
    "icon.foreground": text,
    "focusBorder": accent,
    "selection.background": selection,
    "widget.shadow": p.sunken,
    "widget.border": line,
    "sash.hoverBorder": accent,
    "textLink.foreground": accent,
    "textLink.activeForeground": accent,
    "textPreformat.foreground": text,
    "textCodeBlock.background": p.faint_wash,
    "textBlockQuote.background": p.faint_wash,
    "textBlockQuote.border": solid(p.wash_line),
    "textSeparator.foreground": line,
    "progressBar.background": accent,

    "titleBar.activeBackground": background,
    "titleBar.inactiveBackground": background,
    "titleBar.activeForeground": text,
    "titleBar.inactiveForeground": muted,
    "titleBar.border": line,
    "activityBar.background": background,
    "activityBar.foreground": text,
    "activityBar.inactiveForeground": muted,
    "activityBar.activeBorder": text,
    "activityBar.border": line,
    "activityBarBadge.background": text,
    "activityBarBadge.foreground": onText,
    "badge.background": solid(p.selected),
    "badge.foreground": text,
    "sideBar.background": background,
    "sideBar.foreground": text,
    "sideBar.border": line,
    "sideBarTitle.foreground": muted,
    "sideBarSectionHeader.background": background,
    "sideBarSectionHeader.foreground": muted,
    "sideBarSectionHeader.border": line,
    "panel.background": background,
    "panel.border": line,
    "panelTitle.activeForeground": text,
    "panelTitle.inactiveForeground": muted,
    "panelTitle.activeBorder": text,
    "statusBar.background": background,
    "statusBar.foreground": muted,
    "statusBar.border": line,
    "statusBar.noFolderBackground": background,
    "statusBar.debuggingBackground": background,
    "statusBar.debuggingForeground": working,
    "statusBarItem.hoverBackground": solid(p.hover),
    "statusBarItem.remoteBackground": background,
    "statusBarItem.remoteForeground": muted,

    "list.hoverBackground": solid(p.hover),
    "list.activeSelectionBackground": solid(p.selected),
    "list.activeSelectionForeground": text,
    "list.inactiveSelectionBackground": solid(p.selected),
    "list.inactiveSelectionForeground": text,
    "list.focusBackground": solid(p.selected),
    "list.focusOutline": accent,
    "list.highlightForeground": accent,
    "list.errorForeground": danger,
    "list.warningForeground": working,
    "tree.indentGuidesStroke": solid(p.wash_line),

    "editorGroupHeader.tabsBackground": background,
    "editorGroupHeader.tabsBorder": line,
    "editorGroupHeader.noTabsBackground": background,
    "editorGroup.border": line,
    "editorGroup.emptyBackground": background,
    "editorGroup.dropBackground": thin(p.accent, 0.15),
    "tab.activeBackground": solid(p.selected),
    "tab.inactiveBackground": background,
    "tab.hoverBackground": solid(p.hover),
    "tab.activeForeground": text,
    "tab.inactiveForeground": muted,
    "tab.unfocusedActiveBackground": solid(p.selected),
    "tab.unfocusedActiveForeground": text,
    "tab.unfocusedInactiveForeground": muted,
    "tab.border": line,
    "tab.lastPinnedBorder": line,
    "tab.dragAndDropBorder": accent,
    "breadcrumb.background": background,
    "breadcrumb.foreground": muted,
    "breadcrumb.focusForeground": text,
    "breadcrumb.activeSelectionForeground": text,
    "breadcrumbPicker.background": widget,

    "editor.background": background,
    "editor.foreground": text,
    "editorLineNumber.foreground": muted,
    "editorLineNumber.activeForeground": text,
    "editorCursor.foreground": text,
    "editor.lineHighlightBackground": solid(p.faint_wash),
    "editor.lineHighlightBorder": "#00000000",
    "editor.selectionBackground": selection,
    "editor.inactiveSelectionBackground": thin(p.accent, 0.15),
    "editor.selectionHighlightBackground": thin(p.accent, 0.15),
    "editor.wordHighlightBackground": p.wash,
    "editor.wordHighlightStrongBackground": p.wash,
    "editor.findMatchBackground": thin(p.working, 0.4),
    "editor.findMatchHighlightBackground": thin(p.working, 0.2),
    "editor.findRangeHighlightBackground": p.faint_wash,
    "editor.hoverHighlightBackground": p.wash,
    "editorWhitespace.foreground": solid(p.wash_line),
    "editorIndentGuide.background1": line,
    "editorIndentGuide.activeBackground1": solid(p.focus_line),
    "editorRuler.foreground": line,
    "editorBracketMatch.background": p.wash,
    "editorBracketMatch.border": solid(p.wash_line),
    "editorLink.activeForeground": accent,
    "editorError.foreground": danger,
    "editorWarning.foreground": working,
    "editorInfo.foreground": accent,
    "editorGutter.background": background,
    "editorGutter.addedBackground": added,
    "editorGutter.modifiedBackground": modified,
    "editorGutter.deletedBackground": removed,
    "editorOverviewRuler.border": line,
    "editorOverviewRuler.addedForeground": thin(p.added, 0.6),
    "editorOverviewRuler.modifiedForeground": thin(p.modified, 0.6),
    "editorOverviewRuler.deletedForeground": thin(p.removed, 0.6),
    "editorOverviewRuler.errorForeground": danger,
    "editorOverviewRuler.warningForeground": working,
    "editorStickyScroll.background": background,
    "editorStickyScrollHover.background": solid(p.hover),
    "editorWidget.background": widget,
    "editorWidget.foreground": text,
    "editorWidget.border": line,
    "editorSuggestWidget.background": widget,
    "editorSuggestWidget.border": line,
    "editorSuggestWidget.foreground": text,
    "editorSuggestWidget.selectedBackground": onWidget(p.selected),
    "editorSuggestWidget.highlightForeground": accent,
    "editorHoverWidget.background": widget,
    "editorHoverWidget.border": line,
    "peekView.border": solid(p.focus_line),
    "peekViewTitle.background": widget,
    "peekViewResult.background": widget,
    "peekViewEditor.background": background,

    "diffEditor.insertedTextBackground": thin(p.added, 0.2),
    "diffEditor.removedTextBackground": thin(p.removed, 0.2),
    "diffEditor.insertedLineBackground": thin(p.added, 0.1),
    "diffEditor.removedLineBackground": thin(p.removed, 0.1),
    "diffEditor.diagonalFill": line,
    "diffEditor.border": line,
    "multiDiffEditor.background": background,
    "multiDiffEditor.headerBackground": background,
    "multiDiffEditor.border": line,
    "gitDecoration.addedResourceForeground": added,
    "gitDecoration.untrackedResourceForeground": added,
    "gitDecoration.modifiedResourceForeground": modified,
    "gitDecoration.renamedResourceForeground": modified,
    "gitDecoration.stageModifiedResourceForeground": modified,
    "gitDecoration.deletedResourceForeground": removed,
    "gitDecoration.stageDeletedResourceForeground": removed,
    "gitDecoration.conflictingResourceForeground": danger,
    "gitDecoration.ignoredResourceForeground": muted,
    "gitDecoration.submoduleResourceForeground": muted,

    "input.background": solid(p.sunken),
    "input.foreground": text,
    "input.border": line,
    "input.placeholderForeground": muted,
    "inputOption.activeBorder": accent,
    "inputOption.activeBackground": thin(p.accent, 0.2),
    "inputValidation.errorBorder": danger,
    "inputValidation.errorBackground": widget,
    "checkbox.background": solid(p.sunken),
    "checkbox.border": line,
    "dropdown.background": widget,
    "dropdown.listBackground": widget,
    "dropdown.foreground": text,
    "dropdown.border": line,
    "button.background": text,
    "button.foreground": onText,
    "button.hoverBackground": hex(over(thinned(rgba(p.text), 0.8), base)),
    "button.secondaryBackground": solid(p.selected),
    "button.secondaryForeground": text,
    "button.secondaryHoverBackground": solid(p.wash),
    "extensionButton.prominentBackground": text,
    "extensionButton.prominentForeground": onText,
    "scrollbar.shadow": "#00000000",
    "scrollbarSlider.background": p.wash,
    "scrollbarSlider.hoverBackground": p.selected,
    "scrollbarSlider.activeBackground": p.focus_line,

    "quickInput.background": widget,
    "quickInput.foreground": text,
    "quickInputList.focusBackground": onWidget(p.selected),
    "pickerGroup.foreground": muted,
    "pickerGroup.border": line,
    "menu.background": widget,
    "menu.foreground": text,
    "menu.selectionBackground": onWidget(p.selected),
    "menu.selectionForeground": text,
    "menu.separatorBackground": line,
    "menu.border": line,
    "notifications.background": widget,
    "notifications.foreground": text,
    "notifications.border": line,
    "notificationCenterHeader.background": widget,
    "notificationToast.border": line,
    "notificationsErrorIcon.foreground": danger,
    "notificationsWarningIcon.foreground": working,
    "notificationsInfoIcon.foreground": accent,
    "settings.headerForeground": text,
    "settings.modifiedItemIndicator": accent,

    "terminal.background": background,
    "terminal.foreground": text,
    "terminalCursor.foreground": text,
    "terminal.selectionBackground": selection,
  };
}

/** Each theme's name, which the extension's manifest gives it too. */
const NAMES: Readonly<Record<Appearance, string>> = { dark: "Koyo Dark", light: "Koyo Light" };

/** The colour theme of Koyo's `appearance`. */
export function colorTheme(appearance: Appearance): ThemeFile {
  const p = PALETTES[appearance];
  const base = cardMadeOpaque(p);
  return {
    name: NAMES[appearance],
    type: appearance,
    semanticHighlighting: true,
    colors: workbenchColors(p),
    tokenColors: tokenColors(p.code, (colour) => hex(over(rgba(colour), base))),
  };
}
