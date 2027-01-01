//! Temperatures and fans: how fast a fan shall turn, and when nobody may slow it down any more. Nothing in here touches a
//! fan; the program that does asks [`decide`] every time.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// What the maker of the fan wants.
    #[default]
    Auto,
    Silent,
    Balanced,
    Fast,
    Max,
    /// Always the same.
    Manual,
    /// A curve somebody drew.
    Curve,
}
/// `(°C, %)`, warmer and warmer.
pub type Curve = [(u8, u8); 4];
/// The temperatures a point of a curve can have.
pub const HEAT: (u8, u8) = (30, 90);
/// Nobody gets a fan that is slower than this, whatever the fan itself allows. Cards know their own limit too.
pub const SLOWEST: u8 = 20;
/// The fans of a board do not: many stop somewhere around 20 %.
pub const SLOWEST_BOARD: u8 = 40;
/// A pump that hardly turns cools nothing at all.
pub const SLOWEST_PUMP: u8 = 60;
/// From here on the fan turns as fast as it can: the least, the most, and as it comes.
pub const GUARD: (u8, u8, u8) = (75, 90, 85);
/// So far below the temperature a card slows itself down for. At that one it would stay for hours, hot and quiet.
const BEFORE_TARGET: f32 = 3.0;
/// How much cooler it has to be before the fan may be slower again.
const RELIEF: f32 = 8.0;

impl Preset {
    pub const SHOWN: [Self; 5] = [Self::Auto, Self::Silent, Self::Balanced, Self::Fast, Self::Max];
    pub fn curve(self) -> Option<Curve> {
        Some(match self {
            Self::Silent => [(50, 30), (65, 42), (75, 62), (85, 100)],
            Self::Balanced => [(45, 32), (65, 55), (75, 80), (85, 100)],
            Self::Fast => [(40, 50), (60, 68), (70, 85), (80, 100)],
            Self::Max => [(30, 100); 4],
            _ => return None,
        })
    }
}

