//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.

pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' | 'ľ' | 'ĺ' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ő' => 'o',
        'ř' | 'ŕ' => 'r',
        'ś' | 'š' | 'ß' | 'ș' | 'ş' => 's',
        'ť' | 'ț' | 'ţ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere.
pub fn score(query: &str, name: &str) -> Option<i32> {
    let name: Vec<char> = name.chars().collect();
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        any = true;
        let q: Vec<char> = word.chars().map(fold).collect();
        total += word_score(&q, &low, &start)?;
    }
    any.then_some(total - (low.len() as i32) / 4)
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            let s = if i == 0 && n == low.len() {
                1000
            } else if i == 0 {
                800
            } else if start(i) {
                600
            } else {
                300 - i.min(40) as i32
            };
            best = best.max(Some(s + n as i32 * 4));
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials: Vec<char> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]).collect();
    if n >= 2 && initials.starts_with(q) {
        return Some(500 + n as i32 * 4);
    }
    // Letters in order, starting at a word, without big holes.
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(200 - gaps * 15)
        })
        .max()
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => ("Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `example.com/x` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    if ["https://", "http://"].iter().any(|s| q.get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s))) {
        return (q.len() > 10).then(|| q.to_string());
    }
    let host = q.split(['/', '?', '#']).next()?;
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    let known = ["com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs"];
    (host.contains('.') && !host.starts_with('.') && !host.contains('@') && port.parse::<u16>().is_ok() && known.contains(&tld.as_str())).then(|| format!("https://{q}"))
}

/// British and American spellings of a word become the same.
fn canon(word: &str) -> String {
    let mut s: String = word.chars().map(fold).filter(|c| c.is_alphanumeric()).collect();
    if s.is_empty() {
        return s;
    }
    for (uk, us) in [
        ("colour", "color"),
        ("centre", "center"),
        ("behaviour", "behavior"),
        ("maximis", "maximiz"),
        ("minimis", "minimiz"),
        ("customis", "customiz"),
        ("organis", "organiz"),
        ("grey", "gray"),
        ("licence", "license"),
    ] {
        if s.contains(uk) {
            s = s.replace(uk, us);
        }
    }
    s
}

/// Damerau-Levenshtein distance, given up on above `max_dist`.
pub(crate) fn edit_dist(a: &[char], b: &[char], max_dist: usize) -> usize {
    let (m, n) = (a.len(), b.len());
    if m.abs_diff(n) > max_dist {
        return max_dist + 1;
    }
    let mut prev2 = vec![0usize; n + 1];
    let mut prev = (0..=n).collect::<Vec<_>>();
    let mut cur = vec![0usize; n + 1];
    for i in 1..=m {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(prev2[j - 2] + 1);
            }
            cur[j] = d;
            row_min = row_min.min(d);
        }
        if row_min > max_dist {
            return max_dist + 1;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[n]
}

fn field_word_score(q_raw: &str, q_canon: &str, text: &str) -> Option<i32> {
    if text.is_empty() {
        return None;
    }
    let mut best = score(q_raw, text);
    let q_chars: Vec<char> = q_canon.chars().collect();
    if q_chars.is_empty() {
        return best;
    }
    let text_len = text.chars().count() as i32;
    for tok in text.split(|c: char| !c.is_alphanumeric()) {
        let tc = canon(tok);
        if tc.is_empty() {
            continue;
        }
        if tc == q_canon {
            best = best.max(Some(920 - text_len / 2));
        } else if tc.starts_with(q_canon) {
            best = best.max(Some(740 + q_chars.len() as i32 * 4 - text_len / 2));
        } else if tc.contains(q_canon) && q_chars.len() >= 3 {
            best = best.max(Some(340 - text_len / 2));
        } else if q_chars.len() >= 4 {
            let t_chars: Vec<char> = tc.chars().collect();
            let max_d = if q_chars.len() >= 7 { 2 } else { 1 };
            let mut d = edit_dist(&q_chars, &t_chars, max_d);
            if d > max_d && t_chars.len() > q_chars.len() {
                let prefix_len = (q_chars.len() + 1).min(t_chars.len());
                d = d.min(edit_dist(&q_chars, &t_chars[..prefix_len], max_d));
                d = d.min(edit_dist(&q_chars, &t_chars[..q_chars.len()], max_d));
            }
            if d <= max_d {
                let s = if d == 1 { 220 } else { 140 };
                best = best.max(Some(s));
            }
        }
    }
    best
}

