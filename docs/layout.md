---
title: "Layout"
---

Koyo has one layout: a sidebar of projects and their branches, a top rail across the window, and the panes between them. Each person arranges it in Settings → Appearance → Layout, or by right-clicking the piece to change. Spaces group projects, and switching spaces is the one animated move between them.

## Settings

Settings → Appearance → Layout:

| Setting | Choices | Default | `settings.json` key |
|---|---|---|---|
| Tabs | Top rail / Sidebar | Top rail | `tabs` |
| Address bar | In the page / In the sidebar | In the sidebar | `address_bar` |
| Unpinned pages | Per space / Shared | Shared | `loose_pages` |

```json
{
  "tabs": "TopRail",
  "address_bar": "Sidebar",
  "loose_pages": "Shared",
  "pinned_zone_dismissed": false
}
```

The Theme, Chat backdrop and Fonts sections are unchanged.

Koyo writes every setting into `settings.json` on save, defaults included. A new default therefore reaches only a file without that key: an existing install keeps the `loose_pages` value it already stored.

### Tabs

**Tabs** moves every tab together: the pinned pages, the unpinned pages, the Settings tab and the selected branch's tabs. Pinned and unpinned pages are never split between the rail and the sidebar, since they form one ordered list.

| Tabs | Pinned pages | Unpinned pages | Branch tabs |
|---|---|---|---|
| Top rail | Icon buttons in a pill, after back and forward | Tabs after the pill, then their **+** | After a hairline, then their **+** |
| Sidebar | Tiles above Projects | Rows under the tiles, then their **+** | Rows under each branch's row |

### Address bar

**Address bar** is chosen independently of **Tabs**.

- **In the sidebar**: a rounded field at the top of the sidebar, under its top row when it has one, drawn as a search field: a magnifier at its head, ⌘L at its end. Pages have no toolbar. ⌘L, or a click on the field, opens the launcher on the page shown. With no tab open the field reads "Search or enter address", and ⌘L or a click opens a new page with its address ready to type in.
- **In the page**: each page keeps its own toolbar with its address, back, forward and reload.

Back, forward and reload go wherever the address goes, so they are never shown twice. With the address bar in the page they live only in the page's toolbar, and the window has none. With the address bar in the sidebar they sit together, reload right after forward, in the window's top row: packed into the top rail after the sidebar toggle when **Tabs** is on the top rail, on the right of the sidebar's top row when **Tabs** is on the sidebar.

| Tabs | Address bar | Top of the window | Address, ← → ⟳ |
|---|---|---|---|
| Top rail | Sidebar | Rail: traffic lights, sidebar toggle, ← → ⟳, pinned pill, unpinned tabs, +, hairline, branch tabs, + | Address bar first in the sidebar, under the rail |
| Top rail | Page | Rail: traffic lights, sidebar toggle, pinned pill, unpinned tabs, +, hairline, branch tabs, + | The page's toolbar |
| Sidebar | Sidebar | Sidebar top row: traffic lights and sidebar toggle on the left, ← → ⟳ on the right | Address bar under that row |
| Sidebar | Page | Sidebar top row: traffic lights and sidebar toggle | The page's toolbar |

### Changes and Files

The selected branch's two panel buttons are round buttons floating at the top right of the panes, under a chat's own controls, Changes over Files, and stay there whether the right panel is open or not: the one whose view the panel shows is lit. While the branch has changes, the Changes button shows a dot alone; its tooltip says how many lines they add and remove. No setting moves them.

They act on the selected branch: Changes opens its changed files, Files its file tree, and pressed while their view is shown they close the panel. They are never on a branch's row, in the sidebar nor on the top rail. Until 2026-12-04 a **Changes and Files** setting put them on the branch's row or at the top rail's end; the owner dropped both places. **[asked]**

## Coming into focus

A tab shown in another's place comes into focus: a chat, a terminal, a file, the changes, a split, the Settings tab. Its first frame is drawn blurred by `focus_blur_pt`, 8 pt unless changed (the standard deviation of the renderer's Gaussian), and the blur eases away over `focus_fade_ms`, 300 ms unless changed: fast at first, then settling (a cubic ease-out, `1 - (1 - t)³` of the way at `t` of the length). **[asked]**

