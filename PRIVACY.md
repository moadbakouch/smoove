# Privacy

Version 1, 28 December 2026

Smoove works on your PC. There is no account, no advertising and no tracking, and nothing is sold. This page says what Smoove keeps, what leaves your PC and when, and how to switch it off or delete it.

## What stays on your PC

Everything Smoove remembers is in one folder, `%LOCALAPPDATA%\Smoove`. *Settings → Privacy* opens it, and deletes what is in it.

- **Settings** (`config.toml`): what you chose, with your name, your town and the addresses of your calendars if you gave them. Kept until you reset them.
- **To-dos and events** (`todos.json`, `events.json`): what you wrote. Kept until you delete it.
- **Clipboard history** (`stash.json` and the folder `stash`): the last 150 texts and files and the last 60 pictures that you copied, and what you pinned. What password managers mark as secret is never kept, and login codes only if you pin them. You can switch it off.
- **File Shelf** (`shelf.json`): the paths of files, and the links and texts, that you drop onto Smoove's Shelf so you can drag them out later. What exists only inside another program, such as a picture from a browser or an attachment of a mail, is saved in the folder `shelf` next to it. Kept locally until you remove or clear them; saved copies then go to the Recycle Bin.
- **Notifications** (`notes.json`): the last 200 that apps showed you, for the notification centre. Kept until you clear them.
- **Screen time** (`screen.json`): how long you used which app, for about two months.
- **Questions to an AI** (`talks.json`): the last 60 conversations. You can switch it off.
- **Workspaces, StageFlow sizes and app folders** (`spaces.json`, `stage_sizes.json`, `folders.json`): which apps and windows belong together, remembered StageFlow window sizes if you turn that on, and the titles of the windows. Kept until you delete them.
- **Timers** (`timer.json`, `shutdown.json`): what is running right now.
- **Lists that save time** (`folder_index.json`, `ai-models.json`, `run.json`, `emoji.json`): programs on this PC, the models of your AI programs, the history of *Run* (`Win + R`), and your recent emoji. They stay on this PC and are cleared by *Delete what is saved*.
- **Limits of your AI plans** (`claude.json`, `claude-line.txt`): how much is used up, as Claude Code tells it, only if you switch that on.
- **What Smoove changed in Windows** (`taskbar.txt`, `windows.json`, `match_windows.json`, `cursors`, `sounds`, `lockscreen.bmp`, `folder-accent.ico`): how the taskbar and matched Windows settings were before, to put them back, plus the local cursor, sound, lock screen and folder icon files Smoove generates. If you choose a sound file of your own, a short copy of it is kept in `sounds`.
- **Notes about faults** (`crash.txt`, `winkey.txt`): where Smoove crashed last, and the last 200 times the Windows key was pressed in a game or did not arrive as it should. No other keys are written down.
- **Suggestions** (`habits.json`): how often, and on which days, you did something for which there is a quicker way. Only numbers and days, and no names of apps, files or searches. You can switch it off.
- **Updates** (`update.json`): which version ran last, which pages of the introduction you have seen, and which version of this text you accepted and when.
- **Local voice** (`voice`): optional on-device Whisper engine and speech models, downloaded only if you choose to enable local voice. Your microphone audio stays in RAM only while you speak and is never uploaded.
- **Optional tools** (`tools`, `tools/phone-mirror`, `tools/bcu`, `phone-mirror.ico`): optional local binaries (`ffmpeg`, `scrcpy`, `adb`, Bulk Crap Uninstaller) extracted or downloaded privately into `%LOCALAPPDATA%\Smoove\tools` only when you use local media conversion, Android Phone Mirroring, or Deep Uninstall.
- **Live wallpapers** (`tools/player`, `cache/films`): the video player that comes with Smoove, unpacked when you first use a video as wallpaper, and small pictures of your videos for the list. Your videos are only read, never copied or sent anywhere.
- **Fans** (`fans.json`): how fast you want which fan to turn, for the small program that does it. It stays on this PC. An empty file `fans-held` only says that a fan was changed, so that the next start can check it was given back.
- **VPN tunnels** (`tunnels`): copies of the WireGuard files you add to the VPN pill, with the keys in them. They stay on this PC. While one of them is connected, a copy lies in `Program Files\Smoove tunnels`, which only administrators can open.
- **SmooveDrop & Admin Helper** (`smoovedrop.pem`, `admin-req.json`, `admin-res.json`): your local self-signed TLS certificate for LAN transfers, and temporary local handoff files used only while the optional one-time Admin Helper runs an allowlisted action.

What you type into the search is never written to disk, unless you ask an AI with it.

Recent files and tasks shown in the menu of an app are read from Windows on the spot, are never stored or sent, and never go into a bug report.

*Smoove Preview* reads files locally in an isolated helper process only while you preview them, never uploads anything, and never downloads cloud-only files without asking.

## What can leave your PC, and when

- **Looking for updates:** Smoove asks GitHub a few times a day whether there is a new version, and fetches it there. GitHub sees your IP address, as with every visit to a website, and the version of Smoove. You can switch it off under *Settings → About*.
- **Weather, only if you set it up:** Open-Meteo gets what you type when you look for your town, and then the place of the town.
- **Calendars and pages with limits, only if you add them:** the address you entered is asked. Whoever runs it sees your IP address.
- **AI plan limits, only if enabled:** when you are signed in to Claude, Codex or Antigravity on this PC, Smoove asks their usage endpoints with your own local account to show your remaining quota.
- **Search on the web:** what you typed goes to your browser and the search engine you chose, when you press the key for it.
- **Questions to an AI, only when you send one:** the question, and what was said before it in the same conversation, go to the program you chose, such as Codex, Claude Code or Gemini, with your own account and under their terms. Smoove adds no files and nothing else about you. Ollama and LM Studio answer on this PC, and Smoove does not offer the models of Ollama that run in its cloud.
- **Local voice, only if you download the model:** Smoove downloads the open-source Whisper binary from GitHub and the chosen speech model from `huggingface.co` once into `%LOCALAPPDATA%\Smoove\voice`. Speech recognition then runs 100% offline on this PC.
- **LAN Share (Beam):** transfers stay on your local Wi-Fi/LAN using the LocalSend v2 protocol; mobile store links (`apps.apple.com`, `play.google.com`, `localsend.org`) are encoded offline into QR codes and Smoove never contacts them.
- **Your address with a VPN, only if you ask for it:** when you press *Look it up* in the VPN pill, or switch on that it happens by itself, Smoove asks `cloudflare.com` which address and country it sees. Nothing else is sent, and the answer is not saved.
- **A report about a bug, only when you press Send:** what you wrote, the files you added, your name if you gave one, and the lines under *This goes along*. More about it below.

## Reports about bugs

A report goes to the maker of Smoove and is stored at Cloudflare. Only the maker can read it. It stays there until the maker deletes it, and is deleted with its files if you ask for it.

After sending you see a number. To have the report deleted, send another one with that number in it.

Against abuse, the service keeps a code made from your IP address. The code changes every day, and old ones are deleted when the next report arrives. The address itself is not kept. Cloudflare, which runs the servers, sees it when you send.

Please check your pictures for things you do not want to show.

## Deleting everything

*Settings → Privacy → Delete what Smoove has saved* lets you choose what goes. When you uninstall Smoove, it asks whether the whole folder should go too.

## Who is responsible

Smoove is made by `moadbakouch` on GitHub. For questions, use *Report a bug* in Smoove, or the page of the project: github.com/moadbakouch/smoove.

If this text changes in what it means, Smoove shows it to you again.
