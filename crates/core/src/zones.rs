//! Clocks for other places: finding the place somebody types, and saying what time it is there.
use crate::date::Date;
use crate::search::score;

/// Cities Windows does not name in its list. The second one is what it calls their time zone.
const CITIES: &[(&str, &str)] = &[
    ("New York", "Eastern Standard Time"),
    ("Washington", "Eastern Standard Time"),
    ("Boston", "Eastern Standard Time"),
    ("Miami", "Eastern Standard Time"),
    ("Atlanta", "Eastern Standard Time"),
    ("Detroit", "Eastern Standard Time"),
    ("Toronto", "Eastern Standard Time"),
    ("Ottawa", "Eastern Standard Time"),
    ("Montréal", "Eastern Standard Time"),
    ("Québec", "Eastern Standard Time"),
    ("Chicago", "Central Standard Time"),
    ("Houston", "Central Standard Time"),
    ("Dallas", "Central Standard Time"),
    ("Austin", "Central Standard Time"),
    ("New Orleans", "Central Standard Time"),
    ("Denver", "Mountain Standard Time"),
    ("Salt Lake City", "Mountain Standard Time"),
    ("Phoenix", "US Mountain Standard Time"),
    ("Los Angeles", "Pacific Standard Time"),
    ("San Francisco", "Pacific Standard Time"),
    ("San Diego", "Pacific Standard Time"),
    ("Las Vegas", "Pacific Standard Time"),
    ("Seattle", "Pacific Standard Time"),
    ("Honolulu", "Hawaiian Standard Time"),
    ("Anchorage", "Alaskan Standard Time"),
    ("Halifax", "Atlantic Standard Time"),
    ("Rio de Janeiro", "E. South America Standard Time"),
    ("São Paulo", "E. South America Standard Time"),
    ("Buenos Aires", "Argentina Standard Time"),
    ("Rabat", "Morocco Standard Time"),
    ("Marrakech", "Morocco Standard Time"),
    ("Dakar", "Greenwich Standard Time"),
    ("Abidjan", "Greenwich Standard Time"),
    ("Accra", "Greenwich Standard Time"),
    ("Algiers", "W. Central Africa Standard Time"),
    ("Alger", "W. Central Africa Standard Time"),
    ("Tunis", "W. Central Africa Standard Time"),
    ("Lagos", "W. Central Africa Standard Time"),
    ("Kinshasa", "W. Central Africa Standard Time"),
    ("Johannesburg", "South Africa Standard Time"),
    ("Cape Town", "South Africa Standard Time"),
    ("Addis Ababa", "E. Africa Standard Time"),
    ("Manchester", "GMT Standard Time"),
    ("Porto", "GMT Standard Time"),
    ("Barcelona", "Romance Standard Time"),
    ("Lyon", "Romance Standard Time"),
    ("Marseille", "Romance Standard Time"),
    ("Milan", "W. Europe Standard Time"),
    ("Munich", "W. Europe Standard Time"),
    ("Hamburg", "W. Europe Standard Time"),
    ("Frankfurt", "W. Europe Standard Time"),
    ("Zurich", "W. Europe Standard Time"),
    ("Geneva", "W. Europe Standard Time"),
    ("Oslo", "W. Europe Standard Time"),
    ("Kraków", "Central European Standard Time"),
    ("Ankara", "Turkey Standard Time"),
    ("Doha", "Arab Standard Time"),
    ("Jeddah", "Arab Standard Time"),
    ("Dubai", "Arabian Standard Time"),
    ("Tel Aviv", "Israel Standard Time"),
    ("Delhi", "India Standard Time"),
    ("Bangalore", "India Standard Time"),
    ("Lahore", "Pakistan Standard Time"),
    ("Ho Chi Minh City", "SE Asia Standard Time"),
    ("Bali", "Singapore Standard Time"),
    ("Manila", "Singapore Standard Time"),
    ("Shanghai", "China Standard Time"),
    ("Shenzhen", "China Standard Time"),
    ("Kyoto", "Tokyo Standard Time"),
    ("Busan", "Korea Standard Time"),
];

/// Time zones that fit what was typed, best first: which one of `list`, and what to call the clock. `list` has the name Windows
/// uses for itself, and the one it shows, like `(UTC+09:00) Osaka, Sapporo, Tokyo`.
pub fn find(list: &[(String, String)], typed: &str) -> Vec<(usize, String)> {
    let q = typed.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v: Vec<(i32, usize, String)> = vec![];
    for (i, (key, shown)) in list.iter().enumerate() {
        let places = shown.split_once(") ").map_or(shown.as_str(), |p| p.1);
        let named = CITIES.iter().filter(|c| c.1 == key).map(|c| c.0);
        let best = places.split(", ").chain(named).filter_map(|n| Some((score(q, n)?, n))).max_by_key(|b| (b.0, std::cmp::Reverse(b.1.len())));
        if let Some((s, n)) = best {
            v.push((s, i, n.to_string()));
        }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.len().cmp(&b.2.len())).then(a.1.cmp(&b.1)));
    v.into_iter().map(|(_, i, n)| (i, n)).collect()
}

/// How many days ahead of here it is there: -1, 0 or 1.
pub fn days_ahead(here: i64, there: i64) -> i64 {
    Date::of(there).days() - Date::of(here).days()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places_by_name() {
        let list: Vec<(String, String)> = [
            ("Eastern Standard Time", "(UTC-05:00) Eastern Time (US & Canada)"),
            ("Tokyo Standard Time", "(UTC+09:00) Osaka, Sapporo, Tokyo"),
            ("Morocco Standard Time", "(UTC+00:00) Casablanca"),
            ("UTC", "(UTC) Coordinated Universal Time"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
        let first = |q: &str| find(&list, q).first().map(|(i, n)| (*i, n.clone()));
        assert_eq!(first("tokyo"), Some((1, "Tokyo".into())));
        assert_eq!(first("saPP"), Some((1, "Sapporo".into())));
        assert_eq!(first("new y"), Some((0, "New York".into())));
        assert_eq!(first("montreal"), Some((0, "Montréal".into())), "nobody has to type the accent");
        assert_eq!(first("casa"), Some((2, "Casablanca".into())));
        assert_eq!((first("xyzzy"), first("  ")), (None, None));
    }
    #[test]
    fn tomorrow_there() {
        let at = |s: &str, m: i64| Date::parse(s).unwrap().at(m);
        assert_eq!(days_ahead(at("2026-12-31", 1200), at("2027-01-01", 300)), 1);
        assert_eq!(days_ahead(at("2027-01-01", 60), at("2026-12-31", 1260)), -1);
        assert_eq!(days_ahead(at("2027-01-01", 60), at("2027-01-01", 1260)), 0);
    }
}
