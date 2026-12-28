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

pub fn back(l: Left) -> Back {
    let soon = l.since < SOON;
    match l {
        _ if l.busy || l.unseen => Back::Talk,
        _ if l.talk && soon => Back::Talk,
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
            (Left { talk: true, ..l(119) }, Back::Talk),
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
    }
}
