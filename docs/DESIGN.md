# How Smoove works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Three things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, values jump and only short fades remain.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.
In a game only the Windows key on its own is answered (`keys::START`). The shell comes back first and opens Start then; with `games.start_key`
off there is no hook at all.

The hook does not get to see everything. While a program that runs as administrator is in front, Windows keeps the keys from everybody below it, and
a hook that was too slow is dropped without a word. So the Win key is also a hotkey (`platform/winkey.rs`), which comes from Windows itself. If the
hook saw the press as well, a meaningless key follows at once, and Windows does not take Win for pressed alone. If it did not, a window of ours nobody
sees takes the front, which is allowed to whoever just got a hotkey. From then on keys come to us again: the meaningless key gets through, and the hook
adopts the press and hears its release. `wins::foreground` goes on naming the window that was there before. `winkey.txt` has a line for each
press in a game, and never any other key.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

The Game Bar draws its message about a clip itself and sends no notification, so `captures.rs` listens to the folder the
clips go to. A clip counts once nobody writes to it any more; one that was only renamed or copied there does not. A game keeps
its screen to itself: the message comes on another one, or waits until the game is no longer in front.

The Game Bar draws everything in one window as large as the screen, which is cloaked while it has nothing to show. When a clip begins
to be written, that window is hidden before the message comes and shown again once it is cloaked, or as soon as somebody opens the Game
Bar. The file and the window can come in any order, and neither its size nor how long it takes to write matters. A recording is
told from a clip by growing no faster than it plays; then the window shows how long it has been going, and stays. What is pinned to the screen is left alone, and so is the message where Smoove has no free screen for its own.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `smoove --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.
5. If the window manager (`dwm.exe`) crashes, Windows starts another, but whatever Smoove has drawn stays lost. It notices the new one within half a second and starts itself again.

*Quiet Windows taskbar* (`platform/quiet.rs`, decided in `core/quiet.rs`) also sets the options of the taskbar in Windows. What was there before, “not set” included,
goes into `windows.json` first, then the registry changes, and last `taskbar.txt` gets “hides itself”, so that the guard leaves it that way without knowing why.
The file is never written over while it exists. Switching it off, `--restore` and uninstalling put the values back, except for those somebody has changed since; an ordinary
end does not. Notifications of Windows stay on: switched off there, they would not reach Smoove either.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.
A second copy of the program (`--strip`, gone at once) says where the strip is: Windows hands the rectangle over in shared memory, but only
between two processes, and the first `Shell_TrayWnd` it finds is our own.

`ITaskbarList` sends what programs want on their taskbar button to the window named in the property `TaskbandHWND` of the first `Shell_TrayWnd`. That
is ours (`platform/buttons.rs`). It keeps the buttons for the preview and passes every message on. Some come with memory that only the
receiver can open, so Explorer gets a copy of its own. A program looks for that window once and stays with it until the window is gone (measured on
Windows 11), so one that was running before the bar goes on talking to Explorer until it is started again.

## Reports

`shell/mail.rs` sends what somebody writes about a bug to `service/reports`, and reads it for whoever has the key. The words go first, then each file with a
token that came back for them, so a broken connection costs a file and not the report. The page *Users* exists only where there is a key
(`owner.key`, encrypted by Windows for that user); the service checks it with every request, so hiding the page protects nothing and does not have to.
Files of strangers are never opened: they are saved to the downloads under a harmless name, marked as coming from the internet.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smoove listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Panels out of pills

A panel grows out of the island it belongs to (`grows_from`), and `layout::opened` says where, for the screen as well as for the tests. On a screen
without room for that island it floats. Icons on the bar may leave the glass, since they are magnified; those in a panel are cut off by it, or they would
hang in the air while it grows, except for the one that is being dragged. `every_folder.rs` tries thousands of settings by chance. More of them:
`SMOOVE_TRIES=60000 SMOOVE_SEED=7 cargo test -p smooth-shell every_folder`.

## One pill for another

`Bar::switch` holds all the rules: the new pill takes the index, the place and the rank of the old one, two that are both there change all three, and
what is left of an earlier place is dropped. The surfaces are renamed (`Overlay::rename`) rather than replaced, so the glass stays and only the page on
it changes. Freely placed pills are ordered by `at`, never by their middle, which moves with the width.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smoove has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smoove ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

A program looks for the list of tasks once and then keeps it for as long as that window lives. If it does so while Smoove restarts,
it finds the one of Explorer and its buttons are lost to Smoove. So the guard, and the installer, keep the place with a window that
passes everything on, until the next copy is there or five seconds are over. `cargo run -p smooth-platform --example gap` shows it on
a desktop of its own.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the sessions Codex writes down, what Claude Code hands to its status
line, and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. Numbers, bars and rings say what is left, unless the settings ask for what is used.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. If that ever stops working, the icon of the app
is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

## Introduction and suggestions

`views/features.rs` is the only list of what Smoove can do: a name, a sentence, a moving picture, and where it can be set. The introduction, the page *Hints*
and the suggestions all read it, and a test fails if a shortcut has no page there. A picture is an ordinary scene that is painted again once per beat; the
pieces keep their names, so the compositor moves them in between. No timer runs once it is closed.

*Try it* closes the introduction, puts a ring around what is meant, and waits for the same event the real thing causes. The settings it may change are
kept beforehand, and *Put it back* restores exactly those. Nothing that closes, deletes or sends something can be tried.

`core/habits.rs` decides when to suggest a quicker way, and `shell/coach.rs` tells it what was done the long way. It keeps days and counts, never names.
At most one suggestion comes a day, not in a game, not while something is open, and never again once it was refused or the quicker way was used.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smoove does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smoove looks 40 seconds after it starts and every hour, and tells about each
version once, but only from 0.3 to 0.4. One that only raises the last number installs itself, unless that is
switched off, and the new copy says so once somebody is back, no game is in front and nobody wants quiet. Bigger ones do so only if `general.auto_update` is on. Either way it waits until nobody has touched the computer for a minute.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `smoove.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `smoove.new.exe`, and has to answer `--version` with `Smoove x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `smoove.old.exe`, the new one to `smoove.exe`.
3. `smoove.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `smoove.old.exe` once that is over.

