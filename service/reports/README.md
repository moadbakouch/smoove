# Where reports about bugs go

A small service for *Settings → About → Report a bug*. Anybody can send a name, a text and up to three files. Only the owner of the key can read
them, in Smoove under *Settings → Users*; the service itself knows no more than the SHA-256 of that key. It runs on the free plan of Cloudflare: the
words are in D1, the files in Workers KV.

- `node setup.mjs <path of smoove.exe>` puts it on your own account, or brings a change there. Then its address belongs into `SERVICE` in
  `crates/core/src/reports.rs`. Without one, Smoove uses the form on GitHub.
- Reports and their files are deleted after 180 days, by a look once a day. `PRIVACY.md` may promise it once this
  version of the service is online.
- `node --test` tries it out on this computer.
- The key is made by `smoove.exe --owner-key` and lies next to the settings, encrypted for your Windows user. On another computer, or if it is lost,
  run the setup there again: the new key takes the place of the old one, and the reports stay.
- Nobody can send more than five an hour, all together not more than 200 a day, and files stop at 900 MB. To count that it keeps a hash of the
  address, with a new salt every day, for one day.
