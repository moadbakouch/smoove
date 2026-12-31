//! Persistent notification history, permanent dismissal tracking, and app/time grouping.
use crate::config::NotesSort;
use crate::toast::{ActivationType, Face, ToastAction, ToastInput, ToastProgress};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub const MAX_HISTORY: usize = 200;
const MAX_DISMISSED: usize = 600;
/// Tolerance between Windows `UserNotification.CreationTime` and `wpndatabase.db` `ArrivalTime`
/// (including sleep/wake or clock adjustments) when matching the same Windows notification `id`.
const DISMISSED_SKEW: i64 = 86_400;

/// High-level notification category for bulk actions and quick mute/unmute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteCategory {
    Work,
    Social,
    System,
}

impl NoteCategory {
    pub const ALL: [NoteCategory; 3] = [NoteCategory::Work, NoteCategory::Social, NoteCategory::System];
    pub fn label(self) -> &'static str {
        match self {
            NoteCategory::Work => "Work",
            NoteCategory::Social => "Social",
            NoteCategory::System => "System",
        }
    }
}

/// Auto-classify a notification app/AUMID into Work, Social, or System.
pub fn classify_category(app: &str, aumid: &str) -> NoteCategory {
    let s = format!("{} {}", app.to_ascii_lowercase(), aumid.to_ascii_lowercase());
    if ["slack", "teams", "outlook", "mail", "linear", "notion", "jira", "vscode", "code.exe", "zed", "calendar", "zoom", "meet", "figma", "github"].iter().any(|k| s.contains(k)) {
        NoteCategory::Work
    } else if ["discord", "whatsapp", "telegram", "instagram", "twitter", "spotify", "steam", "messenger", "signal", "reddit", "twitch", "tiktok"].iter().any(|k| s.contains(k)) {
        NoteCategory::Social
    } else {
        NoteCategory::System
    }
}

/// Scheduled silent hours for a specific app (e.g. silence Slack during Focus blocks or 18:00–09:00).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSilenceRule {
    pub app: String,
    pub start_min: u16,
    pub end_min: u16,
    pub during_focus: bool,
}

impl AppSilenceRule {
    pub fn matches(&self, app: &str, aumid: &str, minute_of_day: u16, focus_active: bool) -> bool {
        let needle = self.app.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        let target = format!("{} {}", app.to_ascii_lowercase(), aumid.to_ascii_lowercase());
        if !target.contains(&needle) {
            return false;
        }
        if self.during_focus && focus_active {
            return true;
        }
        if self.start_min == self.end_min {
            return false;
        }
        if self.start_min < self.end_min {
            minute_of_day >= self.start_min && minute_of_day < self.end_min
        } else {
            minute_of_day >= self.start_min || minute_of_day < self.end_min
        }
    }
}

/// True when an app using the microphone/camera is a call or meeting app (for Meeting Auto-DND).
pub fn is_meeting_app(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    ["discord", "zoom", "teams", "slack", "skype", "webex", "obs", "meet", "facetime"].iter().any(|k| low.contains(k))
}

/// One notification stored in Smoove's notification centre.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteItem {
    /// Windows notification ID (`0` for Smoove-internal or tray balloon alerts).
    pub id: u32,
    /// Stable local ID (`>= 1` once stored). Never collides if Windows reuses `id`.
    pub uid: u64,
    pub app: String,
    pub aumid: String,
    pub tag: String,
    pub group: String,
    pub title: String,
    pub body: String,
    pub attribution: String,
    /// Arrival time, seconds since 1970 UTC.
    pub at: i64,
    pub face: Option<Face>,
    pub hero: Option<String>,
    pub link: Option<String>,
    pub launch: String,
    pub launch_type: ActivationType,
    pub progress: Option<ToastProgress>,
    pub inputs: Vec<ToastInput>,
    pub actions: Vec<ToastAction>,
    /// True while Windows Action Center still reports this notification as live.
    pub active: bool,
}

