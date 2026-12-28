# Changing Smoove

Start with [docs/DESIGN.md](docs/DESIGN.md); it is short and says which rules must hold.

## Building

[Rust](https://rustup.rs) and the Visual Studio C++ build tools are all that is needed.

```
cargo build -p smooth-shell --profile fast     builds in seconds, runs like the release
target\fast\smoove.exe --try                   beside your taskbar, no keys taken
```

Please use `--try` while working. If you do hide the taskbar and something goes wrong, `smoove --restore` brings it back.

## Before you send a change

```
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

- Logic belongs in `core`, with a test. A bug that can be tested gets a test that failed before the fix.
- A change to a view comes with a picture: `smoove --render home out.png`, dark and light, and once with `fr`, since French texts are longer.
- Nothing may run while nothing happens. After a change to timers or animations, look at the processor time of an idle copy.
- Anything near the taskbar must survive `taskkill /F` at any moment.
- `unsafe` stays in `platform`, `compose` and the few window files of `shell`, close to the call that needs it.
- Texts of the interface go through `tr("…")`. English is the key; French is in `crates/core/src/fr.txt`, one line each. Another language is
  one more such file.
- New dependencies need a reason. There are few on purpose.

## Making a release

1. Write a section `## x.y.z` at the top of [CHANGELOG.md](CHANGELOG.md). It is the text of the release and what people read before they update.
   Use headings, lists and plain sentences; the program shows nothing else.
2. Set the same version in `Cargo.toml`, and run `cargo check` so that `Cargo.lock` follows.
3. Commit, then `git tag vx.y.z` and `git push origin main vx.y.z`.

[The workflow](.github/workflows/release.yml) compares the three, tests, builds and publishes. Every copy of Smoove hears of it within six hours,
so try the build before the tag. One like 0.4.0 is announced with a notification. One that only raises the last number, like 0.3.2, is not: it installs
itself quietly, unless small fixes are switched off. To take a release back, delete it on GitHub and publish a higher number: nobody goes back to a lower one.

## Making a soft patch

A soft patch is a small fix that nobody should have to wait for. It goes to everybody who has that version, by itself, so it is for fixes only:
nothing new, nothing that looks different, no new settings.

1. Branch off the newest soft patch of that version, or its release: `git switch -c softpatch/0.3.1-1 v0.3.1`. Fix it there and leave the version alone.
2. Bring the fix to `main` as well, with an entry `## 0.3.1+1` in [SOFTPATCHES.md](SOFTPATCHES.md): what was wrong, in a list, in plain words.
3. Try it: `SMOOVE_PATCH=1 cargo build -p smooth-shell --profile fast`.
4. `git tag softpatch-0.3.1-1` on the branch of the patch, and push that tag.

[The workflow](.github/workflows/softpatch.yml) refuses a patch that is not on the list, not built on the release, or not newer than the last one. The
program ends up on the branch `softpatches`, and copies of that version take it within six hours. One that does not start is taken back by itself. To
take one back that starts but is wrong, publish the next number.

## Reporting a problem

Say which build of Windows you have (`winver`), how many screens and at what scaling, and whether it also happens with `--try`. If Smoove ended by itself,
add `%LOCALAPPDATA%\Smoove\crash.txt`.

## Licence

Contributions to `motion`, `shapes` and `compose` are under MIT or Apache-2.0, at the choice of whoever uses them; everything else is under GPL-3.0.
