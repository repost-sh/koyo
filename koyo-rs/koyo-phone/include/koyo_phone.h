/*
 * koyo_phone.h: the C boundary of the phone's core, koyo-phone, which the iPhone app links as a
 * static library (script/phone core).
 *
 * A phone is started with its key's seed, a folder of its own, its name and the Koyo build it came
 * with, and a callback. From then on it keeps one TLS connection to every host of the pool it can
 * reach, pinned to the host's key, which carries the pool and every service of the host, and hands
 * the callback each update: its state, the home as one tree, an open thread, a terminal's screen,
 * and what it follows of the pool's Macs: a worktree's layout, a Mac's branch prefix, its look and
 * its accounts; and of a worktree's checkout.
 * Whatever the app asks goes through one function, as JSON, and is answered as JSON.
 *
 * Requests, answers and updates are koyo-phone's Request, Answer, PhoneError and Update,
 * serialized with serde's defaults: an enum is its variant's name in snake_case, a unit
 * variant as a string ("done"), one with data as an object of one key
 * ({"home": {"host": "<64 hex digits>"}}). A device's key is 64 hexadecimal digits.
 *
 * The phone's state is "alone", "removed" (removed by a member, or it left: the app forgets
 * its key and starts again under a new one) or {"member": {"devices": [...]}}, each device with
 * the build it runs, {"release", "commit"}, and its state: "this_device", "connected",
 * "reconnecting" (its connection ended, and it's dialed again, not failing for long yet),
 * "offline" (a dial of it failed), "set_up_again" (another key answers at its
 * address: the host was set up again and is joined with its new code; the network is fine) or
 * "not_a_host" (another phone). A host's service that lacks a call the phone makes stands
 * {"behind": {"build"}}, the host's build.
 *
 * Joining ({"join": {"code"}}) runs SPAKE2 on the code with the host at its address. A host that
 * refuses says why as {"refused": {"code", "message", "retryable"}}: "code_refused" for a wrong
 * code or a caller out of tries ("That code didn't work."), "no_code" for a code that ended. The
 * error "bad_proof" says whatever answered at that address didn't know the code. A host that
 * refuses this phone's key ("not_in_pool") removed it, as the state says. Removing this phone
 * ({"remove": {"device": "<its key>"}}) is always done: it asks a host when one is connected, and
 * leaves all the same when none is.
 *
 * {"reconnect": {}} reaches every host again at once, answering "done": the app asks it as it comes
 * back to the front, and as the phone's network changes, when a connection may be gone without a
 * word and a host out of reach be back. A connection that still answers stays; one that doesn't is
 * replaced as soon as its host is dialed anew, its state "connected" all along.
 *
 * A terminal attached is acted on with {"terminal": {"host", "terminal", "act"}}, the act one of
 * koyo-phone's Act. Among them:
 *   {"paste": {"text"}} pastes "text" at the bottom of the screen, scrolled back there first, as
 *     the Mac's paste is; what's typed ({"type": {"text"}}, {"key": {"key"}}) goes there too.
 *   {"wheel": {"rows", "col", "row"}} turns the wheel "rows" rows, negative being up, over the
 *     cell at "col" and "row" of the grid drawn, 0 and 0 its top left, as the Mac's wheel turns
 *     over a terminal: a program that tracks the mouse is told of it at that cell, a full-screen
 *     one that doesn't is sent the arrow keys, and otherwise the screen scrolls through the
 *     history. A frame doesn't say how far back it is.
 *
 * The home, one tree the core makes of all it follows, so the app puts nothing of it together.
 *   {"home": {"host"}} follows what the home is made of on "host", each part asked for again now
 *     and each time the host's connection is back: its projects and the worktrees of each, in one
 *     list with every other host's, its threads, its terminals, and of a Mac the spaces of its
 *     sidebar. It answers "done" once each answered, or the first that failed.
 *   {"home_host": {"host"}} says the host the person picked on the home, or null for every host,
 *     answering "done": the home is listed for it, "picked" saying so, in its spaces while it's a
 *     Mac that has any, else in those of the first Mac, in the order of their keys, that has any.
 *   The home comes as {"home": {"picked", "spaces", "hosts"}} once the core took something of
 *     every host of the pool: what each answered last of each part it's made of (those "home"
 *     followed, and of a Mac its tabs, which the core follows unasked), taken on the connection
 *     up to the host now once every part of it asked there answered or said it can't be followed
 *     there, a Mac's tabs and spaces of one session with its app, all of a host at once, and kept,
 *     whatever happens to the host or its services, until it answers again; a host out of reach
 *     that never answered counts as having answered nothing. So a Mac whose app quits or that
 *     sleeps leaves the home as it was. What it took is kept in the core's folder, and a core of
 *     the same build starting there hands the home it made at once. Then it comes
 *     again each time it's other than the one before. Each space is {"id", "name", "shown",
 *     "projects"}, a space of the Mac's sidebar, in the order its marks show, and whether the Mac
 *     shows it; or, with no Mac's spaces, the one space of every project, "id" and "name" null.
 *     Each project is {"key", "name", "worktrees"}: its worktrees, every one on a host of the
 *     pool, in the sidebar's order, the rest after, each {"worktree", "rows", "untold"}, the
 *     worktree {"host", "id", "path", "head", "main", "moves", "moving", "container", "said"},
 *     its "host" by its key, how it stands being the state's, and "untold" what goes on in its
 *     chats no tab shows. Each row is {"tab": {"mac", "place",
 *     "tabs", "tab", "sessions", "group"}}, a tab of the Mac's layout with several pages or a
 *     terminal group: the Mac, its place among the worktree's tabs from 0 and how many there are,
 *     the tab as the home draws it, {"layout", "pages"}, a layout's tab but for the page the
 *     person at the Mac is in, and the pages' titles, addresses and files, which are empty or left
 *     out, the sessions it shows in its order, and "group", a terminal group alone's title, or
 *     null; or
 *     {"session": {"session", "to_group"}}, a session on a row of its own, and for a terminal
 *     alone in a tab of the Mac's, in a pane of its own, {"mac", "pane", "terminal"}, the move
 *     back in its worktree's terminal group, else null. Each host is {"key", "chats_heard",
 *     "terminals_heard", "loose"}, a host of the pool, whether the home holds what it answered of
 *     its chats and of its terminals, which it doesn't while the host never answered, and its
 *     sessions in none of the home's worktrees. Each session is {"chat":
 *     {"host", "thread"}}, a chat a tab shows, its summary and "activity", or {"terminal":
 *     {"host", "terminal"}}, a terminal's {"record", "preview", "activity", "title"}, "title" what
 *     it's called wherever it's shown.
 *
 * New Worktree and Delete, as the Mac offers them, on a project of a host's, named by the host
 * and its main checkout there (a worktree's "host" and "path" in the home's projects). A branch is
 * {"kind": "local", "branch": "main"} or {"kind": "remote", "remote": "origin", "branch": "main"};
 * what new branches go under, as the person set it, {"kind": "githubUser"}, {"kind": "custom",
 * "prefix": "me"} or {"kind": "none"}. Every sentence an answer carries is the Mac's own, to show
 * as it is.
 *   {"branches": {"host", "project", "prefix"}} answers {"branches": {"prefix", "branches",
 *     "default", "folder", "environment"}}: what a new branch goes under (null for nothing); each
 *     branch to start from, or to work on, as {"branch", "no_environment"}, the latter what Cloud
 *     says of a base it makes no worktree from, its tip having no .koyo/ environment, null when
 *     it has one; the one picked at first; the folder the host makes the project's worktrees in;
 *     and the branch an environment was saved on, {"branch", "said"}, which Cloud offers in place
 *     of a base with none ("Base on koyo/environment", beside "said"), or null.
 *   What a worktree checks out is {"kind": "newBranch", "base": <branch>, "prefix"}, a new
 *     branch from "base" under "prefix", as "branches" said it (null for nothing), or {"kind":
 *     "existing", "branch": <branch>}, the branch itself.
 *   {"preview": {"name", "start", "folder"}} answers {"preview": {"branch", "folder"}} at once,
 *     asking no host: what a worktree called "name" that checks out as "start" is made as, said
 *     under its name as it's typed, the branch it checks out and its folder in "folder",
 *     "branches"' folder for one made on the project's host, null in Cloud; or {"preview": null}
 *     while "name" names nothing for a new branch.
 *   {"servers": {"host"}} answers {"servers": [{"key", "name", "why"}]}: the pool's Linux
 *     servers, which Cloud makes a worktree on in a container of its own, by name, "why" what
 *     keeps one from taking it now ("Offline", "Preparing for Cloud", ...) or null. A server
 *     behind the project's host, or ahead of it, is told by "create_worktree"'s refusal.
 *   {"offered_files": {"host", "project"}} answers {"offered_files": [{"path", "size",
 *     "ticked"}]}: the files git ignores in the project's main checkout, which a worktree made in
 *     Cloud takes along when ticked, each ticked or not at first.
 *   Each worktree of the home carries "said", what the Mac's row says of its container
 *     in Cloud: the step of its making under way, or the one that failed; null for a folder and
 *     once the container runs, when the worktree is ready.
 *   {"create_worktree": {"host", "project", "key", "project_name", "name", "start", "on"}} makes
 *     one called "name" (what it's for, which names its folder and a new branch) that checks out
 *     as "start", of the project the home has as "key" and "name" ("project_name"
 *     here). "on" is "host", the project's host, or {"cloud": {"server", "files"}}, the paths of
 *     the offered files ticked. It answers {"created": {"host", ...}}, the worktree as the
 *     home has one, once it's made; the home shows it as the host follows it, and in Cloud each
 *     step of its container's making. In Cloud, a base whose "no_environment" isn't
 *     null is refused by the host as {"service": {"service": "workspace", "detail": "<that
 *     sentence>"}}.
 *   {"inspect_worktree": {"host", "project", "worktree"}} answers {"inspected": {"loss",
 *     "delete_branch", "said"}}: what deleting the worktree (by its "id") loses, to hand back as
 *     it is; whether its branch goes along unless the person says otherwise; and what's said of
 *     it, {"changes", "files", "more", "commits", "ignored", "terminals", "copies"}, in that
 *     order, each null or empty when there's nothing to say, and "branch", what's shown with the
 *     toggle that takes its branch along, {"name", "note", "warns"}, null for a worktree with no
 *     branch checked out.
 *   {"delete_worktree": {"host", "project", "worktree", "loss", "delete_branch"}} deletes it, as
 *     long as that loses no more than "loss": a worktree changed since is refused, and asked
 *     about again. It answers {"deleted": {"branch_kept"}}, why its branch stayed when it was to
 *     go and couldn't, or null; the home shows the project without it as the host follows it.
 *
 * A chat's composer, as the Mac's sets a chat: its model, how hard it thinks and what its agent
 * may do without asking. A thread, as {"thread": {...}} answers it, says what it's set to in
 * "model", "effort", "fast", "permission" and "plan", null for what the agent's settings choose.
 *   {"catalog": {"host", "cwd", "provider"}} answers {"catalog": {"models", "commands",
 *     "defaultMode", "defaultModel"}}: what the agent "provider" (a thread's "provider"; left out
 *     for the host's first) offers a chat working in "cwd". Each model is {"id", "name",
 *     "label", "runs", "efforts", "fast", "auto"}: its row's words in "name", its chip's in
 *     "label", the id of what it runs where its own is another name for it, the efforts it
 *     thinks at from the least ("low", "medium", "high", "xhigh", "max"; none when it has no
 *     choice of effort), whether it can go Fast, and whether it can run in Auto. "defaultModel"
 *     and "defaultMode" ("ask", "accept_edits", "auto", "full_access") are what a chat that
 *     names none runs on and in, from the agent's own settings, or null: then the first model
 *     runs, and the agent asks. "commands" isn't asked for, and lists what's known of them.
 *   {"update_thread": {"host", "params": {"threadId", "model", "effort", "fast", "permission",
 *     "plan"}}} sets the thread "threadId" to what "params" says: a field left out stays as it
 *     is, and null goes back to what the agent's settings choose. It answers {"thread": {...}},
 *     the thread as it is then; a thread open here comes as {"thread": ...} updates too, changed,
 *     and its agent takes the change before its next turn.
 *
 * A Mac's layout, through its app (a device's "app" service): the tabs of a worktree as the Mac
 * lays them out, which the phone shows one pane at a time, and changes as the Mac's own operations
 * do. What the phone shows is its own: nothing tells the Mac which pane it shows, or moves the
 * Mac's focus or what its window shows, and the Mac asks no one before what the phone asks; the
 * phone asks its person.
 *   Unasked, the core follows every worktree's tabs of each Mac whose "home" is followed, and
 *     says the layout of each worktree of the home from what the home is made of,
 *     before the home that lists it, then each time it changes: {"layout": {"host", "worktree",
 *     "layout"}}, of the worktree "worktree", by its "id", current on "host", which the app of the
 *     Mac where its project lives lays out, "host" itself on a Mac, else, for a worktree on a
 *     server, the first Mac that holds its project (its projects followed). "layout" is {"mac",
 *     "tabs"}, the Mac whose app holds it and its tabs in order as it listed them last, kept while
 *     its app can't be reached (the device's "app" service says how it stands), none where it
 *     lists none; or null: no Mac holds the project, or the Mac's app never answered, when the
 *     worktree's sessions stand alone. Nothing is said of a worktree before the home is. Each tab
 *     is {"layout", "pages", "current"}: its pane tree, a split {"axis": "row" or
 *     "column", "ratio", the share "first" takes, "first", "second"}, "first" left of or above
 *     "second", or a pane {"pane": <id>}; its pages as the phone moves through them, in layout
 *     order, a terminal group's terminals each one in the group's order, any other pane itself,
 *     each {"pane", "kind", "title", "group", "url", "file", "terminal", "chat", "moves"}: the pane
 *     it is, or is in, "kind" one of "terminal", "browser", "editor", "viewer", "chat", "desktop",
 *     "device", "launcher", "group" the title of the terminal group its terminal is of, a page by
 *     its "url", a viewer by its "file", a terminal by its handle in "terminal", a chat by its
 *     thread's id in "chat" once it has one (a chat in its provider's own CLI has its terminal
 *     too), and "moves" where its menu offers to move its terminal, "new_tab" out of the group by
 *     "detach" below, "group" back in it by "attach", each left out where it has none; and
 *     "current", the page the person at the Mac is in, by its place among them, of a terminal group
 *     the terminal it shows, or null, which the phone doesn't follow. Which tab the Mac shows isn't
 *     said, so a tab switched to on the Mac says nothing.
 *   {"pane": {"host", "act"}} does "act" to the layout of the Mac "host" (a layout's "mac"):
 *     {"split": {"pane", "edge", "with"}} splits "pane" at "edge", "left", "right", "top" or
 *     "bottom", the new pane showing "with", {"terminal": "<handle>"} or {"chat": "<thread id>"},
 *     one the phone opened or made already on the worktree's host, answered {"pane": {"pane",
 *     "tab", "worktree"}}, where the new pane is, the layout coming with it;
 *     {"close": {"pane", "discard"}} and {"close_tab": {"pane", "discard"}} close the pane, or
 *     its tab, answered {"closed": {"reopen"}}, the number {"reopen": {"closed"}} takes to bring
 *     it back where it was, answered as a split is; {"move_tab": {"pane", "to"}} moves the tab of
 *     "pane" to the place "to", from 0; {"attach": {"pane"}} puts "pane", a terminal of its own,
 *     back in its worktree's terminal group; and {"detach": {"pane", "terminal"}} takes the
 *     terminal "terminal", by its handle, out of "pane", the terminal group that holds it, into a
 *     tab of its own right after the group's; each answered as a split is, with where the tab, the
 *     group or the terminal is. A close that would stop a
 *     chat at work is refused as {"app": {"code": "chat_at_work", "message", "retryable",
 *     "details": {"chats": [<their titles>]}}} unless "discard" is true, once the phone's person
 *     said so. {"app": ...} is any refusal of a Mac's app, as it says it.
 *   {"settings": {"host"}} follows what new branches go under on the Mac "host" and the colour
 *     themes it picked, answering "done": {"settings": {"host", "branch_prefix", "themes"}} now
 *     and each time they change, the prefix as "branches" takes it and "themes" {"dark", "light"}
 *     the ids of the themes picked, or both null while its app can't be reached, when New
 *     Worktree takes the default.
 *   {"themes": {}} answers {"themes": [...]}, every colour theme a Mac can be set to, the dark
 *     ones first, each {"id", "name", "family", "variant", "dark"}, from the core's own catalogue.
 *   {"acknowledgements": {}} answers {"acknowledgements": [...]}, whose work the themes are, each
 *     source {"name", "themes", "repo", "licence", "text", "note"}, the licence's text as the source
 *     words it and what else there is to say of it, empty when nothing.
 *   {"pick_theme": {"host", "theme"}} sets the Mac "host" to the theme the id "theme" names, for
 *     the appearance it's a theme of, answering "done": its look and settings then say it.
 *     "request" when no theme has that id.
 *   {"look": {"host"}} follows the theme of the Mac "host", answering "done":
 *     {"look": {"host", "look"}} now and each time its theme changes, "look" as
 *     koyo_phone_own_look gives Koyo's own, {"dark", "light"}, each the theme's terminal colours
 *     {"colors"} and the interface's drawn from them {"ui"}. The core draws the Mac's terminals in
 *     it from then on. While its app can't be reached nothing is said, and what it said last
 *     stays.
 *   {"accounts": {"host"}} follows the accounts of the Mac "host" and their usage, answering
 *     "done": {"accounts": {"host", "accounts"}} now and each time one changes, Claude's first,
 *     each {"id", "provider", "name", "inUse", "plan", "tokenExpiresAt", "windows", "readAt"}:
 *     "provider" is "claude" or "antigravity", "inUse" whether its provider's chats run as it,
 *     "windows" its usage as last read at "readAt", each {"name", "percent", "resetsAt"}, the times
 *     in milliseconds since the epoch, and what isn't known left out, a "percent" null. While its
 *     app can't be reached nothing is said, and what it said last stays.
 *   {"pick_account": {"host", "pick": {"provider", "id"}}} makes the account "id" of "provider" the
 *     one in use on the Mac "host", a Claude account for every device of the pool, answering
 *     "done": its accounts then say it.
 *   {"appearance": {"dark"}} says the appearance the phone shows, answering "done": the
 *     terminals are drawn in their Mac's theme for it from then on, and recoloured now.
 *
 * A worktree's checkout, as its host's workspace service reads it.
 *   {"checkout": {"host", "worktree"}} follows what the checkout of the worktree "worktree", by its
 *     "id", changed and how its branch stands, until {"leave_checkout": {"host", "worktree"}},
 *     each answering "done": {"checkout": {"host", "worktree", "checkout"}} now and each time it
 *     changes, "checkout" {"added", "removed", "changes", "next", "pull_request"}, in the words the
 *     Mac's details card says it, or null while it can't be followed, as for a worktree in a
 *     container.
 *
 * The callback runs on the phone's feed thread, one thread for the phone's whole life, one
 * call at a time and in order. It may call koyo_phone_request from there, which is safe but
 * holds back every update until it returns, as a request waits on the network; and it may call
 * koyo_phone_stop. It should hand the bytes to the app's own queue and return.
 */

