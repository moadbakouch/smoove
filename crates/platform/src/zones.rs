//! The time zones Windows knows, with their summer time.
use crate::util;
use std::cell::RefCell;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::Time::*;

const EPOCH: i64 = 11_644_473_600;

fn each(mut f: impl FnMut(String, &DYNAMIC_TIME_ZONE_INFORMATION) -> bool) {
    for i in 0..1000 {
        let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 {
            return;
        }
        let n = z.TimeZoneKeyName.iter().position(|c| *c == 0).unwrap_or(z.TimeZoneKeyName.len());
        if !f(String::from_utf16_lossy(&z.TimeZoneKeyName[..n]), &z) {
            return;
        }
    }
}
/// All of them, from west to east: the name Windows uses for itself, and the one to show.
pub fn all() -> Vec<(String, String)> {
    let mut v = vec![];
    each(|key, z| {
        let shown = util::reg_text(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{key}"), "Display");
        v.push((-z.Bias, key.clone(), shown.unwrap_or(key)));
        true
    });
    v.sort();
    v.into_iter().map(|(_, k, s)| (k, s)).collect()
}

thread_local! {
    /// Those that were asked for.
    static KNOWN: RefCell<Vec<(String, DYNAMIC_TIME_ZONE_INFORMATION)>> = const { RefCell::new(vec![]) };
}
/// Seconds of local time there for a moment in UTC. `None` if Windows does not know the place.
pub fn local(key: &str, utc: i64) -> Option<i64> {
    let z = KNOWN.with_borrow_mut(|v| {
        if let Some(z) = v.iter().find(|z| z.0 == key) {
            return Some(z.1);
        }
        let mut found = None;
        each(|k, z| {
            if k == key {
                found = Some(*z);
            }
            found.is_none()
        });
        v.extend(found.map(|z| (key.to_string(), z)));
        found
    })?;
    unsafe {
        let t = ((utc + EPOCH) * 10_000_000) as u64;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut s, mut l, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        FileTimeToSystemTime(&ft, &mut s).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(Some(&z), &s, &mut l).ok()?;
        SystemTimeToFileTime(&l, &mut out).ok()?;
        Some(((out.dwHighDateTime as u64) << 32 | out.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summer_time_counts() {
        let all = all();
        assert!(all.len() > 100);
        assert!(all.iter().any(|z| z.0 == "Tokyo Standard Time" && z.1.contains("+09:00")));
        // 2026-01-15 and 2026-07-15, noon in UTC.
        let (winter, summer) = (1_768_478_400, 1_784_116_800);
        let hours = |k: &str, t: i64| (local(k, t).unwrap() - t) / 3600;
        assert_eq!((hours("Tokyo Standard Time", winter), hours("Tokyo Standard Time", summer)), (9, 9));
        assert_eq!((hours("Eastern Standard Time", winter), hours("Eastern Standard Time", summer)), (-5, -4));
        assert_eq!((local("India Standard Time", winter).unwrap() - winter) / 60, 330);
        assert_eq!(local("Atlantis Standard Time", winter), None);
    }
}