/// What somebody wants of one fan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub preset: Preset,
    pub percent: u8,
    pub curve: Curve,
}
impl Default for Rule {
    fn default() -> Self {
        Self { id: String::new(), preset: Preset::Auto, percent: 50, curve: [(45, 30), (65, 55), (75, 80), (85, 100)] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FanCfg {
    /// The warning was read.
    pub accepted: bool,
    /// On which PC that was. The fans of another one are other fans.
    pub pc: String,
    pub rules: Vec<Rule>,
    /// Full speed from this temperature on.
    pub guard: u8,
    /// Say so when it gets too hot.
    pub warn: bool,
    pub warn_cpu: u8,
    pub warn_gpu: u8,
}
impl Default for FanCfg {
    fn default() -> Self {
        Self { accepted: false, pc: String::new(), rules: vec![], guard: GUARD.2, warn: false, warn_cpu: 90, warn_gpu: 84 }
    }
}
impl FanCfg {
    pub const WARN: (u8, u8) = (60, 100);
    pub fn rule(&self, id: &str) -> Rule {
        self.rules.iter().find(|r| r.id == id).cloned().unwrap_or_else(|| Rule { id: id.into(), ..Rule::default() })
    }
    pub fn change(&mut self, id: &str, f: impl FnOnce(&mut Rule)) {
        let mut r = self.rule(id);
        f(&mut r);
        self.rules.retain(|x| x.id != id);
        self.rules.push(r);
    }
    /// Whether anything is to be done at all.
    pub fn active(&self) -> bool {
        self.accepted && self.rules.iter().any(|r| r.preset != Preset::Auto)
    }
    pub fn repair(&mut self) {
        self.guard = self.guard.clamp(GUARD.0, GUARD.1);
        self.warn_cpu = self.warn_cpu.clamp(Self::WARN.0, Self::WARN.1);
        self.warn_gpu = self.warn_gpu.clamp(Self::WARN.0, Self::WARN.1);
        self.rules.truncate(32);
        for r in &mut self.rules {
            r.percent = r.percent.min(100);
            r.curve = tidy(r.curve);
        }
    }
}
/// Warmer never means slower, and every point comes after the one before.
pub fn tidy(mut c: Curve) -> Curve {
    for i in 0..c.len() {
        let before = if i == 0 { (HEAT.0, 0) } else { c[i - 1] };
        c[i] = (c[i].0.clamp(before.0, HEAT.1), c[i].1.clamp(before.1, 100));
    }
    c
}
/// Move one point. The others make room.
pub fn bend(mut c: Curve, at: usize, heat: Option<u8>, percent: Option<u8>) -> Curve {
    let Some(p) = c.get_mut(at) else { return c };
    *p = (heat.unwrap_or(p.0).clamp(HEAT.0, HEAT.1), percent.unwrap_or(p.1).min(100));
    let p = *p;
    for q in &mut c[..at] {
        *q = (q.0.min(p.0), q.1.min(p.1));
    }
    tidy(c)
}
/// Between two points it goes straight; outside of them it stays as it is there.
pub fn along(c: &Curve, temp: f32) -> u8 {
    if temp <= c[0].0 as f32 {
        return c[0].1;
    }
    for w in c.windows(2) {
        let (a, b) = (w[0], w[1]);
        if temp <= b.0 as f32 {
            let part = (temp - a.0 as f32) / (b.0 as f32 - a.0 as f32).max(0.1);
            return (a.1 as f32 + (b.1 as f32 - a.1 as f32) * part).round() as u8;
        }
    }
    c[3].1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// The cores of the processor.
    Cpu,
    /// The processor, but not where it is hottest.
    Outer,
    Gpu,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Heat {
    pub chip: Chip,
    pub name: String,
    pub temp: f32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fan {
    pub id: String,
    pub name: String,
    /// One for each fan that turns with it.
    pub rpm: Vec<u32>,
    pub percent: Option<u8>,
    pub min: u8,
    /// The temperature that decides about it.
    pub temp: Option<f32>,
    /// Where the chip begins to slow itself down.
    pub target: Option<f32>,
    /// Whether its speed can be set at all.
    pub obeys: bool,
    /// It does not get faster with the heat, because somebody fixed its speed.
    pub fixed: bool,
}
impl Fan {
    pub fn pump(&self) -> bool {
        pump(&self.name)
    }
    /// On the board, and not on a card.
    pub fn board(&self) -> bool {
        self.id.starts_with('/')
    }
    /// It cools the processor and nothing else.
    pub fn of_cpu(&self) -> bool {
        self.pump() || self.name.to_lowercase().contains("cpu")
    }
    /// A short name for it that stays the same when others come and go.
    pub fn key(&self) -> u32 {
        self.id.bytes().fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
    }
    pub fn slowest(&self) -> u8 {
        // Behind a place that only has a number, or the second one of the processor, there may be a pump.
        let n = self.name.to_lowercase();
        let unknown = n.starts_with("fan") || n.contains("cpu opt");
        let least = match self.board() {
            _ if self.pump() => SLOWEST_PUMP,
            true if unknown => SLOWEST_PUMP,
            true => SLOWEST_BOARD,
            false => SLOWEST,
        };
        self.min.max(least).min(100)
    }
}
fn pump(name: &str) -> bool {
    let n = name.to_lowercase();
    ["pump", "pompe", "aio", "water", "liquid", "kraken", "d5"].iter().any(|w| n.contains(w))
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub heats: Vec<Heat>,
    pub fans: Vec<Fan>,
}
impl Reading {
    /// The hottest of them.
    pub fn of(&self, chip: Chip) -> Option<f32> {
        self.heats.iter().filter(|h| h.chip == chip).map(|h| h.temp).reduce(f32::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Give it back to the card or the board.
    Auto,
    Percent(u8),
}
/// What is remembered of a fan from one time to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hold {
    last: Option<u8>,
    pub hot: bool,
}
/// How fast it shall turn now. Without a temperature nobody can look after it, so it goes back to who can.
pub fn decide(rule: &Rule, fan: &Fan, guard: u8, hold: &mut Hold) -> Order {
    let guard = guard.clamp(GUARD.0, GUARD.1) as f32;
    let guard = fan.target.map_or(guard, |t| guard.min((t - BEFORE_TARGET).max(70.0)));
    let temp = fan.temp.filter(|t| (1.0..150.0).contains(t));
    let (Some(temp), true, true) = (temp, fan.obeys, rule.preset != Preset::Auto) else {
        *hold = Hold::default();
        return Order::Auto;
    };
    hold.hot = temp >= guard || hold.hot && temp > guard - RELIEF;
    let want = match rule.preset {
        _ if hold.hot => 100,
        Preset::Manual => rule.percent,
        Preset::Curve => along(&tidy(rule.curve), temp),
        p => p.curve().map_or(100, |c| along(&c, temp)),
    }
    .clamp(fan.slowest(), 100);
    // A little cooler is no reason to change the sound.
    let want = match hold.last {
        Some(l) if want < l && l - want < 4 => l,
        _ => want,
    };
    hold.last = Some(want);
    Order::Percent(want)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// Always the same, and slow: it does not get faster when it gets warm.
    Slow,
    /// Too little when it is already hot.
    Weak,
}
pub fn risk(r: &Rule) -> Option<Risk> {
    match r.preset {
        Preset::Manual if r.percent < 50 => Some(Risk::Slow),
        Preset::Curve if along(&tidy(r.curve), 80.0) < 70 => Some(Risk::Weak),
        _ => None,
    }
}

/// What goes to the program that turns the fans.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// Somebody with more rights takes over.
    pub admin: bool,
    pub rules: Vec<Rule>,
    pub guard: u8,
}
impl Plan {
    /// It lies where every program of the user can write, so nothing in it is taken on trust.
    pub fn read(s: &str) -> Option<Self> {
        let p: Self = serde_json::from_str(s).ok()?;
        let mut c = FanCfg { rules: p.rules, guard: p.guard, ..FanCfg::default() };
        c.repair();
        Some(Self { admin: p.admin, rules: c.rules, guard: c.guard })
    }
    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }
}

/// Everything LibreHardwareMonitor tells: `data.json` of its web server.
pub fn monitor(json: &str) -> Reading {
    let mut all: Vec<(String, String, String)> = vec![];
    fn walk(v: &Value, all: &mut Vec<(String, String, String)>) {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        if !s("SensorId").is_empty() {
            all.push((s("SensorId"), s("Text"), s("Value")));
        }
        v.get("Children").and_then(Value::as_array).into_iter().flatten().for_each(|c| walk(c, all));
    }
    if let Ok(v) = serde_json::from_str::<Value>(json) {
        walk(&v, &mut all);
    }
    let number = |s: &str| s.split_whitespace().next().and_then(|n| n.replace(',', ".").parse::<f32>().ok()).filter(|n| n.is_finite());
    let degrees = |s: &str| number(s).map(|n| if s.contains("°F") { (n - 32.0) / 1.8 } else { n });
    let cpu: Vec<(&str, f32)> = all.iter().filter(|(id, ..)| id.contains("cpu/") && id.contains("/temperature/")).filter_map(|(_, t, v)| Some((t.as_str(), degrees(v)?))).collect();
    // The distance to the limit is listed among the temperatures too.
    let cpu = cpu.iter().filter(|(t, v)| !t.contains("Distance") && (1.0..150.0).contains(v)).map(|x| x.1).reduce(f32::max);
    let fans = all
        .iter()
        .filter(|(id, ..)| id.contains("/fan/") && !id.contains("gpu"))
        .filter_map(|(id, name, v)| {
            let control = id.replace("/fan/", "/control/");
            let turn = all.iter().find(|x| x.0 == control);
            let rpm = number(v)?.max(0.0) as u32;
            let called = turn.map(|t| t.1.clone()).unwrap_or_default();
            // On a few boards the speed next to a fan belongs to another one.
            let (a, b) = (name.to_lowercase(), called.to_lowercase());
            let crossed = ["cpu", "system", "chassis"].iter().any(|w| a.contains(w) != b.contains(w)) && !b.is_empty() && !b.starts_with("fan") && !a.starts_with("fan");
            // These chips do not go back to automatic when the monitor asks them to.
            let stuck = id.contains("/lpc/nct668");
            // One that stands still is there too: most boards have more places than fans, but a slow fan may stop.
            Some(Fan {
                id: control.clone(),
                name: if pump(&called) { called } else { name.clone() },
                rpm: vec![rpm],
                percent: turn.and_then(|x| number(&x.2)).map(|p| p.clamp(0.0, 100.0).round() as u8),
                min: 0,
                temp: cpu,
                obeys: turn.is_some() && cpu.is_some() && !crossed && !stuck,
                ..Fan::default()
            })
        })
        .collect();
    Reading { heats: cpu.map(|temp| Heat { chip: Chip::Cpu, name: String::new(), temp }).into_iter().collect(), fans }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fan(temp: Option<f32>) -> Fan {
        Fan { id: "a".into(), name: "GPU".into(), rpm: vec![1300], percent: Some(35), min: 30, temp, obeys: true, ..Fan::default() }
    }
    fn rule(preset: Preset) -> Rule {
        Rule { id: "a".into(), preset, percent: 5, ..Rule::default() }
    }
    #[test]
    fn curves_go_up_and_never_down() {
        for p in Preset::SHOWN.into_iter().filter_map(Preset::curve) {
            assert_eq!(tidy(p), p);
            let v: Vec<u8> = (0..120).map(|t| along(&p, t as f32)).collect();
            assert!(v.windows(2).all(|w| w[0] <= w[1]), "{v:?}");
            assert_eq!(along(&p, 88.0), 100, "every preset is at full speed when the guard would be");
        }
        assert_eq!(along(&[(45, 30), (65, 50), (75, 80), (85, 100)], 55.0), 40);
        let c = bend([(45, 30), (65, 55), (75, 80), (85, 100)], 1, Some(80), Some(20));
        assert_eq!(c, [(45, 20), (80, 20), (80, 80), (85, 100)]);
        assert_eq!(bend(c, 9, Some(1), None), c);
    }
    #[test]
    fn the_guard_wins_over_everything() {
        let (r, mut h) = (rule(Preset::Manual), Hold::default());
        // Slower than the card allows is not possible.
        assert_eq!(decide(&r, &fan(Some(50.0)), 88, &mut h), Order::Percent(30));
        assert_eq!(decide(&r, &fan(Some(88.0)), 88, &mut h), Order::Percent(100));
        assert_eq!(decide(&r, &fan(Some(82.0)), 88, &mut h), Order::Percent(100), "not before it is clearly cooler");
        assert_eq!(decide(&r, &fan(Some(79.0)), 88, &mut h), Order::Percent(30));
        // Nobody can switch it off by asking for a silly limit.
        assert_eq!(decide(&r, &fan(Some(96.0)), 255, &mut h), Order::Percent(100));
    }
    #[test]
    fn without_a_temperature_it_is_given_back() {
        for t in [None, Some(0.0), Some(f32::NAN), Some(900.0)] {
            assert_eq!(decide(&rule(Preset::Silent), &fan(t), 88, &mut Hold::default()), Order::Auto);
        }
        assert_eq!(decide(&rule(Preset::Auto), &fan(Some(95.0)), 88, &mut Hold::default()), Order::Auto);
        let stubborn = Fan { obeys: false, ..fan(Some(50.0)) };
        assert_eq!(decide(&rule(Preset::Max), &stubborn, 88, &mut Hold::default()), Order::Auto);
    }
    #[test]
    fn small_changes_are_not_heard() {
        let (r, mut h) = (rule(Preset::Balanced), Hold::default());
        let Order::Percent(a) = decide(&r, &fan(Some(60.0)), 88, &mut h) else { panic!() };
        assert_eq!(decide(&r, &fan(Some(58.5)), 88, &mut h), Order::Percent(a));
        assert_ne!(decide(&r, &fan(Some(52.0)), 88, &mut h), Order::Percent(a));
    }
    #[test]
    fn pumps_keep_going() {
        let p = Fan { name: "AIO Pump".into(), min: 0, ..fan(Some(40.0)) };
        assert_eq!(decide(&rule(Preset::Manual), &p, 88, &mut Hold::default()), Order::Percent(SLOWEST_PUMP));
    }
    #[test]
    fn a_card_never_waits_at_the_heat_it_slows_down_for() {
        let card = |t| Fan { target: Some(83.0), ..fan(Some(t)) };
        assert_eq!(decide(&rule(Preset::Manual), &card(79.0), 90, &mut Hold::default()), Order::Percent(30));
        assert_eq!(decide(&rule(Preset::Manual), &card(80.0), 90, &mut Hold::default()), Order::Percent(100));
        // A silly answer of the driver does not make it loud all day.
        let odd = Fan { target: Some(20.0), ..fan(Some(60.0)) };
        assert_eq!(decide(&rule(Preset::Manual), &odd, 90, &mut Hold::default()), Order::Percent(30));
    }
    #[test]
    fn fans_of_the_board_never_stop() {
        let least = |name: &str| Fan { id: "/lpc/x/0/control/0".into(), name: name.into(), ..Fan::default() }.slowest();
        assert_eq!(["CPU Fan", "System Fan #2"].map(least), [SLOWEST_BOARD; 2]);
        assert_eq!(["Fan #3", "CPU Optional Fan", "Pompe", "Pump Fan"].map(least), [SLOWEST_PUMP; 4]);
    }
    #[test]
    fn boards_that_keep_a_speed_are_only_read() {
        let one = |chip: &str, fan: &str, control: &str| {
            let s = format!(
                r#"{{"Children":[{{"Text":"{fan}","SensorId":"/lpc/{chip}/0/fan/0","Value":"900 RPM"}},{{"Text":"{control}","SensorId":"/lpc/{chip}/0/control/0","Value":"40 %"}},{{"Text":"Core","SensorId":"/intelcpu/0/temperature/0","Value":"50 °C"}}]}}"#
            );
            monitor(&s).fans.remove(0)
        };
        assert!(one("nct6798d", "CPU Fan", "CPU Fan").obeys && one("it8686e", "Fan #1", "Fan Control #1").obeys);
        assert!(!one("nct6687d", "CPU Fan", "CPU Fan").obeys);
        assert!(!one("it8718f", "CPU Fan", "System Fan").obeys, "crossed");
        assert!(one("it8718f", "Fan #2", "Pump Fan").pump());
    }
    #[test]
    fn risky_settings_are_noticed() {
        assert_eq!(risk(&rule(Preset::Manual)), Some(Risk::Slow));
        assert_eq!(risk(&Rule { curve: [(45, 30), (65, 30), (75, 30), (85, 30)], ..rule(Preset::Curve) }), Some(Risk::Weak));
        assert_eq!(risk(&Rule { preset: Preset::Curve, ..Rule::default() }), None);
        assert_eq!(risk(&rule(Preset::Silent)), None);
    }
    #[test]
    fn a_plan_is_not_trusted() {
        let p = Plan::read(r#"{"guard":255,"rules":[{"id":"x","preset":"manual","percent":250,"curve":[[90,90],[10,10],[5,5],[1,1]]}]}"#).unwrap();
        assert_eq!((p.guard, p.rules[0].percent, p.rules[0].curve), (90, 100, [(90, 90); 4]));
        assert_eq!(Plan::read("nonsense"), None);
        assert_eq!(Plan::read(r#"{"rules":[{"preset":"off"}]}"#), None);
    }
    #[test]
    fn the_monitor_is_understood() {
        let r = monitor(
            r#"{"Text":"Sensor","Children":[{"Text":"PC","Children":[
            {"Text":"Board","Children":[{"Text":"Fans","Children":[
              {"Text":"CPU Fan","SensorId":"/lpc/nct6798d/0/fan/0","Type":"Fan","Value":"1420 RPM"},
              {"Text":"Fan #5","SensorId":"/lpc/nct6798d/0/fan/4","Type":"Fan","Value":"0 RPM"}]},
             {"Text":"Controls","Children":[{"Text":"CPU Fan","SensorId":"/lpc/nct6798d/0/control/0","Type":"Control","Value":"42,5 %"}]}]},
            {"Text":"AMD","Children":[{"Text":"Core (Tctl/Tdie)","SensorId":"/amdcpu/0/temperature/2","Value":"61,3 °C"},{"Text":"Distance to TjMax","SensorId":"/amdcpu/0/temperature/9","Value":"99,0 °C"}]}]}]}"#,
        );
        assert_eq!(r.of(Chip::Cpu), Some(61.3));
        assert_eq!((r.fans.len(), r.fans[1].rpm[0]), (2, 0));
        let f = &r.fans[0];
        assert_eq!((f.id.as_str(), f.rpm[0], f.percent, f.obeys), ("/lpc/nct6798d/0/control/0", 1420, Some(43), true));
        assert_eq!(monitor("<html>"), Reading::default());
    }
}