#ifndef KOYO_PHONE_H
#define KOYO_PHONE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* A phone the app started. */
typedef struct KoyoPhone KoyoPhone;

/* An update as JSON, UTF-8, not zero-terminated: an Update other than a frame,
 * {"state": {...}}, {"home": {...}}, {"thread": {...}}, {"thread_appended": {...}},
 * {"terminal_link": {...}}, {"terminal_closed": {...}}, {"layout": {...}}, {"checkout": {...}},
 * {"settings": {...}}, {"look": {...}}, {"accounts": {...}}. A thread
 * opened ({"open_thread": {"host", "thread"}}, answered {"Ok": "done"}) comes as
 * {"thread": {"host", "thread"}}, as it is then and again each time anything of it changes but
 * the text an agent streams into an item, which comes as
 * {"thread_appended": {"host", "thread", "item", "text"}}: "text" grew at the end of the item
 * whose "id" is "item", in order with the thread's other updates, so it grows the item as the
 * {"thread"} before it holds it. */
#define KOYO_PHONE_UPDATE_JSON 1

/*
 * A terminal's screen, packed as below. One comes only when the screen changed, at most once
 * a display refresh (120 a second), and carries only the rows that changed since the frame
 * before it for the same terminal: the first after the terminal is attached, and the first
 * after its grid changed, carry every row. Frames come in order and none is dropped, so a
 * renderer keeps each terminal's rows and replaces those a frame carries.
 *
 * Every number is little-endian.
 *   u16  version, 2; a renderer refuses another
 *   32 bytes  the host's key
 *   u16 length, then UTF-8  the terminal's handle
 *   u64  the frame's sequence
 *   u16  columns, u16 rows: the grid drawn
 *   u8   flags: 1 another device leads the size, so the grid is its and the renderer scales
 *        it to fit; 2 the alternate screen; 4 the program tracks the mouse; 8 a cursor follows
 *   3 bytes  the default foreground; 3 bytes the default background
 *   color  the cursor's color
 *   with flag 8: u16 column, u16 row, u8 shape (0 block, 1 bar, 2 underline, 3 hollow block),
 *        u8 cursor flags (1 visible, 2 blinking, 4 on a wide character's tail, 8 at a
 *        password prompt)
 *   u16 length, then UTF-8  the title
 *   u16  the rows carried, then each, top to bottom: u16 its index, u8 row flags (1 wrapped
 *        onto the next row, 2 a prompt, 4 a prompt's continuation), u16 runs, and each run:
 *        u16 first column, u16 cells, color foreground, color background, color underline,
 *        u8 underline (0 none, 1 single, 2 double, 3 curly, 4 dotted, 5 dashed),
 *        u16 attributes (1 bold, 2 italic, 4 faint, 8 blink, 16 inverse, 32 invisible,
 *        64 strikethrough, 128 overline, 256 selected),
 *        then each cell: u8 whose high bit says the cell starts a character two cells wide
 *        and whose low 7 bits are the length of its text, then that UTF-8.
 *   A color is 4 bytes: 0 for the default, then 3 ignored; or 1, then red, green and blue.
 *   A run's cells sit side by side from its first column; a cell no run covers is a blank in
 *   the default colors. A row not carried is as the frame before showed it.
 */