- **When.** A tab switch, a tab opened and shown, the Settings tab opened over a tab or closed off it, another branch, project or space shown, a split whose first pane changes. What's shown is known as the tab switcher knows a tab, by its first pane (`docs/tab-switcher.md` 1). Not in the window's first frame, nor with the first tab a window shows after none, as it opens and its projects load; nor for a file taking over the preview tab, which stays the same tab.
- **Where.** Over all the tab is drawn in, right after the tab and before what floats over it, as the Changes and Files buttons do. The sidebar, the rails, the right panel and the islands below the tab (a symbol's places, the bottom panel) stay sharp. The blur is the renderer's, as a frosted card's (`theme/frosted.rs`): one buffer for the window, marked at each frame with how far it blurs then (`shell/into_focus.rs`). Frames are asked for only while it runs.
- **Pages.** A page is drawn by its engine in a view over the window's drawing, which the blur doesn't reach. A page coming back has its picture in its place under its view, blurred by `focus_blur_pt`, until a frame of it is on screen, and its view then fades in over the same length (`docs/native-pages.md` 5); a tab of pages alone asks for no frames. Native controls stay sharp as well: Settings' switches and sliders over a Settings page coming into focus.

Both are in `settings.json`. A debug build shows them in Settings → Appearance → Transitions, each a slider with its value beside it, for the owner to pick the defaults; a release build has neither slider. **[asked]**

| Row | Stops | Default | `settings.json` key |
|---|---|---|---|
| Coming into focus | 120, 180, 240, 300, 400, 500, 700, 1000 ms | 300 ms | `focus_fade_ms` |
| Blur | 4, 8, 12, 16, 20, 28, 40, 56 pt | 8 pt | `focus_blur_pt` |

```json
{
  "focus_fade_ms": 300,
  "focus_blur_pt": 8
}
```

A page coming back reads both: its picture is blurred by `focus_blur_pt`, and its view fades in over `focus_fade_ms` as the picture under it comes sharp over the same length (`docs/native-pages.md` 5).

## Right-click menus

Each piece of the window changes its own setting from a native menu. A choice applies at once, exactly as the Settings row does.

| Right-click on | Menu |
|---|---|
| Empty space in the sidebar | The space shown: Rename Space…, Delete Space, then Edit Theme…, Appearance ▸, Toggle Sidebar, Tabs ▸, Address bar ▸, Unpinned pages ▸, Settings… |
| Empty glass on the top rail | Edit Theme…, Appearance ▸, Toggle Sidebar, Tabs ▸, Address bar ▸, Unpinned pages ▸, Settings… |
| The address bar, in the sidebar or the page | Address bar in the Sidebar / in the Page (one checked), Settings… |
| Empty space in the tab area | Tabs on the Top rail / on the Sidebar, Unpinned pages: Shared / Per space, Settings… |
| A space's mark | That space: Rename Space…, Delete Space |
| A project's row | Move to Space ▸, then the project's existing items |

A tab's own menu (close, pin, copy to worktree) is unchanged. The placement items live on the empty area around the tabs, so a tab's menu stays short.

## Sidebar

From the top, with **Tabs** on the sidebar and **Address bar** in the sidebar:

```text
1. Traffic lights and sidebar toggle on the left; back, forward and reload on the right
2. Address bar
3. Pinned pages, as tiles
4. Unpinned pages, as rows, then +
5. Projects of the space shown, each with its branches, each branch with its tabs
6. Foot: Claude accounts, space marks, +
```

Rows 2, 3 and 4 leave the sidebar when their setting puts them elsewhere, and back, forward and reload leave row 1 with the address bar.

Rows 2 to 6 sit on the sidebar's card, a rounded island as the panes' are, the window's glass between it and them; row 1 is on the glass above it. Each project, its branches and their tabs sit on a pill of their own, as the pinned pages' tiles do: the tile shade, a faint edge, 4 points round what's in it, the project's name muted at its head; the pills stand 10 points apart. A folded project's pill holds its name alone, and a project dragged takes its pill with it. **[asked 2026-12-04]** Tabs' and pages' rows show their icons on small rounded squares. A project's row has no icon, and its branches' glyphs start where its name does, and a branch's tabs start there too: there is no indentation.

When the content is taller than the sidebar, rows 4 and 5 scroll together. The top row, the address bar, the pinned tiles and the foot stay fixed. The search box is removed, and project tiles are removed: projects are rows.

Every project and every branch collapses. A click on a project's row folds its branches away or brings them back. With **Tabs** on the sidebar, a branch's tabs are listed under its row, and a click on the branch's row folds them away or brings them back. A branch with no tabs has nothing to fold and is never folded, so a click on its row selects it, as it does with **Tabs** on the top rail, and a tab opened on it is listed. Each project's and each branch's state is kept for the next launch: a project's in the settings, a branch's with its tabs in the window's file. Projects and branches reorder by dragging their rows.

With **Tabs** on the sidebar, the pinned tiles and the unpinned rows sit above the projects.

## Top rail

From the left, with **Tabs** on the top rail:

```text
1. Traffic lights, sidebar toggle, then back, forward and reload when the address bar is in the sidebar
2. Pinned pages, in a pill (or the "Drag a page here to pin it" zone)
3. Unpinned pages, the Settings tab while open, then +
4. Hairline, the selected branch's tabs, then +
5. Empty glass that moves the window
```

Items 1 to 4 are packed together from the left.

## Spaces

A space holds a set of projects. The sidebar lists only the space shown, and every space uses the one theme.

### Switching

| Action | Result |
|---|---|
| Click a space's mark | Shows that space |
| Two-finger swipe over the sidebar | Drags the space sideways, with a rubber band past the first and last space |
| ⌥⇧← / ⌥⇧→ | Shows the space to the left / right |
| ⌘⌥⇧← / ⌘⌥⇧→ | The same, from anywhere, the chat's prompt included |

A space shows again at the project it showed last. A space with no project still has its unpinned pages and the pinned ones.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| ⌥⇧← / ⌥⇧→ | Previous / next space |
| ⌥← / ⌥→ | Previous / next project row, on into the space beside past the first or last |
| ⌥↑ / ⌥↓ | Previous / next tab, in the order the tabs are listed |
| ⌘⌥⇧← / ⌘⌥⇧→ | Previous / next space, from wherever the keyboard is |
| ⌘⌥← / ⌘⌥→ | Previous / next project, from wherever the keyboard is |

⌥ shortcuts work wherever the keyboard is not in text. In a terminal, a text field or a web page, ⌥← and ⌥→ keep their word-by-word meaning, so the ⌘⌥ forms exist. None of them wrap round: at either end the space gives a little and springs back. A space with no project is passed over by ⌥← and ⌥→. They do nothing while the Settings tab is shown.

⌥↑ and ⌥↓ follow **Tabs**: down the sidebar's rows, or left to right along the rail. A folded project's or a collapsed branch's tabs are passed over. They have no ⌘⌥ form, since a text field's ⌘⌥↑ and ⌘⌥↓ add a cursor.

### Motion

| Motion | Status |
|---|---|
| The space sliding out and the next sliding in, by click, keys or swipe | Kept |
| The swipe following two fingers, its rubber band and its spring | Kept |
| The capsule shrinking as the next mark grows | Kept |
| Dragged items sliding aside and settling, for tabs, branches, projects, pinned tiles and spaces | Kept |
| A branch's tabs sliding closed or open as it collapses or expands | Kept |
| Hover fades, and the activity dot fading in | Kept |
| The highlight sliding behind the selection on ⌥↑ / ⌥↓ and ⌥← / ⌥→ | Removed: the highlight moves at once |

With reduced motion every switch happens at once.

On a space switch the top rail slides with the sidebar, in the same direction, on the same spring, following a swipe's fingers:

| On the rail | On a space switch |
|---|---|
| Pinned pages | Stay put |
| Unpinned pages, Shared | Stay put |
| Unpinned pages, Per space | Slide out, the new space's slide in |
| The selected branch's tabs | Slide out, the new space's branch's slide in |

### Space marks

The foot lists the spaces as marks, centred. The space shown is a capsule; the others are dimmed dots that brighten under the pointer and show the space's name. All marks share the text's colour, since there is one theme.

A mark of a space not shown carries its activity: an indigo dot while something there waits for the person, the spinner while something works. The **+** on the right offers New Worktree…, New Project… and New Space….

### Reordering spaces

| Gesture | Result |
|---|---|
| Press a mark and drag sideways | The mark follows the pointer, the others slide aside |
| Let go | It settles into the slot; the order is kept for the next launch |
| Press and let go without moving | Shows that space, as a click |
| Drag well away from the row | It slides back, nothing changes |

The space shown stays shown while its mark moves. ⌥⇧← / ⌥⇧→ and the swipe follow the new order.

### Moving a project to another space

A project is in exactly one space. A space may hold one project or many, as the person arranges them.

Right-click a project's row, then **Move to Space ▸**: the spaces with the current one checked, a divider, then **New Space…**, which makes a space and moves the project into it.

### Space menu and theme

Right-clicking a space's mark, or empty space in the sidebar, offers **Rename Space…** and **Delete Space** for that space or the space shown. Delete asks first whether its projects leave Koyo or move to another space, and is greyed out with one space left.

There is no per-space theme. Switching spaces never changes the window's colours, and Settings → Appearance → Glass edits the one theme, light and dark. Themes stored on spaces are dropped from `settings.json`.

## Menu bar

The menu bar lists Koyo's own commands. An item shows a key only where Koyo already takes that key wherever the item works (`docs/native-layer.md` 7). A page's commands work while the keyboard is in a page, and are greyed out elsewhere.

| Menu | Items | Keys |
|---|---|---|
| Koyo | Check for Updates…, Settings…, Quit Koyo | Settings… ⌘, · Quit Koyo ⌘Q |
| File | New Tab, New Chat, New Terminal · New Worktree…, New Project…, New Space… · Go to File…, Go to Symbol in File…, Go to Symbol in Workspace…, Save · Close Tab, Reopen Closed Tab · Print… (in a page) | ⌘T · New Worktree… ⌘N · ⌘P · ⌘⇧O · ⌘⌥O · ⌘S · ⌘W · ⌘⇧T · Print… ⌘P |
| Edit | Undo, Redo, Cut, Copy, Paste, Select All · Find in Page…, Find Next, Find Previous (in a page) | None for the six · ⌘F · ⌘G · ⌘⇧G |
| View | Toggle Sidebar, Toggle Right Panel, Toggle Bottom Panel · Files, Changes, Downloads · Markdown Preview · Edit Theme… | ⌘B · ⌘⌥B · ⌘J · Files ⌘⇧E · Downloads ⌘⌥L · Markdown Preview ⌘⇧V |
| Page | Open Address… · Back, Forward, Reload · Zoom In, Zoom Out, Actual Size · Responsive Mode, DevTools (all but Open Address… in a page) | ⌘L · ⌘[ · ⌘] · ⌘R · ⌘= · ⌘- · ⌘0 · ⌘⌥R · ⌘⌥I |
| Window | Minimize, Zoom, then what macOS adds | None |
| Help | Koyo Help, Release Notes | None |

A · separates the groups of a menu. Files shows the files panel, and Changes opens or closes the changes panel. Koyo Help and Release Notes open the README and the releases on GitHub as a page. With the window closed, the window's commands and a page's are greyed out. Check for Updates… and Quit Koyo still work.

## Pinned and unpinned pages

Pinned pages belong to every space. Unpinned pages belong to no branch: per space, each space lists its own; shared, every space lists them all. Their rules for opening, closing, pinning, unpinning and reopening are unchanged by this page.

### Dropping a tab into the unpinned pages

A page's tab dragged off a branch's list can always land among the unpinned pages, on the rail and in the sidebar. With none yet, a dashed spot appears while the tab is in hand, "Drop to keep it here", and takes it. Let go there, the page becomes the last unpinned page and shows.

### New unpinned page

The **+** after the unpinned pages, on the rail and in the sidebar, opens the launcher for a browser page only:

- No kind pill on the left, and no Chat or other kinds on the right
- Tab does not change the kind
- The field alone, with the placeholder "Search or enter address"
- Enter opens an unpinned page in the space shown, and shows it

⌘T opens the same launcher wherever the person is in no branch: a space with no project, or a pinned or unpinned page shown. Use the **+** when a branch is selected and the new page should still be unpinned. Use ⌘T on a branch's tab for any kind of tab on that branch.

## Links in a chat

A link to a web page clicked in a chat opens in a Koyo browser tab, not in the system's default browser.

## Removed

| Removed | Instead |
|---|---|
| The search box in the sidebar | ⌘T launcher |
| Project tiles | Project rows |
| Per-space themes and Edit Theme Color… | One theme, edited in Settings → Appearance |
| The sliding highlight on keyboard moves | The highlight moves at once |

## Naming

Modules, actions, flags, tests and docs are named by what they show: sidebar, top rail, spaces, pinned pages, unpinned pages, marks, rows.

## Build order

Each step ends in a state that builds, passes `script/check` and can be looked at in the app:

1. Unpinned pages: the drop spot and the browser-only **+**, on the rail
2. Spaces in the sidebar: marks, switching, shortcuts, motion, the rail sliding with it
3. Move to Space ▸, space menu on the mark, one theme
4. Reordering spaces by dragging their marks
5. **Tabs** setting: pinned tiles, unpinned rows and branch tabs in the sidebar, with the drop spot and **+** there too
6. **Address bar** and **Changes and Files** settings
7. Right-click menus for each piece
8. Removals: the layout switch, the search box, project tiles, the keyboard highlight slide
9. Renaming modules, actions, flags, tests and docs by what they show

See [New tab](new-tab.md) for the launcher, [Browser](browser.md) for pinned and unpinned pages' storage, and [Tab switcher](tab-switcher.md) for ⌃⇥.