Soft patches are small fixes for a version that is out, and take the same way. The branch `softpatches` holds the newest one and a `latest.json` with its
version, number, size and sum. A copy takes it if it is for exactly its own version, and only while nobody is at the computer; it is on unless switched off
(`general.soft_patches`). The number is built in (`SMOOVE_PATCH`), and `--version` says `Smoove x.y.z+n`. Nothing is announced, but About shows the number
and [SOFTPATCHES.md](../SOFTPATCHES.md) says what each one did. The sum lies next to the file here, so it guards against broken downloads and nothing else.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Smoove asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, and Smoove never sees a token.

## Files

In `%LOCALAPPDATA%\Smoove` (or the folder in `SMOOVE_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json`, `spaces.json` | your data |
| `stash` | the pictures that were copied |
| `taskbar.txt` | there only while the taskbar is hidden |
| `windows.json` | how the taskbar was set in Windows, while *Quiet Windows taskbar* is on |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, which one you have been told about, which pages of the introduction you have seen, and when you accepted the privacy text |
| `habits.json` | how often something was done the long way, and which suggestions you do not want |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smoove --try` starts beside the taskbar and takes no keys.
- `smoove --render <view> out.png [light] [fr] [scale=1.5] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `start`, `search`, `clips`, `clips-pictures`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`…
- `smoove --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`.
- `SMOOVE_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOVE_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOVE_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## StageFlow, Preview & Match Windows

- **StageFlow** (`core/stage.rs`, `compose/stage3d.rs`, `shell/stage.rs`) runs as an optional focus mode (independent of native `Win + Tab`). Each Windows Virtual Desktop keeps its own remembered stages and multi-app bundles; side-strip previews and 3D sideways flights render in DirectComposition without ever using `SW_HIDE` on external windows or touching fullscreen/game monitors. When StageFlow is active, `Alt + Tab` switches whole stages in MRU order.
- **Smoove Preview** (`core/preview.rs`, `platform/preview.rs`, `platform/preview_media.rs`) opens a Spacebar quick-look overlay for Explorer and supported third-party file managers. Untrusted file inspection runs in an isolated `--preview-worker` child process bound to a Job Object that exits automatically when idle.
- **Match Windows** (`platform/match_win.rs`) backs up every registry value, DWM attribute, cursor scheme, sound, and lock-screen entry before changing anything so toggling off, uninstalling, or `--restore` reverts cleanly.

## Left out on purpose

- Replacing `Win + Tab` or hooking into Explorer / games: `Win + Tab` stays 100% native Windows, and Smoove never injects code into other processes or anti-cheat protected games.