impl NoteItem {
    /// Canonical grouping key for this notification's sender app.
    pub fn app_key(&self) -> String {
        if !self.aumid.trim().is_empty() {
            self.aumid.trim().to_ascii_lowercase()
        } else {
            self.app.trim().to_ascii_lowercase()
        }
    }

    pub fn visible_actions(&self) -> Vec<(usize, &ToastAction)> {
        self.actions.iter().enumerate().filter(|(_, a)| !a.context_menu).collect()
    }

    pub fn context_actions(&self) -> Vec<(usize, &ToastAction)> {
        self.actions.iter().enumerate().filter(|(_, a)| a.context_menu).collect()
    }

    /// Actions attached to a specific `<input id="...">` via `hint-inputId`.
    pub fn input_action(&self, input_id: &str) -> Option<(usize, &ToastAction)> {
        self.actions.iter().enumerate().find(|(_, a)| !a.context_menu && a.input_id.as_deref() == Some(input_id))
    }

    /// Standalone buttons (not bound to an input box and not in the context menu).
    pub fn standalone_actions(&self) -> Vec<(usize, &ToastAction)> {
        let input_ids: HashSet<&str> = self.inputs.iter().map(ToastInput::id).collect();
        self.actions.iter().enumerate().filter(|(_, a)| !a.context_menu && a.input_id.as_deref().is_none_or(|id| !input_ids.contains(id))).collect()
    }
}

/// A notification that the user explicitly dismissed or cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DismissedMark {
    pub id: u32,
    pub at: i64,
}

/// Persistent notification history & dismissal ledger (`notes.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteStore {
    pub next_uid: u64,
    pub items: Vec<NoteItem>,
    pub dismissed: Vec<DismissedMark>,
    /// Notifications strictly older than this timestamp were cleared by "Clear all".
    pub cleared_before: i64,
    /// Per-app clear watermarks (`app_key -> cleared_before`).
    pub cleared_apps: BTreeMap<String, i64>,
}

/// Notifications grouped by app for `NotesSort::ByApp`.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteGroup {
    pub key: String,
    pub app: String,
    pub aumid: String,
    pub latest_at: i64,
    pub items: Vec<NoteItem>,
}

/// Result of syncing a live Windows snapshot into [`NoteStore`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncOut {
    /// Local `uid`s of genuinely new or updated notifications that should alert the user.
    pub fresh_uids: Vec<u64>,
    /// Whether `NoteStore` changed and should be saved to disk.
    pub changed: bool,
}

