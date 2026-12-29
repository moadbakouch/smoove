//! C3: Emoji & symbol picker (`Win + .`) — English & French search, recent history, Fitzpatrick skin tones.
use serde::{Deserialize, Serialize};

pub const MAX_RECENT: usize = 36;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiCategory {
    Recent = 0,
    Smileys = 1,
    People = 2,
    Nature = 3,
    Food = 4,
    Activities = 5,
    Objects = 6,
    Symbols = 7,
}

impl EmojiCategory {
    pub const ALL: [EmojiCategory; 8] =
        [EmojiCategory::Recent, EmojiCategory::Smileys, EmojiCategory::People, EmojiCategory::Nature, EmojiCategory::Food, EmojiCategory::Activities, EmojiCategory::Objects, EmojiCategory::Symbols];
    pub fn from_u8(v: u8) -> Self {
        Self::ALL.get(v as usize).copied().unwrap_or(Self::Recent)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EmojiEntry {
    pub glyph: &'static str,
    pub cat: EmojiCategory,
    pub name: &'static str,
    pub keywords: &'static str,
    pub skin: bool,
}

/// Fitzpatrick skin tone modifiers (`0` = default, `1..=5` = light..dark).
pub const TONES: [(&str, u32); 6] = [("", 0xFFCC4D), ("\u{1F3FB}", 0xF7D7C4), ("\u{1F3FC}", 0xE0B596), ("\u{1F3FD}", 0xC6906B), ("\u{1F3FE}", 0x9F6B48), ("\u{1F3FF}", 0x614434)];

/// Apply Fitzpatrick skin tone `0..=5` to an emoji if it supports skin tone modifiers.
pub fn apply_tone(entry: &EmojiEntry, tone: u8) -> String {
    let tone = tone as usize;
    if !entry.skin || tone == 0 || tone >= TONES.len() {
        return entry.glyph.to_string();
    }
    let modifier = TONES[tone].0;
    let base = entry.glyph.trim_end_matches('\u{FE0F}');
    format!("{base}{modifier}")
}

/// Persisted local emoji history (`emoji.json`), cleared by *Delete what is saved*.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmojiHistory {
    pub recent: Vec<String>,
    pub tone: u8,
}

impl EmojiHistory {
    pub fn record(&mut self, glyph: &str) {
        let g = glyph.trim();
        if g.is_empty() {
            return;
        }
        self.recent.retain(|x| x != g);
        self.recent.insert(0, g.to_string());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn clear(&mut self) {
        self.recent.clear();
        self.tone = 0;
    }
}

/// Search result entry ready to display and insert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiHit {
    pub glyph: String,
    pub name: String,
}

/// Return matching emoji/symbols for `query` and `cat`.
/// When `query` is non-empty, searches across all categories in English and French.
pub fn search(query: &str, cat: EmojiCategory, history: &EmojiHistory) -> Vec<EmojiHit> {
    let q = query.trim().to_ascii_lowercase();
    let tone = history.tone.min(5);
    if !q.is_empty() {
        let tokens: Vec<&str> = q.split_whitespace().collect();
        let mut out = Vec::new();
        for e in ALL {
            let hay = format!("{} {}", e.name.to_ascii_lowercase(), e.keywords);
            if tokens.iter().all(|t| hay.contains(t)) {
                out.push(EmojiHit { glyph: apply_tone(e, tone), name: e.name.to_string() });
            }
        }
        return out;
    }
    if cat == EmojiCategory::Recent {
        let mut out: Vec<EmojiHit> = history
            .recent
            .iter()
            .map(|g| {
                let name = ALL.iter().find(|e| e.glyph == g || apply_tone(e, tone) == *g).map_or_else(|| g.clone(), |e| e.name.to_string());
                EmojiHit { glyph: g.clone(), name }
            })
            .collect();
        if out.is_empty() {
            // Sensible starter set when history is empty.
            for e in ALL.iter().take(36) {
                out.push(EmojiHit { glyph: apply_tone(e, tone), name: e.name.to_string() });
            }
        }
        return out;
    }
    ALL.iter().filter(|e| e.cat == cat).map(|e| EmojiHit { glyph: apply_tone(e, tone), name: e.name.to_string() }).collect()
}

macro_rules! e {
    ($g:expr, $c:ident, $n:expr, $k:expr) => {
        EmojiEntry { glyph: $g, cat: EmojiCategory::$c, name: $n, keywords: $k, skin: false }
    };
    ($g:expr, $c:ident, $n:expr, $k:expr, skin) => {
        EmojiEntry { glyph: $g, cat: EmojiCategory::$c, name: $n, keywords: $k, skin: true }
    };
}

/// Curated Unicode emoji, symbols, and arrows with English and French keywords (Unicode data, Unicode-3.0).
pub const ALL: &[EmojiEntry] = &[
    // Smileys & Emotion
    e!("😀", Smileys, "Grinning", "smile happy grin sourire heureux joie"),
    e!("😃", Smileys, "Big smile", "happy joy smile sourire grand"),
    e!("😄", Smileys, "Smiling eyes", "happy laugh smile rire joie"),
    e!("😁", Smileys, "Beaming", "grin teeth happy sourire"),
    e!("😆", Smileys, "Laughing", "haha lol laugh rire mdr"),
    e!("😅", Smileys, "Sweat smile", "phew nervous relief sueur ouf"),
    e!("🤣", Smileys, "ROFL", "laugh crying floor lol mdr ptdr rire"),
    e!("😂", Smileys, "Tears of joy", "laugh cry lol mdr rire larmes"),
    e!("🙂", Smileys, "Slightly smiling", "smile okay content sourire"),
    e!("🙃", Smileys, "Upside down", "sarcasm silly renverse"),
    e!("😉", Smileys, "Wink", "flirt joke clin oeil"),
    e!("😊", Smileys, "Blush", "happy warm shy sourire rougir"),
    e!("😇", Smileys, "Halo", "angel innocent ange"),
    e!("🥰", Smileys, "Smiling with hearts", "love adore amour coeurs"),
    e!("😍", Smileys, "Heart eyes", "love crush amour yeux coeur"),
    e!("🤩", Smileys, "Star struck", "wow excited etoiles"),
    e!("😘", Smileys, "Blowing a kiss", "love kiss bisou amour"),
    e!("😋", Smileys, "Yum", "delicious tasty miam"),
    e!("😛", Smileys, "Tongue", "playful silly langue"),
    e!("😜", Smileys, "Winking tongue", "crazy playful fou langue"),
    e!("🤪", Smileys, "Zany", "goofy wild fou"),
    e!("🤨", Smileys, "Raised eyebrow", "skeptic doubt suspect doute"),
    e!("🧐", Smileys, "Monocle", "inspect thinking curieux"),
    e!("🤓", Smileys, "Nerd", "glasses geek intello lunettes"),
    e!("😎", Smileys, "Sunglasses", "cool chill lunettes soleil"),
    e!("🥳", Smileys, "Party", "celebrate birthday fete anniversaire"),
    e!("😏", Smileys, "Smirk", "sly smug malin"),
    e!("😒", Smileys, "Unamused", "meh annoyed blase"),
    e!("😞", Smileys, "Disappointed", "sad down decu triste"),
    e!("😔", Smileys, "Pensive", "sad sorry triste pensif"),
    e!("😟", Smileys, "Worried", "anxious concern inquiet"),
    e!("😕", Smileys, "Confused", "unsure confus"),
    e!("🙁", Smileys, "Frowning", "sad frown triste"),
    e!("😣", Smileys, "Persevering", "struggle effort"),
    e!("😖", Smileys, "Confounded", "frustrated frustre"),
    e!("😫", Smileys, "Tired", "exhausted fatigue"),
    e!("😩", Smileys, "Weary", "ugh tired epuise"),
    e!("🥺", Smileys, "Pleading", "puppy eyes please supplie"),
    e!("😢", Smileys, "Cry", "sad tear pleure larme triste"),
    e!("😭", Smileys, "Loudly crying", "sob sad pleure beaucoup"),
    e!("😤", Smileys, "Triumph", "huff angry fier enerve"),
    e!("😠", Smileys, "Angry", "mad grr colere fache"),
    e!("😡", Smileys, "Rage", "furious red furieux colere"),
    e!("🤬", Smileys, "Swearing", "curse mad jurer colere"),
    e!("🤯", Smileys, "Exploding head", "mind blown choc explosion"),
    e!("😳", Smileys, "Flushed", "embarrassed surprised gene"),
    e!("🥵", Smileys, "Hot", "heat sweat chaud"),
    e!("🥶", Smileys, "Cold", "freezing ice froid gele"),
    e!("😱", Smileys, "Scream", "shock fear peur cri"),
    e!("😨", Smileys, "Fearful", "scared peur"),
    e!("😰", Smileys, "Anxious", "nervous sweat stress"),
    e!("🤔", Smileys, "Thinking", "hmm wonder reflechir pense"),
    e!("🤫", Smileys, "Shushing", "quiet secret chut silence"),
    e!("🤭", Smileys, "Oops", "giggle hand mouth oups"),
    e!("🫡", Smileys, "Salute", "respect yes sir salut"),
    e!("😶", Smileys, "No mouth", "speechless silence muet"),
    e!("😐", Smileys, "Neutral", "blank meh neutre"),
    e!("😑", Smileys, "Expressionless", "deadpan blase"),
    e!("😬", Smileys, "Grimacing", "awkward yikes malaise"),
    e!("🙄", Smileys, "Rolling eyes", "whatever annoyed yeux ciel"),
    e!("😴", Smileys, "Sleeping", "zzz tired sleep dormir sommeil"),
    e!("🥱", Smileys, "Yawning", "bored sleepy bailler fatigue"),
    e!("🤢", Smileys, "Nauseated", "sick gross malade"),
    e!("🤧", Smileys, "Sneezing", "cold sick eternuer rhume"),
    e!("🤒", Smileys, "Fever", "sick thermometer fievre malade"),
    e!("🤕", Smileys, "Bandage", "hurt injured blesse"),
    e!("🤠", Smileys, "Cowboy", "hat western chapeau"),
    e!("🤡", Smileys, "Clown", "silly joke clown"),
    e!("👻", Smileys, "Ghost", "spooky halloween fantome"),
    e!("💀", Smileys, "Skull", "dead skeleton crane mort"),
    e!("👽", Smileys, "Alien", "space ufo extraterrestre"),
    e!("🤖", Smileys, "Robot", "ai bot machine robot"),
    e!("💩", Smileys, "Poop", "pile caca"),
    e!("❤️", Smileys, "Red heart", "love coeur amour rouge"),
    e!("🧡", Smileys, "Orange heart", "love coeur orange"),
    e!("💛", Smileys, "Yellow heart", "love coeur jaune"),
    e!("💚", Smileys, "Green heart", "love coeur vert"),
    e!("💙", Smileys, "Blue heart", "love coeur bleu"),
    e!("💜", Smileys, "Purple heart", "love coeur violet"),
    e!("🖤", Smileys, "Black heart", "love coeur noir"),
    e!("🤍", Smileys, "White heart", "love coeur blanc"),
    e!("💔", Smileys, "Broken heart", "sad breakup coeur brise"),
    e!("💯", Smileys, "100", "perfect score cent parfait"),
    e!("💢", Smileys, "Anger", "mad colere"),
    e!("💥", Smileys, "Boom", "collision explosion"),
    e!("💫", Smileys, "Dizzy", "star sparkle etoile"),
    e!("💬", Smileys, "Speech bubble", "chat message bulle parler"),
    e!("💭", Smileys, "Thought bubble", "think idee pensee"),
    e!("💤", Smileys, "Zzz", "sleep dormir"),
    // People & Hands (Fitzpatrick skin tone supported)
    e!("👋", People, "Waving hand", "hello hi bye salut bonjour coucou", skin),
    e!("🤚", People, "Raised back of hand", "stop main", skin),
    e!("🖐️", People, "Hand splayed", "five stop main", skin),
    e!("✋", People, "Raised hand", "stop high five main", skin),
    e!("👌", People, "OK hand", "okay good parfait bien", skin),
    e!("🤌", People, "Pinched fingers", "italian chef", skin),
    e!("✌️", People, "Victory", "peace two paix victoire", skin),
    e!("🤞", People, "Crossed fingers", "luck hope chance doigts croises", skin),
    e!("🤟", People, "Love you", "rock amour", skin),
    e!("🤘", People, "Rock on", "metal horns rock", skin),
    e!("🤙", People, "Call me", "shaka phone appel", skin),
    e!("👈", People, "Point left", "left gauche", skin),
    e!("👉", People, "Point right", "right droite", skin),
    e!("👆", People, "Point up", "up haut", skin),
    e!("👇", People, "Point down", "down bas", skin),
    e!("👍", People, "Thumbs up", "yes good like ok pouce bien oui", skin),
    e!("👎", People, "Thumbs down", "no bad dislike non pouce bas", skin),
    e!("✊", People, "Raised fist", "power solid poing", skin),
    e!("👊", People, "Fist bump", "punch bro poing", skin),
    e!("👏", People, "Clapping", "applause bravo applaudir", skin),
    e!("🙌", People, "Raising hands", "celebrate yay bravo mains", skin),
    e!("🫶", People, "Heart hands", "love coeur mains", skin),
    e!("🤝", People, "Handshake", "deal agree accord poigne"),
    e!("🙏", People, "Folded hands", "please thanks pray merci stp priere", skin),
    e!("💪", People, "Flexed biceps", "strong gym muscle fort", skin),
    e!("✍️", People, "Writing hand", "write note ecrire", skin),
    e!("👀", People, "Eyes", "look watch see yeux regarder"),
    e!("🧠", People, "Brain", "smart think cerveau"),
    e!("🙋", People, "Raising hand", "question me moi", skin),
    e!("🤦", People, "Facepalm", "doh sigh depit", skin),
    e!("🤷", People, "Shrug", "idk dunno bof haussement", skin),
    e!("🧑‍💻", People, "Technologist", "dev code programmer developpeur"),
    // Nature & Weather
    e!("🔥", Nature, "Fire", "hot lit flame feu flamme"),
    e!("✨", Nature, "Sparkles", "magic shiny stars etincelles magie"),
    e!("⭐", Nature, "Star", "favorite etoile"),
    e!("🌟", Nature, "Glowing star", "shine etoile brillante"),
    e!("☀️", Nature, "Sun", "sunny bright weather soleil"),
    e!("🌤️", Nature, "Partly sunny", "cloud weather nuage soleil"),
    e!("☁️", Nature, "Cloud", "weather nuage"),
    e!("🌧️", Nature, "Rain", "weather pluie"),
    e!("⛈️", Nature, "Storm", "thunder lightning orage"),
    e!("❄️", Nature, "Snowflake", "cold winter snow neige hiver"),
    e!("⚡", Nature, "Lightning", "fast zap power eclair"),
    e!("🌈", Nature, "Rainbow", "colors arc en ciel"),
    e!("🌙", Nature, "Crescent moon", "night lune nuit"),
    e!("🌍", Nature, "Earth", "world globe terre monde"),
    e!("🌸", Nature, "Cherry blossom", "flower spring fleur printemps"),
    e!("🌹", Nature, "Rose", "flower love fleur rose"),
    e!("🌻", Nature, "Sunflower", "flower tournesol"),
    e!("🌿", Nature, "Herb", "leaf plant feuille plante"),
    e!("🍀", Nature, "Four leaf clover", "luck trefle chance"),
    e!("🌵", Nature, "Cactus", "desert plant"),
    e!("🐶", Nature, "Dog", "puppy pet chien"),
    e!("🐱", Nature, "Cat", "kitty pet chat"),
    e!("🦊", Nature, "Fox", "animal renard"),
    e!("🐻", Nature, "Bear", "animal ours"),
    e!("🐼", Nature, "Panda", "animal panda"),
    e!("🦁", Nature, "Lion", "animal lion"),
    e!("🐸", Nature, "Frog", "animal grenouille"),
    e!("🦋", Nature, "Butterfly", "insect papillon"),
    e!("🐝", Nature, "Bee", "honey abeille"),
    e!("🐧", Nature, "Penguin", "bird linux pingouin"),
    // Food & Drink
    e!("☕", Food, "Coffee", "cafe espresso morning matin"),
    e!("🍵", Food, "Tea", "matcha the"),
    e!("🧋", Food, "Bubble tea", "boba"),
    e!("🍺", Food, "Beer", "drink biere"),
    e!("🍷", Food, "Wine", "drink vin"),
    e!("🥂", Food, "Cheers", "toast celebrate sante"),
    e!("🍕", Food, "Pizza", "food slice pizza"),
    e!("🍔", Food, "Burger", "food hamburger"),
    e!("🍟", Food, "Fries", "food frites"),
    e!("🌮", Food, "Taco", "food mexican"),
    e!("🍣", Food, "Sushi", "food japanese"),
    e!("🍜", Food, "Ramen", "noodles soup nouilles"),
    e!("🥐", Food, "Croissant", "bakery french boulangerie"),
    e!("🍰", Food, "Cake", "dessert birthday gateau"),
    e!("🍪", Food, "Cookie", "snack biscuit"),
    e!("🍫", Food, "Chocolate", "sweet chocolat"),
    e!("🍎", Food, "Apple", "fruit pomme"),
    e!("🍓", Food, "Strawberry", "fruit fraise"),
    e!("🥑", Food, "Avocado", "fruit avocat"),
    // Activities & Gaming
    e!("🎮", Activities, "Video game", "controller gaming play jeu manette"),
    e!("🕹️", Activities, "Joystick", "arcade game jeu"),
    e!("🏆", Activities, "Trophy", "win award prize trophee victoire"),
    e!("🥇", Activities, "Gold medal", "first win medaille or"),
    e!("🎯", Activities, "Target", "bullseye goal cible"),
    e!("⚽", Activities, "Soccer", "football ball ballon"),
    e!("🏀", Activities, "Basketball", "ball sport"),
    e!("🎵", Activities, "Music note", "song audio musique"),
    e!("🎶", Activities, "Musical notes", "song melody musique"),
    e!("🎧", Activities, "Headphones", "audio music casque"),
    e!("🎬", Activities, "Clapper board", "movie film cinema"),
    e!("🎨", Activities, "Palette", "art paint design dessin"),
    e!("🎉", Activities, "Party popper", "celebrate congrats fete bravo"),
    e!("🎊", Activities, "Confetti", "celebrate fete"),
    e!("🎁", Activities, "Gift", "present birthday cadeau"),
    e!("🚀", Activities, "Rocket", "launch fast space fusee"),
    e!("✈️", Activities, "Airplane", "travel flight avion voyage"),
    e!("🚗", Activities, "Car", "drive auto voiture"),
    e!("🏠", Activities, "House", "home maison"),
    // Objects & Tech
    e!("💻", Objects, "Laptop", "computer pc code ordinateur"),
    e!("🖥️", Objects, "Desktop", "monitor screen ecran pc"),
    e!("⌨️", Objects, "Keyboard", "type clavier"),
    e!("🖱️", Objects, "Mouse", "click souris"),
    e!("📱", Objects, "Phone", "mobile smartphone telephone"),
    e!("📷", Objects, "Camera", "photo picture appareil"),
    e!("🔔", Objects, "Bell", "notification alert cloche"),
    e!("🔕", Objects, "Bell slash", "mute silent muet"),
    e!("🔒", Objects, "Lock", "secure private cadenas verrou"),
    e!("🔓", Objects, "Unlock", "open ouvert"),
    e!("🔑", Objects, "Key", "password access cle"),
    e!("🔍", Objects, "Magnifying glass", "search find loupe chercher"),
    e!("💡", Objects, "Light bulb", "idea tip ampoule idee"),
    e!("📌", Objects, "Pushpin", "pin punaise epingler"),
    e!("📎", Objects, "Paperclip", "attach trombone"),
    e!("📝", Objects, "Memo", "note write edit"),
    e!("📁", Objects, "Folder", "directory dossier"),
    e!("📄", Objects, "Page", "file document fichier"),
    e!("📅", Objects, "Calendar", "date schedule calendrier"),
    e!("⏰", Objects, "Alarm clock", "time timer reveil heure"),
    e!("⚙️", Objects, "Gear", "settings config parametres"),
    e!("🛠️", Objects, "Tools", "wrench fix build outils"),
    e!("📦", Objects, "Package", "box delivery colis"),
    e!("🗑️", Objects, "Trash", "delete bin corbeille supprimer"),
    e!("💰", Objects, "Money bag", "cash rich argent"),
    e!("💳", Objects, "Credit card", "pay carte"),
    e!("✅", Objects, "Check mark", "done yes ok valide"),
    e!("❌", Objects, "Cross mark", "no wrong error croix non"),
    e!("⚠️", Objects, "Warning", "alert caution attention"),
    e!("❓", Objects, "Question", "help what question aide"),
    e!("❗", Objects, "Exclamation", "important alert"),
    // Symbols & Arrows
    e!("←", Symbols, "Left arrow", "arrow left fleche gauche"),
    e!("→", Symbols, "Right arrow", "arrow right fleche droite"),
    e!("↑", Symbols, "Up arrow", "arrow up fleche haut"),
    e!("↓", Symbols, "Down arrow", "arrow down fleche bas"),
    e!("↔", Symbols, "Left right arrow", "arrow both fleche"),
    e!("↕", Symbols, "Up down arrow", "arrow vertical fleche"),
    e!("↗", Symbols, "Up right arrow", "arrow external fleche"),
    e!("↘", Symbols, "Down right arrow", "arrow fleche"),
    e!("↵", Symbols, "Return arrow", "enter newline entree"),
    e!("✓", Symbols, "Check", "tick done coche"),
    e!("✗", Symbols, "Cross", "x no croix"),
    e!("★", Symbols, "Filled star", "star etoile"),
    e!("☆", Symbols, "Empty star", "star etoile"),
    e!("•", Symbols, "Bullet", "dot point puce"),
    e!("·", Symbols, "Middle dot", "dot point"),
    e!("—", Symbols, "Em dash", "dash tiret"),
    e!("…", Symbols, "Ellipsis", "dots points suspension"),
    e!("±", Symbols, "Plus minus", "math plus moins"),
    e!("×", Symbols, "Multiply", "times math fois"),
    e!("÷", Symbols, "Divide", "math diviser"),
    e!("≠", Symbols, "Not equal", "math different"),
    e!("≤", Symbols, "Less or equal", "math inferieur"),
    e!("≥", Symbols, "Greater or equal", "math superieur"),
    e!("≈", Symbols, "Approximately", "math environ"),
    e!("∞", Symbols, "Infinity", "math infini"),
    e!("°", Symbols, "Degree", "temp angle degre"),
    e!("€", Symbols, "Euro", "currency money euro"),
    e!("£", Symbols, "Pound", "currency money livre"),
    e!("¥", Symbols, "Yen", "currency money yen"),
    e!("©", Symbols, "Copyright", "legal droit"),
    e!("®", Symbols, "Registered", "trademark marque"),
    e!("™", Symbols, "Trademark", "brand marque"),
    e!("§", Symbols, "Section", "legal paragraphe"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_english_and_french() {
        let h = EmojiHistory::default();
        assert!(search("fire", EmojiCategory::Recent, &h).iter().any(|x| x.glyph == "🔥"));
        assert!(search("coeur", EmojiCategory::Recent, &h).iter().any(|x| x.glyph == "❤️"));
        assert!(search("fleche droite", EmojiCategory::Recent, &h).iter().any(|x| x.glyph == "→"));
    }

    #[test]
    fn applies_skin_tones_only_when_supported() {
        let thumb = ALL.iter().find(|e| e.glyph == "👍").unwrap();
        let fire = ALL.iter().find(|e| e.glyph == "🔥").unwrap();
        assert_eq!(apply_tone(thumb, 0), "👍");
        assert_eq!(apply_tone(thumb, 3), "👍\u{1F3FD}");
        assert_eq!(apply_tone(fire, 3), "🔥");
    }

    #[test]
    fn recent_history_orders_and_caps() {
        let mut h = EmojiHistory::default();
        for i in 0..50 {
            h.record(&format!("e{i}"));
        }
        assert_eq!(h.recent.len(), MAX_RECENT);
        assert_eq!(h.recent[0], "e49");
        h.record("e30");
        assert_eq!(h.recent[0], "e30");
        assert_eq!(h.recent.iter().filter(|x| x.as_str() == "e30").count(), 1);
    }
}
