//! What the search shows when it opens again: whoever only looked at something else finds everything as it was.
use std::time::Duration;

/// How the search was left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Left {
    pub since: Duration,
    /// Something is typed.
    pub text: bool,
    /// A talk with an AI, or what belongs to it, was on the screen.
    pub talk: bool,
    /// An AI is still answering.
    pub busy: bool,
    /// It has answered, and nobody has seen it.
    pub unseen: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Back {
    /// The search with nothing in it.
    Empty,
    /// Text, caret and filter as they were, so that half a word can be finished.
    Same,
    /// The text, but selected: what is typed takes its place.
    Selected,
    /// The talk.
    Talk,
}
/// For so long one is still in the middle of it.
pub const SOON: Duration = Duration::from_secs(120);

/// Search mode selected inside Start: resets to `Normal` when reopened with an empty field,
/// but stays preserved when text is still in the search box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    #[default]
    Normal,
    Web,
    Ai,
}

/// Resolve the active `SearchMode` when Start reopens:
/// - If there is still text in the search field (or an AI response is still streaming/unseen), keep `was`.
/// - If the search field is empty, always default back to `SearchMode::Normal`.
pub fn back_mode(was: SearchMode, has_text: bool, busy_or_unseen: bool) -> SearchMode {
    if has_text || busy_or_unseen {
        was
    } else {
        SearchMode::Normal
    }
}

pub fn back(l: Left) -> Back {
    let soon = l.since < SOON;
    match l {
        _ if l.busy || l.unseen => Back::Talk,
        // If AI/chat was left with an empty field, reopen back to Normal search!
        _ if l.talk && l.text && soon => Back::Talk,
        _ if !l.text => Back::Empty,
        _ if soon => Back::Same,
        _ => Back::Selected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_found_again_the_way_it_was_left() {
        let l = |secs: u64| Left { since: Duration::from_secs(secs), ..Default::default() };
        for (left, what) in [
            (l(1), Back::Empty),
            (l(9000), Back::Empty),
            (Left { text: true, ..l(119) }, Back::Same),
            (Left { text: true, ..l(120) }, Back::Selected),
            // Empty AI/chat field resets back to Normal search on reopen!
            (Left { talk: true, ..l(119) }, Back::Empty),
            (Left { talk: true, text: true, ..l(5) }, Back::Talk),
            // It has been read, and the Windows key starts apps again.
            (Left { talk: true, ..l(120) }, Back::Empty),
            (Left { talk: true, text: true, ..l(120) }, Back::Selected),
            (Left { talk: true, busy: true, ..l(290) }, Back::Talk),
            (Left { unseen: true, ..l(90_000) }, Back::Talk),
            (Left { unseen: true, text: true, ..l(3) }, Back::Talk),
        ] {
            assert_eq!(back(left), what, "{left:?}");
        }
        assert_eq!(back_mode(SearchMode::Ai, false, false), SearchMode::Normal);
        assert_eq!(back_mode(SearchMode::Web, false, false), SearchMode::Normal);
        assert_eq!(back_mode(SearchMode::Ai, true, false), SearchMode::Ai);
        assert_eq!(back_mode(SearchMode::Web, true, false), SearchMode::Web);
        assert_eq!(back_mode(SearchMode::Ai, false, true), SearchMode::Ai);
    }
}
