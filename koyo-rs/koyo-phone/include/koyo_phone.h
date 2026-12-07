/*
 * koyo_phone.h: the C boundary of the phone's core, koyo-phone (docs/remote.md 11), which the
 * iPhone app links as a static library (script/phone core).
 *
 * A phone is started with its key's seed, a folder of its own, its name and the Koyo release
 * it came with, and a callback. From then on it keeps a control connection to every host of
 * the pool it can reach, and hands the callback each update: its state, a host's projects, a
 * followed project's worktrees, a host's threads and terminals, an open thread, a terminal's
 * screen. Whatever the app asks goes through one function, as JSON, and is answered as JSON.
 *
 * Requests, answers and updates are koyo-phone's Request, Answer, PhoneError and Update,
 * serialized with serde's defaults: an enum is its variant's name in snake_case, a unit
 * variant as a string ("done"), one with data as an object of one key
 * ({"projects": {"host": "<64 hex digits>"}}). A device's key is 64 hexadecimal digits.
 *
 * The phone's state is "alone", "removed" (removed by a member, or it left: the app forgets
 * its key and starts again under a new one) or {"member": {"devices": [...]}}, each device with
 * its state: "this_device", "connected", "reconnecting", "offline" (a call to it failed),
 * {"behind": ...} (another wire number), "set_up_again" (another key answers at its address:
 * the host was set up again and is joined with its new code; the network is fine) or
 * "not_a_host" (another phone). Removing this phone ({"remove": {"device": "<its key>"}}) is
 * always done: it asks a host when one is connected, and leaves all the same when none is.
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
 * {"state": {...}}, {"projects": {...}}, {"worktrees": {...}}, {"threads": {...}},
 * {"terminals": {...}}, {"thread": {...}}, {"terminal_link": {...}},
 * {"terminal_closed": {...}}. */
#define KOYO_PHONE_UPDATE_JSON 1

/*
 * A terminal's screen, packed as below. One comes only when the screen changed, at most once
 * a display refresh (120 a second).
 *
 * Every number is little-endian.
 *   u16  version, 1; a renderer refuses another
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
 *   then each row: u8 row flags (1 wrapped onto the next row, 2 a prompt, 4 a prompt's
 *        continuation), u16 runs, and each run:
 *        u16 first column, u16 cells, color foreground, color background, color underline,
 *        u8 underline (0 none, 1 single, 2 double, 3 curly, 4 dotted, 5 dashed),
 *        u16 attributes (1 bold, 2 italic, 4 faint, 8 blink, 16 inverse, 32 invisible,
 *        64 strikethrough, 128 overline, 256 selected),
 *        then each cell: u8 whose high bit says the cell starts a character two cells wide
 *        and whose low 7 bits are the length of its text, then that UTF-8.
 *   A color is 4 bytes: 0 for the default, then 3 ignored; or 1, then red, green and blue.
 *   A run's cells sit side by side from its first column; a cell no run covers is a blank in
 *   the default colors.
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
 * `name` on every device, of Koyo `release`. `updated`, which must not be NULL, is handed the
 * phone's state at once and every update after, with `context`, until koyo_phone_stop returns.
 * NULL when it can't start; then, if `error` isn't NULL, *error is why, to free with
 * koyo_phone_free. The strings are zero-terminated UTF-8, read during the call.
 */
KoyoPhone *koyo_phone_start(const uint8_t *seed, const char *folder, const char *name,
                            const char *release, koyo_phone_updated updated, void *context,
                            char **error);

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
 * Stops the phone: its connections close, its threads end, and once this returns its callback
 * is called no more. Called from within the callback, that call finishes and none comes after.
 * `phone` is not used again. NULL does nothing.
 */
void koyo_phone_stop(KoyoPhone *phone);

#ifdef __cplusplus
}
#endif

#endif
