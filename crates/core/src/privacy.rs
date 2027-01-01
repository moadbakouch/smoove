//! What Smoove keeps and what leaves the PC, in words. There is one text: the files next to the README, which the program shows too.

/// Goes up when the text changes in what it means, not for a comma. Everybody is asked again then.
pub const VERSION: u32 = 1;
const EN: &str = include_str!("../../../PRIVACY.md");
const FR: &str = include_str!("../../../PRIVACY.fr.md");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Head,
    Text,
    Item,
}
/// The text without its title, one paragraph after the other.
pub fn text(french: bool) -> Vec<(Kind, String)> {
    let all = if french { FR } else { EN };
    let line = |l: &str| {
        let l = l.trim();
        let (kind, rest) = match (l.strip_prefix("## "), l.strip_prefix("- ")) {
            (Some(r), _) => (Kind::Head, r),
            (_, Some(r)) => (Kind::Item, r),
            _ => (Kind::Text, l),
        };
        // Marks for pages that can show them.
        (kind, rest.replace("**", "").replace(['`', '*'], ""))
    };
    all.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("# ")).map(line).collect()
}

/// The libraries in the program, by licence. All of them go together with the GPL.
pub const LIBRARIES: [(&str, &str); 9] = [
    (
        "MIT / Apache-2.0",
        "adler2, arbitrary, base64, bumpalo, cc, cfg-if, crc32fast, crossbeam-utils, deranged, derive_arbitrary, equivalent, find-msvc-tools, flate2, futures-core, futures-task, futures-util, getrandom, hashbrown, indexmap, itoa, js-sys, libc, log, miniz_oxide, num-conv, once_cell, pin-project-lite, powerfmt, proc-macro2, quote, rcgen, rustls-pki-types, rustversion, serde, serde_core, serde_derive, serde_json, serde_spanned, shlex, syn, time, time-core, toml, toml_datetime, toml_parser, toml_writer, unicode-ident, wasi, wasm-bindgen, wasm-bindgen-macro, wasm-bindgen-macro-support, wasm-bindgen-shared, windows, windows-collections, windows-core, windows-future, windows-implement, windows-interface, windows-link, windows-numerics, windows-result, windows-strings, windows-sys, windows-targets, windows-threading, windows_aarch64_gnullvm, windows_aarch64_msvc, windows_i686_gnu, windows_i686_gnullvm, windows_i686_msvc, windows_x86_64_gnu, windows_x86_64_gnullvm, windows_x86_64_msvc, yasna, zeroize",
    ),
    ("Apache-2.0", "lzma-rust2, sevenz-rust2, zopfli"),
    ("Apache-2.0 / ISC", "ring"),
    ("Apache-2.0 / ISC / MIT", "rustls, rustls-pemfile"),
    ("BSD-3-Clause", "subtle"),
    ("ISC", "rustls-webpki, untrusted"),
    ("MIT", "pem, simd-adler32, slab, tokio, winnow, zip, zmij"),
    ("Unlicense / MIT", "memchr"),
    ("Zlib", "foldhash"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }
    /// The code of the program, without its tests.
    fn sources() -> Vec<(String, String)> {
        fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let name = p.file_name().unwrap().to_string_lossy().into_owned();
                    // Pictures for checks, and this file itself.
                    if !["render.rs", "every_search.rs", "privacy.rs"].contains(&name.as_str()) || p.to_string_lossy().contains("platform") {
                        let t = std::fs::read_to_string(&p).unwrap();
                        out.push((name, t.split("#[cfg(test)]\nmod tests").next().unwrap().replace('\r', "")));
                    }
                }
            }
        }
        let mut v = vec![];
        for c in ["core", "platform", "shell"] {
            walk(&root().join("crates").join(c).join("src"), &mut v);
        }
        assert!(v.len() > 60);
        v
    }
    /// People read those as written by a machine. A comma, a colon or two sentences do as well.
    #[test]
    fn nothing_on_screen_has_a_long_dash() {
        for l in include_str!("fr.txt").lines() {
            assert!(!l.contains('—'), "{l}");
        }
        // Here it is looked for in the titles of other programs, or is a letter to choose.
        let may = ["downloads.rs", "emoji.rs", "preview.rs"];
        for (name, text) in sources().into_iter().filter(|s| !may.contains(&s.0.as_str())) {
            for l in text.lines() {
                let code = l.split("//").next().unwrap_or(l);
                assert!(!code.contains('—') && !code.contains(r"\u{2014}"), "{name}: {l}");
            }
        }
    }
    #[test]
    fn both_languages_say_the_same() {
        let (en, fr) = (text(false), text(true));
        let kinds = |v: &[(Kind, String)]| v.iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(kinds(&en), kinds(&fr));
        assert!(en.len() > 30 && en.iter().chain(&fr).all(|x| !x.1.contains(['*', '`', '#'])));
        for (t, v) in [(&en, "Version"), (&fr, "Version")] {
            assert!(t[0].1.starts_with(&format!("{v} {VERSION},")), "{}", t[0].1);
        }
        // Names of files, addresses and numbers are the same in both.
        let marks = |s: &str| {
            let mut v: Vec<String> = s
                .split(|c: char| !(c.is_alphanumeric() || ".-/%\\".contains(c)))
                .filter(|w| w.trim_matches('.').contains(['.', '\\']) || w.bytes().all(|b| b.is_ascii_digit()) && !w.is_empty())
                .map(|w| w.trim_matches('.').to_string())
                .collect();
            v.sort();
            v
        };
        for (a, b) in en.iter().zip(&fr) {
            assert_eq!(marks(&a.1), marks(&b.1), "{}", a.1);
        }
    }
    /// Whoever adds an address that something is sent to has to say so in the text, or here why it is none.
    #[test]
    fn every_address_is_in_the_text() {
        let known = [
            ("api.github.com", "GitHub"),
            ("github.com", "GitHub"),
            ("raw.githubusercontent.com", "GitHub"),
            ("api.open-meteo.com", "Open-Meteo"),
            ("geocoding-api.open-meteo.com", "Open-Meteo"),
            ("smoove-reports.lucidlucid.workers.dev", "Cloudflare"),
            ("www.cloudflare.com", "VPN pill"),
            ("www.wireguard.com", "your browser"),
            ("localhost", "answer on this PC"),
            ("127.0.0.1", "answer on this PC"),
            // Opened in the browser: what is searched for, and where to get an AI.
            ("www.google.com", "your browser"),
            ("www.bing.com", "your browser"),
            ("duckduckgo.com", "your browser"),
            ("search.brave.com", "your browser"),
            ("www.youtube.com", "your browser"),
            ("en.wikipedia.org", "your browser"),
            ("stackoverflow.com", "your browser"),
            ("crates.io", "your browser"),
            ("developers.openai.com", "your browser"),
            ("claude.com", "your browser"),
            ("antigravity.google", "your browser"),
            ("ollama.com", "your browser"),
            ("lmstudio.ai", "your browser"),
            ("open.spotify.com", "your browser"),
            ("www.reddit.com", "your browser"),
            // Live AI plan limits, only when enabled with your own local account.
            ("api.anthropic.com", "AI plan limits"),
            ("chatgpt.com", "AI plan limits"),
            // Official CLI installer scripts run only when the user clicks Install & sign in.
            ("claude.ai", "Claude Code"),
            // Optional on-device Whisper speech model, downloaded only when the user enables Local voice.
            ("huggingface.co", "Local voice"),
            // Offline mobile store QR links for LAN Share (LocalSend v2 compatible; never contacted by Smoove).
            ("apps.apple.com", "LAN Share"),
            ("play.google.com", "LAN Share"),
            ("localsend.org", "LAN Share"),
            // The name of a format, not a place.
            ("www.microsoft.com", ""),
            ("schemas.microsoft.com", ""),
        ];
        let words = text(false).into_iter().map(|x| x.1).collect::<Vec<_>>().join("\n");
        let mut seen = 0;
        for (file, code) in sources() {
            for l in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for (i, _) in l.match_indices("http://").chain(l.match_indices("https://")) {
                    let host: String = l[i..].split("//").nth(1).unwrap_or("").chars().take_while(|c| c.is_alphanumeric() || ".-".contains(*c)).collect();
                    // `https://` alone, or with a place that is filled in, is no address yet.
                    if host.is_empty() || host.ends_with("example") || host.starts_with("example") {
                        continue;
                    }
                    seen += 1;
                    let Some(k) = known.iter().find(|k| k.0 == host) else { panic!("{file}: {host} is not in PRIVACY.md\n{l}") };
                    assert!(words.contains(k.1), "{host}: {:?} is missing", k.1);
                }
            }
        }
        assert!(seen > 15, "{seen}");
    }
    #[test]
    fn every_file_is_in_the_text() {
        // Only written while Smoove is being tested; the key of the maker; what the AI programs are told not to do;
        // and files that lie elsewhere.
        let others = ["forward.txt", "opened.txt", "desktop.txt", "recycled.txt", "session.txt", "owner.key", "ask", "settings.json", "layers.json", "shot.png", "smoove.exe"];
        let words = text(false).into_iter().map(|x| x.1).collect::<Vec<_>>().join("\n");
        let mut seen = 0;
        for (file, code) in sources() {
            for start in ["file(\"", "data_dir().join(\"", "home.join(\""] {
                for (i, _) in code.match_indices(start) {
                    if start == "file(\"" && code[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let name = code[i + start.len()..].split('"').next().unwrap();
                    seen += 1;
                    assert!(others.contains(&name) || words.contains(name), "{file}: {name} is not in PRIVACY.md");
                }
            }
        }
        assert!(seen > 20, "{seen}");
    }
    #[test]
    fn it_names_nobody_and_gives_no_address() {
        for t in [EN, FR] {
            assert!(!t.contains('@') && !t.contains("Users\\"));
        }
    }
    #[test]
    fn every_library_is_listed() {
        let lock = std::fs::read_to_string(root().join("Cargo.lock")).unwrap();
        let mut there: Vec<&str> =
            lock.lines().filter_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"')).filter(|n| !n.starts_with("smooth-") && !["version_check", "winresource"].contains(n)).collect();
        // Two of them only help to build it.
        there.dedup();
        let mut said: Vec<&str> = LIBRARIES.iter().flat_map(|l| l.1.split(", ")).collect();
        said.sort_unstable();
        assert_eq!(there, said);
    }
}