#define KOYO_PHONE_UPDATE_FRAME 2

/*
 * What the app is handed each update with: the context it gave, the kind (above), and the
 * bytes, which are the library's and good only during the call.
 */
typedef void (*koyo_phone_updated)(void *context, uint32_t kind, const uint8_t *bytes,
                                   size_t len);

/*
 * Starts a phone whose key `seed`, 32 bytes, makes, keeping its own state in `folder`, called
 * `name` on every device, of the build of Koyo `release` made from `commit`, its full hash in
 * lowercase hex (NULL or empty defaults to the commit this library was compiled from). `updated`,
 * which must not be NULL, is handed the phone's state at once and every update after, with
 * `context`, until koyo_phone_stop returns. NULL when it can't start; then, if `error` isn't
 * NULL, *error is why, to free with koyo_phone_free. The strings are zero-terminated UTF-8, read
 * during the call.
 */
KoyoPhone *koyo_phone_start(const uint8_t *seed, const char *folder, const char *name,
                            const char *release, const char *commit,
                            koyo_phone_updated updated, void *context, char **error);

/*
 * Does what `request`, a Request as zero-terminated JSON, asks, and answers as
 * zero-terminated JSON: {"Ok": <Answer>}, or {"Err": <PhoneError>, "says": "<its sentence>"},
 * the error's case to switch on and the sentence it says to show. Blocks until it's done,
 * which may wait on the network, so the app calls it off its main thread; it may be called
 * from several threads at once. The answer is the app's, freed with koyo_phone_free.
 * Examples: {"join": {"code": "KOYO:100.101.102.103:6278/48219937"}},
 * {"terminal": {"host": "<key>", "terminal": "term_...", "act": {"type": {"text": "ls\n"}}}}.
 */