/// How well a setting matches. Every word has to be found somewhere, small typos allowed.
pub fn settings_score(query: &str, title: &str, sub: &str, section: &str, page: &str, keywords: &str) -> Option<i32> {
    let mut total = 0i32;
    let mut words = 0i32;
    for word in query.split_whitespace() {
        let qc = canon(word);
        if qc.is_empty() {
            continue;
        }
        words += 1;
        let t = field_word_score(word, &qc, title).map(|s| s + 420);
        let s = field_word_score(word, &qc, sub).map(|s| s + 190);
        let sec = field_word_score(word, &qc, section).map(|s| s + 160);
        let p = field_word_score(word, &qc, page).map(|s| s + 150);
        let k = field_word_score(word, &qc, keywords).map(|s| s + 110);
        let best = [t, s, sec, p, k].into_iter().flatten().max()?;
        total += best;
    }
    if words == 0 {
        return None;
    }
    if words > 1 && score(query, title).is_some() {
        total += 300;
    }
    Some(total)
}

/// Complete the search box text from the selected prediction when pressing `Tab`.
/// For slash AI commands (`/ol` → `/ollama `, `/ollama` → `/ollama `), appends a trailing space so the user
/// can type their question right away without ever overwriting an already-typed question.
/// Returns `None` when the text already matches the prediction or the hit is only the fallback web search.
pub fn tab_complete(query: &str, hit_title: &str, is_ai: bool, is_web_fallback: bool) -> Option<String> {
    if is_web_fallback {
        return None;
    }
    let title = hit_title.trim();
    if title.is_empty() {
        return None;
    }
    if title.starts_with('/') {
        let trimmed = query.trim_start();
        let rest = trimmed.split_once(char::is_whitespace).map_or("", |(_, r)| r.trim_start());
        let next = if rest.is_empty() { format!("{title} ") } else { format!("{title} {rest}") };
        return (query != next).then_some(next);
    }
    if is_ai {
        let trimmed = query.trim_start();
        if trimmed.starts_with(['/', '／']) && !trimmed.contains(char::is_whitespace) {
            return Some(format!("{trimmed} "));
        }
        return None;
    }
    if query.trim().eq_ignore_ascii_case(title) {
        return None;
    }
    Some(title.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn accents_need_not_be_typed() {
        for (typed, name) in
            [("priklad", "Příklad"), ("tazky", "Ťažký"), ("dabel", "Ďábel"), ("lubica", "Ľubica"), ("erzsebet furdo", "Erzsébet Fürdő"), ("stiri tari", "Știri Țări"), ("dorde", "Đorđe")]
        {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        assert_eq!(as_url("hello world.com"), None);
        for q in ["GITHUB.COM", "example.com:8443/x", "example.com?q=a.b", "example.com#top"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        assert_eq!(as_url("HTTPS://Example.com").as_deref(), Some("HTTPS://Example.com"));
        for q in ["ola@example.com", "example.com:x", "example.com:", "example.com:99999", "notes.txt?a.com", ".com:80", "https://"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
    #[test]
    fn settings_smart_search_handles_synonyms_spelling_and_typos() {
        let primary = settings_score("color", "Primary colour", "Automatic follows the wallpaper", "Colours", "Appearance", "accent hex picker");
        assert!(primary.is_some());
        let typo = settings_score("voluem mixer", "Scroll apps to adjust volume", "Scroll over a running app icon on the bar to mix its volume", "App icons", "Bar", "audio sound mixer wheel");
        assert!(typo.is_some());
        let multi = settings_score("top right notif", "Show banners", "", "Delivery", "Notifications", "top right macos toast popup");
        assert!(multi.is_some());
        let title_hit = settings_score("theme", "Theme", "", "Theme & Surface", "Appearance", "dark light mode").unwrap();
        let kw_hit = settings_score("theme", "Secondary colour", "Automatic follows the theme", "Colours", "Appearance", "glass tint").unwrap();
        assert!(title_hit > kw_hit);
        assert_eq!(settings_score("zzzzzz", "Theme", "", "Theme & Surface", "Appearance", "dark light"), None);
    }
    #[test]
    fn tab_complete_expands_ai_commands_and_apps() {
        assert_eq!(tab_complete("/ol", "/ollama", true, false).as_deref(), Some("/ollama "));
        assert_eq!(tab_complete("/ollama", "Ask Ollama", true, false).as_deref(), Some("/ollama "));
        assert_eq!(tab_complete("/ollama ", "Ask Ollama", true, false), None);
        assert_eq!(tab_complete("/ollama what is rust", "what is rust", true, false), None);
        assert_eq!(tab_complete("/g how are you", "/gemma4", true, false).as_deref(), Some("/gemma4 how are you"));
        assert_eq!(tab_complete("disc", "Discord", false, false).as_deref(), Some("Discord"));
        assert_eq!(tab_complete("Discord", "Discord", false, false), None);
        assert_eq!(tab_complete("hello", "hello", false, true), None);
    }
}