impl NoteStore {
    pub fn repair(&mut self) {
        let mut max_uid = self.next_uid;
        let mut seen = HashSet::new();
        for item in &mut self.items {
            if item.uid == 0 || !seen.insert(item.uid) {
                max_uid = max_uid.saturating_add(1).max(1);
                item.uid = max_uid;
                seen.insert(item.uid);
            } else {
                max_uid = max_uid.max(item.uid);
            }
        }
        self.next_uid = max_uid;
        self.items.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.uid.cmp(&a.uid)));
        self.items.truncate(MAX_HISTORY);
    }

    fn alloc_uid(&mut self) -> u64 {
        self.next_uid = self.next_uid.saturating_add(1).max(1);
        self.next_uid
    }

    pub fn is_dismissed(&self, id: u32, at: i64, app_key: &str) -> bool {
        if id != 0 && self.dismissed.iter().any(|m| m.id == id && (m.at - at).abs() <= DISMISSED_SKEW) {
            return true;
        }
        if self.cleared_before > 0 && at < self.cleared_before {
            return true;
        }
        if let Some(&ts) = self.cleared_apps.get(app_key) {
            if ts > 0 && at < ts {
                return true;
            }
        }
        false
    }

    /// Sync a live snapshot from Windows into local history.
    ///
    /// - Skips anything dismissed or cleared by the user (so cleared notifications never resurrect).
    /// - Preserves history even after Windows/an app removes or expires a toast (`active = false`).
    /// - Updates existing entries in place when Windows reports the same `(id, at)` or an updated
    ///   notification with matching non-empty `(aumid, tag, group)`.
    /// - When `announce` is false (e.g. first startup scan), newly discovered pre-existing
    ///   notifications are added to history without triggering popup banners.
    pub fn sync(&mut self, live: Vec<NoteItem>, announce: bool, now_utc: i64) -> SyncOut {
        let mut out = SyncOut::default();
        let before = self.items.clone();
        let live_keys: Vec<(u32, i64)> = live.iter().filter(|n| n.id != 0).map(|n| (n.id, n.at)).collect();

        for item in &mut self.items {
            let still_live = item.id != 0 && live_keys.iter().any(|&(id, at)| id == item.id && (item.at - at).abs() <= DISMISSED_SKEW);
            if item.active != still_live {
                item.active = still_live;
                out.changed = true;
            }
        }

        for mut incoming in live {
            if incoming.title.is_empty() && incoming.body.is_empty() && incoming.face.is_none() && incoming.hero.is_none() {
                continue;
            }
            let key = incoming.app_key();
            if self.is_dismissed(incoming.id, incoming.at, &key) {
                continue;
            }
            incoming.active = true;

            // Exact existing notification (same Windows id within arrival skew — CreationTime and SQLite ArrivalTime can differ,
            // and WinRT fallback can omit AUMID/actions while wpndatabase.db is briefly locked): refresh metadata in place.
            if incoming.id != 0 {
                if let Some(existing) = self.items.iter_mut().find(|n| n.id == incoming.id && (n.at - incoming.at).abs() <= DISMISSED_SKEW) {
                    // Never downgrade rich DB metadata with a sparser WinRT fallback snapshot.
                    let is_rich = |n: &NoteItem| !n.launch.is_empty() || !n.actions.is_empty() || !n.inputs.is_empty() || n.face.is_some() || n.hero.is_some() || !n.tag.is_empty() || n.link.is_some();
                    let sparse_fallback = (incoming.aumid.is_empty() && !existing.aumid.is_empty()) || (!is_rich(&incoming) && is_rich(existing));
                    if sparse_fallback {
                        if !existing.active {
                            existing.active = true;
                            out.changed = true;
                        }
                        continue;
                    }
                    let uid = existing.uid;
                    incoming.uid = uid;
                    if *existing != incoming {
                        *existing = incoming;
                        out.changed = true;
                    }
                    continue;
                }
            }

            // Replacement notification for the same app + non-empty tag + group (e.g. WhatsApp chat update).
            if !incoming.tag.is_empty() {
                if let Some(existing) = self.items.iter_mut().find(|n| n.app_key() == key && n.tag == incoming.tag && n.group == incoming.group) {
                    let is_newer = incoming.at > existing.at || (incoming.id != 0 && incoming.id != existing.id) || incoming.body != existing.body || incoming.title != existing.title;
                    let uid = existing.uid;
                    incoming.uid = uid;
                    *existing = incoming;
                    out.changed = true;
                    if announce && is_newer {
                        out.fresh_uids.push(uid);
                    }
                    continue;
                }
            }

            // Brand new notification.
            let uid = self.alloc_uid();
            incoming.uid = uid;
            self.items.push(incoming);
            out.changed = true;
            if announce {
                out.fresh_uids.push(uid);
            }
        }

        self.items.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.uid.cmp(&a.uid)));
        if self.items.len() > MAX_HISTORY {
            self.items.truncate(MAX_HISTORY);
            out.changed = true;
        }
        self.prune_dismissed(now_utc);
        if self.items != before {
            out.changed = true;
        }
        out
    }

    /// Record a tray balloon or local notification into history so it is never lost.
    pub fn push_local(&mut self, mut item: NoteItem) -> u64 {
        let uid = self.alloc_uid();
        item.uid = uid;
        self.items.insert(0, item);
        self.items.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.uid.cmp(&a.uid)));
        self.items.truncate(MAX_HISTORY);
        uid
    }

    /// Permanently dismiss a single notification by local `uid` (or Windows `id`).
    /// Returns the removed item's Windows notification ID if it had one.
    pub fn dismiss_uid(&mut self, uid: u64, now_utc: i64) -> Option<u32> {
        let pos = self.items.iter().position(|n| n.uid == uid)?;
        let removed = self.items.remove(pos);
        if removed.id != 0 {
            self.record_dismissed(removed.id, removed.at);
        }
        self.prune_dismissed(now_utc);
        (removed.id != 0).then_some(removed.id)
    }

    /// Permanently dismiss all notifications belonging to a specific app group (`app_key`).
    /// Returns the Windows notification IDs that were dismissed.
    pub fn clear_app(&mut self, app_key: &str, now_utc: i64) -> Vec<u32> {
        let norm = app_key.trim().to_ascii_lowercase();
        let mut win_ids = vec![];
        let mut max_at = 0i64;
        let mut kept = Vec::with_capacity(self.items.len());
        for item in std::mem::take(&mut self.items) {
            if item.app_key() == norm {
                max_at = max_at.max(item.at);
                if item.id != 0 {
                    win_ids.push(item.id);
                    self.record_dismissed(item.id, item.at);
                }
            } else {
                kept.push(item);
            }
        }
        self.items = kept;
        let watermark = now_utc.max(if max_at > 0 { max_at.saturating_add(1) } else { 0 });
        if watermark > 0 && !norm.is_empty() {
            let entry = self.cleared_apps.entry(norm).or_insert(0);
            *entry = (*entry).max(watermark);
        }
        self.prune_dismissed(now_utc);
        win_ids
    }

    /// Permanently clear every notification currently in the store.
    /// Returns all Windows notification IDs that were cleared so the caller can also remove them in Windows.
    pub fn clear_all(&mut self, now_utc: i64) -> Vec<u32> {
        let mut win_ids = vec![];
        let mut max_item_at = 0i64;
        for item in std::mem::take(&mut self.items) {
            max_item_at = max_item_at.max(item.at);
            if item.id != 0 {
                win_ids.push(item.id);
                self.record_dismissed(item.id, item.at);
            }
        }
        let item_floor = if max_item_at > 0 { max_item_at.saturating_add(1) } else { 0 };
        self.cleared_before = self.cleared_before.max(now_utc).max(item_floor);
        self.prune_dismissed(now_utc);
        win_ids
    }

    pub fn by_uid(&self, uid: u64) -> Option<&NoteItem> {
        self.items.iter().find(|n| n.uid == uid)
    }

    /// Group notifications by sender app, newest group first, newest notification first inside each group.
    pub fn grouped(&self) -> Vec<NoteGroup> {
        let mut order: Vec<String> = vec![];
        let mut map: BTreeMap<String, NoteGroup> = BTreeMap::new();
        for item in &self.items {
            let key = item.app_key();
            if let Some(g) = map.get_mut(&key) {
                g.latest_at = g.latest_at.max(item.at);
                if g.app.is_empty() && !item.app.is_empty() {
                    g.app = item.app.clone();
                }
                g.items.push(item.clone());
            } else {
                order.push(key.clone());
                map.insert(
                    key.clone(),
                    NoteGroup { key, app: if item.app.is_empty() { item.title.clone() } else { item.app.clone() }, aumid: item.aumid.clone(), latest_at: item.at, items: vec![item.clone()] },
                );
            }
        }
        let mut groups: Vec<NoteGroup> = order.into_iter().filter_map(|k| map.remove(&k)).collect();
        for g in &mut groups {
            g.items.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.uid.cmp(&a.uid)));
        }
        groups.sort_by_key(|g| std::cmp::Reverse(g.latest_at));
        groups
    }

    /// Return notifications ordered according to `sort` (`ByApp` flattens groups; `ByTime` is chronological).
    pub fn ordered(&self, sort: NotesSort) -> Vec<NoteItem> {
        match sort {
            NotesSort::ByTime => {
                let mut v = self.items.clone();
                v.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.uid.cmp(&a.uid)));
                v
            }
            NotesSort::ByApp => self.grouped().into_iter().flat_map(|g| g.items).collect(),
        }
    }

    fn record_dismissed(&mut self, id: u32, at: i64) {
        let mark = DismissedMark { id, at };
        if !self.dismissed.contains(&mark) {
            self.dismissed.push(mark);
        }
    }

    fn prune_dismissed(&mut self, _now_utc: i64) {
        if self.cleared_before > 0 {
            // Marks well below `cleared_before` are already permanently blocked even with max timestamp skew.
            self.dismissed.retain(|m| m.at.saturating_add(DISMISSED_SKEW) >= self.cleared_before);
        }
        if self.dismissed.len() > MAX_DISMISSED {
            self.dismissed.sort_by_key(|m| std::cmp::Reverse(m.at));
            self.dismissed.truncate(MAX_DISMISSED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: u32, app: &str, aumid: &str, title: &str, body: &str, at: i64) -> NoteItem {
        NoteItem { id, app: app.into(), aumid: aumid.into(), title: title.into(), body: body.into(), at, ..Default::default() }
    }

    #[test]
    fn cleared_notifications_never_resurrect_even_after_restart_or_hiccup() {
        let mut store = NoteStore::default();
        let initial = vec![mk(10, "Discord", "com.discord", "Alice", "Hey", 1000), mk(11, "Antigravity", "electron.ag", "Done", "Finished", 1100)];
        let s1 = store.sync(initial.clone(), false, 1200);
        assert!(s1.fresh_uids.is_empty());
        assert_eq!(store.items.len(), 2);

        // User clicks Clear All at t=1200.
        let cleared_ids = store.clear_all(1200);
        assert_eq!(cleared_ids.len(), 2);
        assert!(store.items.is_empty());

        // Simulate restart: serialize and deserialize `notes.json`.
        let json = serde_json::to_string(&store).unwrap();
        let mut restored: NoteStore = serde_json::from_str(&json).unwrap();

        // Windows returns empty (transient hiccup) and then returns the old 2 notifications again.
        restored.sync(vec![], true, 1201);
        let s2 = restored.sync(initial, true, 1202);
        assert!(restored.items.is_empty(), "cleared items must never come back");
        assert!(s2.fresh_uids.is_empty());

        // A genuinely new notification at t=1200 (same second, new id) or t=1205 MUST appear!
        let fresh = vec![mk(12, "WhatsApp", "WhatsApp!App", "Bob", "New message", 1200), mk(13, "WhatsApp", "WhatsApp!App", "Bob", "Second", 1205)];
        let s3 = restored.sync(fresh, true, 1205);
        assert_eq!(restored.items.len(), 2);
        assert_eq!(s3.fresh_uids.len(), 2);
    }

    #[test]
    fn whatsapp_history_survives_when_windows_drops_toast_and_updates_on_same_tag() {
        let mut store = NoteStore::default();
        let mut wa1 = mk(50, "WhatsApp", "5319275A.WhatsAppDesktop!App", "Group", "Hi", 2000);
        wa1.tag = "chat-1".into();
        let r1 = store.sync(vec![wa1], true, 2000);
        assert_eq!(r1.fresh_uids.len(), 1);
        assert!(store.items[0].active);

        // WhatsApp deletes its toast from Windows (e.g. read on phone or expired): history MUST stay!
        let r2 = store.sync(vec![], true, 2010);
        assert_eq!(store.items.len(), 1);
        assert!(!store.items[0].active);
        assert!(r2.fresh_uids.is_empty());

        // WhatsApp sends an updated toast for the same chat tag: updates in place and alerts!
        let mut wa2 = mk(51, "WhatsApp", "5319275A.WhatsAppDesktop!App", "Group", "2 unread messages", 2020);
        wa2.tag = "chat-1".into();
        let r3 = store.sync(vec![wa2], true, 2020);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].body, "2 unread messages");
        assert_eq!(store.items[0].id, 51);
        assert!(store.items[0].active);
        assert_eq!(r3.fresh_uids.len(), 1);
    }

    #[test]
    fn groups_by_app_and_time_or_chronological_by_time() {
        let mut store = NoteStore::default();
        store.sync(vec![mk(1, "WhatsApp", "wa!App", "A", "oldest wa", 100), mk(2, "Discord", "disc", "D", "middle disc", 200), mk(3, "WhatsApp", "wa!App", "B", "newest wa", 300)], false, 400);

        let by_time = store.ordered(NotesSort::ByTime);
        assert_eq!(by_time.iter().map(|n| n.id).collect::<Vec<_>>(), [3, 2, 1]);

        let groups = store.grouped();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].app, "WhatsApp");
        assert_eq!(groups[0].items.iter().map(|n| n.id).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(groups[1].app, "Discord");
        assert_eq!(groups[1].items.iter().map(|n| n.id).collect::<Vec<_>>(), [2]);

        // Clearing one app removes only its items and blocks its old notifications from returning.
        let removed = store.clear_app(&groups[0].key, 400);
        assert_eq!(removed.len(), 2);
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].app, "Discord");
    }

    #[test]
    fn dismissed_or_group_cleared_notes_stay_gone_across_timestamp_and_aumid_drift() {
        let mut store = NoteStore::default();
        // Initial notification arrives via WinRT fallback (CreationTime=1000, empty AUMID).
        let n1 = mk(77, "Discord", "", "Alice", "Hey", 1000);
        let n2 = mk(78, "WhatsApp", "wa!App", "Bob", "Yo", 1002);
        store.sync(vec![n1, n2], true, 1002);
        assert_eq!(store.items.len(), 2);

        // User dismisses n1 individually and clears WhatsApp group at t=1002 (same second as n2!).
        let uid1 = store.items.iter().find(|n| n.id == 77).unwrap().uid;
        assert_eq!(store.dismiss_uid(uid1, 1002), Some(77));
        assert_eq!(store.clear_app("wa!App", 1002), vec![78]);
        assert!(store.items.is_empty());

        // Later, wpndatabase.db flushes ArrivalTime (+2s) & full AUMID, or briefly falls back to WinRT (-3s, empty AUMID).
        let drift_db = vec![mk(77, "Discord", "com.squirrel.Discord.Discord", "Alice", "Hey", 1002), mk(78, "WhatsApp", "wa!App", "Bob", "Yo", 1004)];
        let drift_winrt = vec![mk(77, "Discord", "", "Alice", "Hey", 997), mk(78, "WhatsApp", "", "Bob", "Yo", 999)];
        let r1 = store.sync(drift_db, true, 1030);
        let r2 = store.sync(drift_winrt, true, 1060);
        assert!(store.items.is_empty(), "dismissed/cleared items must not resurrect when timestamps or AUMIDs drift");
        assert!(r1.fresh_uids.is_empty() && r2.fresh_uids.is_empty());

        // Even after clear_all with a notification arriving in the same second whose DB ArrivalTime is +2s later, it stays gone.
        let n3 = mk(79, "Mail", "mail!App", "Subj", "Body", 2000);
        store.sync(vec![n3], true, 2000);
        assert_eq!(store.clear_all(2000), vec![79]);
        let r3 = store.sync(vec![mk(79, "Mail", "mail!App", "Subj", "Body", 2002)], true, 2005);
        assert!(store.items.is_empty() && r3.fresh_uids.is_empty());

        // Dismissed items also never resurrect after >14 days without Clear All.
        let n4 = mk(80, "Calendar", "cal!App", "Meeting", "Now", 3000);
        store.sync(vec![n4.clone()], true, 3000);
        let uid4 = store.items[0].uid;
        assert_eq!(store.dismiss_uid(uid4, 3000), Some(80));
        let r4 = store.sync(vec![n4], true, 3000 + 30 * 86_400);
        assert!(store.items.is_empty() && r4.fresh_uids.is_empty());
    }
}