char *koyo_phone_request(const KoyoPhone *phone, const char *request);

/* Frees what the library gave: an answer, or why a start failed. NULL does nothing. */
void koyo_phone_free(char *text);

/*
 * The cell a terminal's font makes, as the Mac measures it, so a cell on the phone is as tall
 * as on the Mac for the same font and size: as wide as the font's M advances, as tall as its
 * ascent and descent with the room every device gives between lines (no leading of the
 * font's), the baseline in the middle of that room. In points, each a whole number of device
 * pixels: width, height, baseline (from the cell's top), underline (its top, from the cell's
 * top) and stroke (an underline's or a strike's thickness); and in device pixels, the cell's
 * width and height and the thickness of a light box-drawing line, as koyo_phone_sprite takes
 * them.
 */
typedef struct KoyoPhoneCell {
    float width;
    float height;
    float baseline;
    float underline;
    float stroke;
    uint32_t width_px;
    uint32_t height_px;
    uint32_t thickness_px;
} KoyoPhoneCell;

/*
 * The cell of a font `size` points, whose M advances `advance`, `ascent` above its baseline
 * and `descent` below it (a positive number), at `scale` device pixels a point. Needs no phone.
 */
KoyoPhoneCell koyo_phone_cell(float size, float advance, float ascent, float descent,
                              float scale);

