//! How much of an AI plan is used up, read from what the tools leave on this PC.
use crate::config::{Ai, Number, Seat};
use crate::date::{Date, DAY};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// What is limited, when it is not simply everything: a model, a feature.
    pub label: String,
    /// Per cent.
    pub used: f32,
    /// Unix seconds; 0 when nobody said.
    pub resets_at: i64,
    pub length: i64,
}

/// One account somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Stays the same from one reading to the next, whoever did the reading.
    pub id: String,
    pub name: String,
    /// Whose service it is; may be the same as the name.
    pub maker: String,
    pub windows: Vec<Window>,
    /// When the numbers were written, Unix seconds.
    pub seen: i64,
    /// How often a limit can still be reset by hand.
    pub spare: u32,
}

/// Something worth telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    NearlyOut,
    Fresh,
}
const NEARLY: f32 = 90.0;

/// What happened between two readings of the same limit, in per cent.
pub fn turn(was: f32, is: f32) -> Option<Turn> {
    match (was >= NEARLY, is >= NEARLY) {
        (false, true) => Some(Turn::NearlyOut),
        (true, false) if is < was / 2.0 => Some(Turn::Fresh),
        _ => None,
    }
}

impl Window {
    /// The window as of `now`: after its reset nothing is used.
    pub fn current(&self, now: i64) -> Window {
        let over = self.resets_at > 0 && now >= self.resets_at;
        Window { used: if over { 0.0 } else { self.used }, ..self.clone() }
    }
    /// How much of its time has gone by, 0–1.
    pub fn gone(&self, now: i64) -> Option<f32> {
        let left = self.resets_at - now;
        (self.length > 0 && left > 0 && left <= self.length).then_some(1.0 - left as f32 / self.length as f32)
    }
    /// In how many seconds it will be used up, if things go on like this and that is before the reset.
    pub fn runs_out(&self, now: i64) -> Option<i64> {
        let left = self.resets_at - now;
        let gone = self.length - left;
        // The first moments of a window say little about the rest.
        if left <= 0 || gone <= self.length / 20 || self.used <= 1.0 {
            return None;
        }
        let empty = ((100.0 - self.used) * gone as f32 / self.used) as i64;
        (empty < left).then_some(empty.max(0))
    }
}

impl Plan {
    /// The one number that stands for the whole plan.
    pub fn main(&self, which: Number, now: i64) -> Option<Window> {
        // A limit on everything says more than one on a single model.
        let whole: Vec<_> = self.windows.iter().filter(|w| w.label.is_empty()).collect();
        let from = if whole.is_empty() { self.windows.iter().collect() } else { whole };
        let from = from.into_iter().map(|w| w.current(now));
        match which {
            Number::Fullest => from.max_by(|a, b| a.used.total_cmp(&b.used)),
            Number::Session => from.min_by_key(|w| if w.length == 0 { i64::MAX } else { w.length }),
            Number::Week => from.min_by_key(|w| (w.length - 7 * DAY).abs()),
        }
    }
}

/// Where each account is shown. Unless told otherwise, the first account of each enabled service
/// (Claude, Antigravity/Gemini, Codex, and custom sources) is shown on the bar.
pub fn seats(cfg: &Ai, plans: &[Plan]) -> Vec<Seat> {
    let mut makers: Vec<&str> = vec![];
    plans
        .iter()
        .map(|p| {
            let first = !makers.contains(&p.maker.as_str());
            if first {
                makers.push(&p.maker);
            }
            cfg.accounts.get(&p.id).copied().unwrap_or(if first { Seat::Bar } else { Seat::Panel })
        })
        .collect()
}

/// The same account can be read in more than one way: keep the newest numbers, in the order of first sight.
pub fn merge(all: Vec<Plan>) -> Vec<Plan> {
    let mut out: Vec<Plan> = vec![];
    for p in all {
        match out.iter_mut().find(|o| o.id == p.id) {
            Some(o) if p.seen > o.seen => *o = p,
            Some(_) => {}
            None => out.push(p),
        }
    }
    out
}

fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| v.get(k)).and_then(|x| x.as_f64().or_else(|| x.as_str()?.parse().ok())).filter(|v| v.is_finite())
}
/// Whole seconds, within reason: what is read may be anything.
fn secs(n: f64) -> i64 {
    n.clamp(0.0, 1e11) as i64
}
fn length(minutes: Option<f64>) -> i64 {
    secs(minutes.unwrap_or(0.0) * 60.0)
}
/// A moment as Unix seconds, or written out: `2026-12-26T17:50:51.000Z`.
fn moment(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        // Some count in thousandths.
        return Some(secs(if n > 1e11 { n / 1000.0 } else { n }));
    }
    let s = v.as_str()?;
    let day = Date::parse(s.get(..10)?)?;
    let part = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let mut t = day.days() * DAY;
    if s.len() > 10 {
        t += part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19).unwrap_or(0);
    }
    // `+02:00` at the end.
    let zone = s.len().checked_sub(6).and_then(|i| s.get(i..)).filter(|z| s.len() > 19 && z.starts_with(['+', '-']) && z.as_bytes()[3] == b':');
    if let Some(z) = zone {
        let away = z.get(1..3)?.parse::<i64>().ok()? * 3600 + z.get(4..6)?.parse::<i64>().ok()? * 60;
        t -= if z.starts_with('-') { -away } else { away };
    }
    Some(t)
}

