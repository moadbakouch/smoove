//! A text field without the drawing. Positions count characters, not bytes.

const MAX_UNDO: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct Snap {
    text: String,
    caret: usize,
    anchor: usize,
}

#[derive(Clone, Debug, Default)]
pub struct TextBox {
    pub text: String,
    pub caret: usize,
    /// The other end of the selection.
    pub anchor: usize,
    undo_stack: Vec<Snap>,
    redo_stack: Vec<Snap>,
    /// Coalesces consecutive single-character inserts into one undo step until a word break or delete.
    last_coalesce: bool,
}

impl PartialEq for TextBox {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.caret == other.caret && self.anchor == other.anchor
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

impl TextBox {
    pub fn new(text: &str) -> Self {
        let n = text.chars().count();
        Self { text: text.into(), caret: n, anchor: n, undo_stack: Vec::new(), redo_stack: Vec::new(), last_coalesce: false }
    }
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn set(&mut self, text: &str) {
        *self = Self::new(text);
    }
    fn snapshot(&self) -> Snap {
        Snap { text: self.text.clone(), caret: self.caret, anchor: self.anchor }
    }
    fn push_undo(&mut self, coalesce: bool) {
        self.redo_stack.clear();
        if coalesce && self.last_coalesce && !self.undo_stack.is_empty() {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.last_coalesce = coalesce;
    }
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else { return false };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.snapshot());
        self.text = prev.text;
        self.caret = prev.caret;
        self.anchor = prev.anchor;
        self.last_coalesce = false;
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else { return false };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.text = next.text;
        self.caret = next.caret;
        self.anchor = next.anchor;
        self.last_coalesce = false;
        true
    }
    /// Clear text while keeping an undo step so `Ctrl+Z` can restore accidental Escape clears.
    pub fn clear(&mut self) {
        if self.text.is_empty() {
            return;
        }
        self.push_undo(false);
        self.text.clear();
        self.caret = 0;
        self.anchor = 0;
    }
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.selection();
        self.text.chars().skip(a).take(b - a).collect()
    }
    /// The text before a position, for measuring.
    pub fn before(&self, at: usize) -> String {
        self.text.chars().take(at).collect()
    }
    fn replace(&mut self, a: usize, b: usize, with: &str) {
        let is_single_word_char = a == b && with.chars().count() == 1 && !with.chars().next().is_some_and(char::is_whitespace);
        let tail: String = self.text.chars().skip(b).collect();
        let next = self.before(a) + with + &tail;
        if next == self.text && a == b {
            return;
        }
        self.push_undo(is_single_word_char);
        self.text = next;
        self.caret = a + with.chars().count();
        self.anchor = self.caret;
    }
    pub fn insert(&mut self, s: &str) {
        // One line only: pasted line breaks become spaces.
        let clean: String = s.trim_end_matches(['\r', '\n']).replace("\r\n", " ").chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let (a, b) = self.selection();
        // Nothing that is typed here is longer; a whole log pasted by mistake is.
        const MOST: usize = 2000;
        let clean: String = clean.chars().take(MOST.saturating_sub(self.len() - (b - a))).collect();
        self.replace(a, b, &clean);
    }
    /// Where several lines are welcome: breaks stay, and there is room for `most` characters.
    pub fn insert_lines(&mut self, s: &str, most: usize) {
        let clean = s.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
        let (a, b) = self.selection();
        let clean: String = clean.chars().filter(|c| *c == '\n' || !c.is_control()).take(most.saturating_sub(self.len() - (b - a))).collect();
        self.replace(a, b, &clean);
    }
    fn to(&self, m: Move) -> usize {
        let c: Vec<char> = self.text.chars().collect();
        let mut i = self.caret;
        match m {
            Move::Left => i.saturating_sub(1),
            Move::Right => (i + 1).min(c.len()),
            Move::Start => 0,
            Move::End => c.len(),
            Move::WordLeft => {
                while i > 0 && c[i - 1].is_whitespace() {
                    i -= 1;
                }
                while i > 0 && !c[i - 1].is_whitespace() {
                    i -= 1;
                }
                i
            }
            Move::WordRight => {
                while i < c.len() && !c[i].is_whitespace() {
                    i += 1;
                }
                while i < c.len() && c[i].is_whitespace() {
                    i += 1;
                }
                i
            }
        }
    }
    pub fn go(&mut self, m: Move, select: bool) {
        let (a, b) = self.selection();
        self.caret = match m {
            // Arrow keys drop a selection at its edge.
            Move::Left if !select && a != b => a,
            Move::Right if !select && a != b => b,
            _ => self.to(m),
        };
        if !select {
            self.anchor = self.caret;
        }
    }
    pub fn place(&mut self, at: usize, select: bool) {
        self.caret = at.min(self.len());
        if !select {
            self.anchor = self.caret;
        }
    }
    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.len());
    }
    pub fn select_word(&mut self) {
        let c: Vec<char> = self.text.chars().collect();
        if c.is_empty() {
            return;
        }
        let pos = self.caret.min(c.len().saturating_sub(1));
        let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
        let want = is_word(c[pos]);
        let mut a = pos;
        while a > 0 && is_word(c[a - 1]) == want {
            a -= 1;
        }
        let mut b = pos + 1;
        while b < c.len() && is_word(c[b]) == want {
            b += 1;
        }
        self.anchor = a;
        self.caret = b;
    }
    /// Delete the selection, or what `m` jumps over.
    pub fn delete(&mut self, m: Move) {
        let (a, b) = self.selection();
        if a != b {
            return self.replace(a, b, "");
        }
        let t = self.to(m);
        self.replace(t.min(self.caret), t.max(self.caret), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_and_deleting_polish() {
        let mut t = TextBox::default();
        for s in ["ż", "ó", "ł", "w", "\n"] {
            t.insert(s);
        }
        assert_eq!((t.text.as_str(), t.caret), ("żółw", 4));
        t.delete(Move::Left);
        t.go(Move::Start, false);
        t.delete(Move::Right);
        assert_eq!((t.text.as_str(), t.caret), ("ół", 0));
    }

    #[test]
    fn undo_redo_and_clear_work() {
        let mut t = TextBox::default();
        for ch in ["h", "i", " ", "t", "h", "e", "r", "e"] {
            t.insert(ch);
        }
        assert_eq!(t.text, "hi there");
        assert!(t.undo());
        assert_eq!(t.text, "hi ");
        assert!(t.redo());
        assert_eq!(t.text, "hi there");
        t.clear();
        assert_eq!(t.text, "");
        assert!(t.undo());
        assert_eq!(t.text, "hi there");
    }
    #[test]
    fn selections() {
        let mut t = TextBox::new("one two three");
        t.go(Move::WordLeft, true);
        assert_eq!(t.selected(), "three");
        t.insert("3");
        assert_eq!(t.text, "one two 3");
        t.select_all();
        t.go(Move::Left, false);
        assert_eq!((t.caret, t.selected().as_str()), (0, ""));
        t.go(Move::WordRight, false);
        assert_eq!(t.caret, 4);
        t.delete(Move::WordRight);
        assert_eq!(t.text, "one 3");
        t.insert("a\r\nb");
        assert_eq!(t.text, "one a b3");
    }
    #[test]
    fn several_lines() {
        let mut t = TextBox::new("ab");
        t.go(Move::Left, false);
        t.insert_lines("1\r\n2\r3\u{0}\t", 100);
        assert_eq!((t.text.as_str(), t.caret), ("a1\n2\n3    b", 10));
        t.select_all();
        t.insert_lines("żółw", 3);
        assert_eq!(t.text, "żół", "what is replaced makes room");
        t.insert_lines("x", 3);
        assert_eq!(t.text, "żół");
    }
}