/*
 * Koyo's own theme, the one every Mac starts on, as JSON: koyo-phone's Themed, the look an
 * Update's "look" carries, {"dark": {"colors", "ui"}, "light": {...}}, each colour [r, g, b] and
 * each shade {"rgb", "alpha"}. What the app draws in until a Mac's look comes. Free it with
 * koyo_phone_free. Needs no phone.
 */
char *koyo_phone_own_look(void);

/*
 * The shapes the terminal draws `character` with, rather than take it from the font, in a cell
 * `width` by `height` device pixels whose light lines are `thickness` thick (koyo_phone_cell's
 * width_px, height_px and thickness_px; a wide character's cell is two cells wide): box
 * drawing, block elements, the geometric shapes, Symbols for Legacy Computing and its
 * supplement, and the Powerline glyphs, as the Mac draws them. Returns how many bytes they
 * take, and writes them to `out` when `capacity` holds them; 0 when the font draws it. Needs
 * no phone; the same character and cell always give the same shapes, which the app keeps.
 *
 * Every number is little-endian.
 *   u16  shapes, then each: u8 kind (0 a rectangle, 1 a path), u8 alpha of the text's colour
 *   a rectangle: i16 left, top, right, bottom, whole device pixels from the cell's top left
 *   a path: u16 contours, then each: u16 points, then each: f32 x, f32 y, in device pixels from
 *        the cell's top left, y down; the contours are filled together by the nonzero rule.
 *   A shape may reach past its cell, by at most a quarter of its size, to meet a neighbour's.
 */
size_t koyo_phone_sprite(uint32_t character, uint32_t width, uint32_t height, uint32_t thickness,
                         uint8_t *out, size_t capacity);

/*
 * Stops the phone: its connections close, its threads end, and once this returns its callback
 * is called no more. Called from within the callback, that call finishes and none comes after.
 * `phone` is not used again. NULL does nothing.
 */
void koyo_phone_stop(KoyoPhone *phone);

#ifdef __cplusplus
}
#endif

#endif