/// What Claude Code passes to a status line command on stdin.
pub fn claude(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = v.get("rate_limits")?;
    let win = |k: &str, length: i64| {
        let w = limits.get(k)?;
        let used = (num(w, &["used_percentage"])? as f32).clamp(0.0, 100.0);
        let resets_at = w.get("resets_at").and_then(moment).unwrap_or(0);
        Some(Window { label: String::new(), used, resets_at, length })
    };
    let windows: Vec<_> = [win("five_hour", 5 * 3600), win("seven_day", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

/// Live Claude / Claude Code account limits from `https://api.anthropic.com/api/oauth/usage`.
pub fn claude_oauth(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let win = |k: &str, label: &str, length: i64| {
        let w = v.get(k).filter(|x| x.is_object())?;
        let used = num(w, &["utilization", "used_percentage", "used_percent"])?.clamp(0.0, 100.0) as f32;
        let resets_at = w.get("resets_at").and_then(moment).unwrap_or(0);
        Some(Window { label: label.into(), used, resets_at, length })
    };
    let mut windows: Vec<Window> =
        [win("five_hour", "", 5 * 3600), win("seven_day", "", 7 * DAY), win("seven_day_opus", "Opus", 7 * DAY), win("seven_day_sonnet", "Sonnet", 7 * DAY)].into_iter().flatten().collect();
    if let Some(extra) = v.get("extra_usage").filter(|x| x.get("is_enabled").and_then(Value::as_bool) == Some(true)) {
        if let Some(used) = num(extra, &["utilization"]) {
            windows.push(Window { label: "Extra".into(), used: used.clamp(0.0, 100.0) as f32, resets_at: 0, length: 30 * DAY });
        }
    }
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

/// Live Codex / ChatGPT limits from `https://chatgpt.com/backend-api/wham/usage`.
pub fn codex_api(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let parse_win = |w: &Value, label: &str, default_len: i64| -> Option<Window> {
        if !w.is_object() {
            return None;
        }
        let used = num(w, &["used_percent", "usedPercent"])?.clamp(0.0, 100.0) as f32;
        let length = num(w, &["limit_window_seconds"]).map(secs).filter(|l| *l > 0).unwrap_or(default_len);
        let resets_at = w.get("reset_at").or_else(|| w.get("resets_at")).and_then(moment).or_else(|| num(w, &["reset_after_seconds", "resets_in_seconds"]).map(|s| seen + secs(s))).unwrap_or(0);
        Some(Window { label: label.into(), used, resets_at, length })
    };
    let mut windows = vec![];
    if let Some(rl) = v.get("rate_limit").filter(|x| x.is_object()) {
        if let Some(w) = rl.get("primary_window").and_then(|w| parse_win(w, "", 5 * 3600)) {
            windows.push(w);
        }
        if let Some(w) = rl.get("secondary_window").and_then(|w| parse_win(w, "", 7 * DAY)) {
            windows.push(w);
        }
    }
    if let Some(cr) = v.pointer("/code_review_rate_limit/primary_window").and_then(|w| parse_win(w, "Code review", 7 * DAY)) {
        windows.push(cr);
    }
    let spare = v.pointer("/rate_limit_reset_credits/available_count").and_then(Value::as_u64).unwrap_or(0) as u32;
    (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, spare })
}

/// Live Antigravity quota from `agy usage --json`.
pub fn antigravity(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let groups = v.pointer("/command/data/groups").or_else(|| v.get("groups"))?.as_array()?;
    let mut windows = vec![];
    for g in groups {
        let raw_name = g.get("name").and_then(Value::as_str).unwrap_or("").trim();
        let short = match raw_name {
            "Gemini Models" => "Gemini",
            "Claude and GPT models" => "Claude & GPT",
            other => other,
        };
        let Some(buckets) = g.get("buckets").and_then(Value::as_array) else { continue };
        let mut group_wins: Vec<(i64, Window)> = vec![];
        for b in buckets {
            let Some(rem) = num(b, &["remaining_fraction"]) else { continue };
            let win_kind = b.get("window").and_then(Value::as_str).unwrap_or("");
            let (len, suffix) = match win_kind {
                "5h" => (5 * 3600, "5h"),
                "weekly" => (7 * DAY, "Week"),
                _ => (0, b.get("name").and_then(Value::as_str).unwrap_or("Limit")),
            };
            let label = if short.is_empty() { suffix.to_string() } else { format!("{short} · {suffix}") };
            let used = ((1.0 - rem.clamp(0.0, 1.0)) * 100.0) as f32;
            let resets_at = b.get("reset_time").and_then(moment).unwrap_or(0);
            group_wins.push((len, Window { label, used, resets_at, length: len }));
        }
        group_wins.sort_by_key(|(len, _)| if *len == 0 { i64::MAX } else { *len });
        windows.extend(group_wins.into_iter().map(|(_, w)| w));
    }
    (!windows.is_empty()).then(|| Plan { id: "antigravity".into(), name: "Antigravity".into(), maker: "Antigravity".into(), windows, seen, spare: 0 })
}

/// The last limits recorded in a Codex session file (one JSON object per line).
pub fn codex(jsonl: &str, seen: i64) -> Option<Plan> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let limits = v.pointer("/payload/rate_limits").or_else(|| v.get("rate_limits"))?;
        let mut windows = vec![];
        for k in ["primary", "secondary"] {
            let Some(w) = limits.get(k).filter(|w| w.is_object()) else { continue };
            let Some(used) = num(w, &["used_percent", "usedPercent"]) else { continue };
            let long = num(w, &["window_minutes"]).map(|m| length(Some(m))).unwrap_or(if k == "primary" { 5 * 3600 } else { 7 * DAY });
            let resets_at =
                w.get("resets_at").or_else(|| w.get("resetsAt")).or_else(|| w.get("reset_at")).and_then(moment).or_else(|| num(w, &["resets_in_seconds"]).map(|t| seen + secs(t))).unwrap_or(0);
            windows.push(Window { label: String::new(), used: (used as f32).clamp(0.0, 100.0), resets_at, length: long });
        }
        (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, spare: 0 })
    })
}

/// Numbers somebody writes down for us: one account, a list of them, or `{"accounts": […]}`.
/// `{"name": "…", "windows": [{"label": "…", "used": 42, "of": 100, "resets_at": …, "minutes": 10080}]}`
pub fn own(json: &str, from: &str, seen: i64) -> Vec<Plan> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let list = match v.get("accounts").unwrap_or(&v) {
        Value::Array(a) => a.clone(),
        one => vec![one.clone()],
    };
    let plan = |v: &Value| {
        let name = v.get("name")?.as_str()?.to_string();
        let one = |w: &Value| {
            let of = num(w, &["of"]).filter(|o| *o > 0.0).unwrap_or(100.0);
            Some(Window {
                label: w.get("label").and_then(Value::as_str).unwrap_or_default().into(),
                used: (num(w, &["used"])? / of * 100.0).clamp(0.0, 100.0) as f32,
                resets_at: w.get("resets_at").and_then(moment).unwrap_or(0),
                length: length(num(w, &["minutes"])),
            })
        };
        let windows: Vec<_> = v.get("windows")?.as_array()?.iter().filter_map(one).collect();
        let seen = v.get("seen").and_then(moment).unwrap_or(seen);
        (!windows.is_empty()).then(|| Plan { id: format!("{from}#{name}"), maker: name.clone(), name, windows, seen, spare: 0 })
    };
    list.iter().filter_map(plan).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(used: f32, resets_at: i64, length: i64) -> Window {
        Window { label: String::new(), used, resets_at, length }
    }
    #[test]
    fn reads_claude() {
        let p = claude(r#"{"model":{},"rate_limits":{"five_hour":{"used_percentage":34,"resets_at":1000},"seven_day":{"used_percentage":58.5,"resets_at":2000}}}"#, 5).unwrap();
        assert_eq!(p.windows, [win(34.0, 1000, 18000), win(58.5, 2000, 7 * DAY)]);
        assert_eq!(claude(r#"{"rate_limits":{}}"#, 0), None);
        assert_eq!(claude("nope", 0), None);
    }
    #[test]
    fn reads_claude_oauth_codex_api_and_antigravity() {
        let c = claude_oauth(
            r#"{"five_hour":{"utilization":28.5,"resets_at":"1970-01-01T05:00:00.000000+00:00"},"seven_day":{"utilization":64,"resets_at":"1970-01-08T00:00:00Z"},"seven_day_opus":{"utilization":12,"resets_at":"1970-01-08T00:00:00Z"},"seven_day_sonnet":null}"#,
            100,
        )
        .unwrap();
        assert_eq!(c.id, "claude");
        assert_eq!(c.windows.len(), 3);
        assert_eq!(c.windows[0], win(28.5, 18000, 18000));
        assert_eq!(c.windows[1], win(64.0, 7 * DAY, 7 * DAY));
        assert_eq!(c.windows[2].label, "Opus");

        let x = codex_api(
            r#"{"plan_type":"free","rate_limit":{"primary_window":{"used_percent":2,"limit_window_seconds":2592000,"reset_after_seconds":2434200,"reset_at":1800984818},"secondary_window":null},"rate_limit_reset_credits":{"available_count":2}}"#,
            500,
        )
        .unwrap();
        assert_eq!((x.id.as_str(), x.spare, x.windows.len()), ("codex", 2, 1));
        assert_eq!(x.windows[0], win(2.0, 1_800_984_818, 2_592_000));

        let a = antigravity(
            r#"{"command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"weekly","remaining_fraction":0.4,"reset_time":"1970-01-08T00:00:00Z"},{"window":"5h","remaining_fraction":0.25,"reset_time":"1970-01-01T05:00:00Z"}]},{"name":"Claude and GPT models","buckets":[{"window":"5h","remaining_fraction":1.0}]}]}}}"#,
            200,
        )
        .unwrap();
        assert_eq!((a.id.as_str(), a.maker.as_str(), a.windows.len()), ("antigravity", "Antigravity", 3));
        assert_eq!((a.windows[0].label.as_str(), a.windows[0].used.round()), ("Gemini · 5h", 75.0));
        assert_eq!((a.windows[1].label.as_str(), a.windows[1].used.round()), ("Gemini · Week", 60.0));
        assert_eq!((a.windows[2].label.as_str(), a.windows[2].used.round()), ("Claude & GPT · 5h", 0.0));
    }
    #[test]
    fn reads_the_last_codex_line() {
        let f = "{\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"primary\":{\"used_percent\":10.0,\"window_minutes\":300,\"resets_at\":50}}}}\n{\"x\":1}\n{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":46.0,\"window_minutes\":300,\"resets_at\":99},\"secondary\":{\"used_percent\":61.0,\"window_minutes\":10080,\"resets_in_seconds\":10}}}}\nbroken rate_limits";
        assert_eq!(codex(f, 100).unwrap().windows, [win(46.0, 99, 18000), win(61.0, 110, 7 * DAY)]);
    }
    #[test]
    fn reads_what_people_write() {
        let p = own(r#"[{"name":"Budget","windows":[{"label":"Tokens","used":5,"of":20,"resets_at":"1970-01-02","minutes":60}]},{"name":"empty","windows":[]},7]"#, "f", 9);
        assert_eq!((p.len(), p[0].id.as_str(), p[0].windows[0].used, p[0].windows[0].resets_at, p[0].seen), (1, "f#Budget", 25.0, DAY, 9));
        assert_eq!(own(r#"{"accounts":[{"name":"A","windows":[{"used":300}]}]}"#, "f", 0)[0].windows[0].used, 100.0);
        assert!(own("{", "f", 0).is_empty() && own("{}", "f", 0).is_empty());
    }
    #[test]
    fn knows_moments() {
        let m = |s: &str| moment(&Value::String(s.into()));
        assert_eq!(m("1970-01-01T02:00:00+02:00"), Some(0));
        assert_eq!(m("1970-01-01T00:00:05.250Z"), Some(5));
        assert_eq!(moment(&serde_json::json!(1_700_000_000_000i64)), Some(1_700_000_000));
        assert_eq!((m("soon"), m("1970-01-01T"), m("ąęśćżźółnń")), (None, None, None));
    }
    #[test]
    fn the_newest_reading_counts() {
        let p = |id: &str, seen| Plan { id: id.into(), seen, ..Default::default() };
        let m = merge(vec![p("a", 1), p("b", 5), p("a", 3), p("b", 2)]);
        assert_eq!(m.iter().map(|p| (p.id.as_str(), p.seen)).collect::<Vec<_>>(), [("a", 3), ("b", 5)]);
    }
    #[test]
    fn one_account_of_each_service_is_on_the_bar() {
        let p = |id: &str, maker: &str| Plan { id: id.into(), maker: maker.into(), ..Default::default() };
        let all = [p("a", "A"), p("a2", "A"), p("b", "B"), p("c", "C"), p("d", "D")];
        let mut cfg = Ai::default();
        assert_eq!(seats(&cfg, &all), [Seat::Bar, Seat::Panel, Seat::Bar, Seat::Bar, Seat::Bar]);
        cfg.accounts = [("a".to_string(), Seat::Hidden), ("a2".to_string(), Seat::Bar)].into();
        assert_eq!(seats(&cfg, &all)[..2], [Seat::Hidden, Seat::Bar]);
    }
    #[test]
    fn predicts() {
        let w = win(80.0, 18000, 18000);
        assert!(w.runs_out(9000).is_some_and(|s| (s - 2250).abs() < 3));
        assert_eq!((w.current(18000).used, win(80.0, 0, 0).current(5).used), (0.0, 80.0));
        assert_eq!((w.gone(9000), w.gone(-1), w.gone(18000)), (Some(0.5), None, None));
        assert_eq!((win(30.0, 7 * DAY, 7 * DAY).runs_out(5 * DAY), win(9.0, 18000, 18000).runs_out(10), win(50.0, 0, 0).runs_out(5)), (None, None, None));
    }
    #[test]
    fn codex_keeps_usage_without_reset_time() {
        let older = r#"{"payload":{"rate_limits":{"primary":{"used_percent":12,"resets_at":400},"secondary":{"used_percent":22,"resets_at":800}}}}"#;
        let latest = r#"{"payload":{"rate_limits":{"primary":{"used_percent":91,"window_minutes":300,"resets_at":null},"secondary":{"used_percent":53,"window_minutes":10080,"resets_at":900}}}}"#;
        let plan = codex(&format!("{older}\n{latest}"), 100).unwrap();
        assert_eq!(plan.windows, [win(91.0, 0, 18000), win(53.0, 900, 7 * DAY)]);
        assert_eq!(plan.windows[0].current(1000).used, 91.0);
        assert_eq!(plan.windows[0].runs_out(100), None);
    }
    #[test]
    fn says_it_once() {
        assert_eq!([turn(89.0, 91.0), turn(91.0, 95.0), turn(95.0, 89.0), turn(95.0, 0.0), turn(0.0, 10.0)], [Some(Turn::NearlyOut), None, None, Some(Turn::Fresh), None]);
    }
}
