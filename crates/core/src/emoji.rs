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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KaomojiCat {
    Recent = 0,
    Happy = 1,
    Shrug = 2,
    Love = 3,
    Cute = 4,
    Cool = 5,
    Flip = 6,
    Sad = 7,
}
impl KaomojiCat {
    pub const ALL: [KaomojiCat; 8] = [Self::Recent, Self::Happy, Self::Shrug, Self::Love, Self::Cute, Self::Cool, Self::Flip, Self::Sad];
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Happy => "Happy",
            Self::Shrug => "Shrug",
            Self::Love => "Love",
            Self::Cute => "Cute",
            Self::Cool => "Cool",
            Self::Flip => "Tableflip",
            Self::Sad => "Sad",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolCat {
    Recent = 0,
    Arrows = 1,
    Math = 2,
    Currency = 3,
    Punctuation = 4,
    Greek = 5,
    Shapes = 6,
    Check = 7,
}
impl SymbolCat {
    pub const ALL: [SymbolCat; 8] = [Self::Recent, Self::Arrows, Self::Math, Self::Currency, Self::Punctuation, Self::Greek, Self::Shapes, Self::Check];
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Arrows => "Arrows",
            Self::Math => "Math",
            Self::Currency => "Currency",
            Self::Punctuation => "Punctuation",
            Self::Greek => "Greek",
            Self::Shapes => "Shapes",
            Self::Check => "Marks",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct KaomojiEntry {
    pub art: &'static str,
    pub cat: KaomojiCat,
    pub name: &'static str,
    pub keywords: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct SymbolEntry {
    pub glyph: &'static str,
    pub cat: SymbolCat,
    pub name: &'static str,
    pub keywords: &'static str,
}

/// Persisted local emoji, kaomoji & symbol history (`emoji.json`), cleared by *Delete what is saved*.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmojiHistory {
    pub recent: Vec<String>,
    pub recent_kaomoji: Vec<String>,
    pub recent_symbols: Vec<String>,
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

    pub fn record_kaomoji(&mut self, art: &str) {
        let g = art.trim();
        if g.is_empty() {
            return;
        }
        self.recent_kaomoji.retain(|x| x != g);
        self.recent_kaomoji.insert(0, g.to_string());
        self.recent_kaomoji.truncate(MAX_RECENT);
    }

    pub fn record_symbol(&mut self, sym: &str) {
        let g = sym.trim();
        if g.is_empty() {
            return;
        }
        self.recent_symbols.retain(|x| x != g);
        self.recent_symbols.insert(0, g.to_string());
        self.recent_symbols.truncate(MAX_RECENT);
    }

    pub fn clear(&mut self) {
        self.recent.clear();
        self.recent_kaomoji.clear();
        self.recent_symbols.clear();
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

macro_rules! k {
    ($a:expr, $c:ident, $n:expr, $kw:expr) => {
        KaomojiEntry { art: $a, cat: KaomojiCat::$c, name: $n, keywords: $kw }
    };
}

pub const ALL_KAOMOJI: &[KaomojiEntry] = &[
    // Happy
    k!("(⌒‿⌒)", Happy, "Happy smile", "happy joy sourire content"),
    k!("(＾▽＾)", Happy, "Big grin", "happy laugh rire joie"),
    k!("(ﾉ◕ヮ◕)ﾉ*:･ﾟ✧", Happy, "Sparkle joy", "happy magic sparkle etoile joie"),
    k!("\\(^o^)/", Happy, "Hooray", "cheer yay youpi bravo"),
    k!("(≧▽≦)", Happy, "Excited", "happy excited content"),
    k!("(●'◡'●)", Happy, "Warm smile", "smile cute sourire"),
    k!("ヽ(>∀<☆)ノ", Happy, "Star cheer", "happy star fete"),
    k!("( ´ ▽ ` )ﾉ", Happy, "Wave hi", "hello hi wave salut coucou"),
    k!("(^_^)v", Happy, "Peace sign", "peace victory paix"),
    k!("(*^▽^*)", Happy, "Blush grin", "happy blush sourire"),
    // Shrug
    k!("¯\\_(ツ)_/¯", Shrug, "Shrug", "shrug dunno idk bof hausser epaules"),
    k!("¯\\_(◉‿◉)_/¯", Shrug, "Wide shrug", "shrug dunno confused"),
    k!("┐(￣ヘ￣)┌", Shrug, "Whatever", "shrug whatever bof"),
    k!("╮(╯▽╰)╭", Shrug, "Oh well", "shrug oh well tant pis"),
    k!("乁( ⁰͡ Ĺ̯ ⁰͡ ) ㄏ", Shrug, "Weird shrug", "shrug funny drole"),
    k!("(◔_◔)", Shrug, "Eye roll", "eyeroll meh bof"),
    k!("(ー_ー)!!", Shrug, "Unimpressed", "meh blank blase"),
    k!("(¬_¬)", Shrug, "Side eye", "suspicious side eye mefiant"),
    // Love
    k!("(♡˙︶˙♡)", Love, "Heart smile", "love heart amour coeur"),
    k!("(づ￣ ³￣)づ", Love, "Hug kiss", "hug kiss love calin bisou"),
    k!("(｡♥‿♥｡)", Love, "Heart eyes", "love crush amour"),
    k!("♡(ŐωŐ人)", Love, "Adore", "love cute amour"),
    k!("( ˘ ³˘)♥", Love, "Blow kiss", "kiss love bisou"),
    k!("(づ｡◕‿‿◕｡)づ", Love, "Big hug", "hug calin"),
    k!("(っ´▽`)っ", Love, "Open arms hug", "hug calin"),
    k!("♥‿♥", Love, "In love", "love coeur"),
    // Cute
    k!("(◕‿◕✿)", Cute, "Flower cute", "cute flower kawaii fleur mignon"),
    k!("(｡•́︿•̀｡)", Cute, "Pout", "cute pout boude"),
    k!("ʕ•ᴥ•ʔ", Cute, "Bear", "bear cute ours mignon"),
    k!("(=^･ω･^=)", Cute, "Cat", "cat kitty chat mignon"),
    k!("(・∀・)", Cute, "Simple cute", "cute simple"),
    k!("(ง'̀-'́)ง", Cute, "Tiny fight", "fight determined courage"),
    k!("uwu", Cute, "UwU", "uwu cute mignon"),
    k!("(⁎˃ᴗ˂⁎)", Cute, "Blush joy", "cute blush mignon"),
    k!("(つ✧ω✧)つ", Cute, "Sparkle hug", "hug sparkle cute"),
    k!("ฅ^•ﻌ•^ฅ", Cute, "Kitty paws", "cat paws chat"),
    // Cool
    k!("( •_•)>⌐■-■", Cool, "Put on shades", "cool sunglasses lunettes"),
    k!("(⌐■_■)", Cool, "Deal with it", "cool shades sunglasses classe"),
    k!("ಠ_ಠ", Cool, "Look of disapproval", "stare disapprove serious regard"),
    k!("( ͡° ͜ʖ ͡°)", Cool, "Lenny face", "lenny smirk sly malin"),
    k!("(▀̿Ĺ̯▀̿ ̿)", Cool, "Boss", "cool boss shades"),
    k!("(☞ﾟヮﾟ)☞", Cool, "Finger guns right", "point ayy cool"),
    k!("☜(ﾟヮﾟ☜)", Cool, "Finger guns left", "point ayy cool"),
    k!("( •̀ ω •́ )✧", Cool, "Confident", "confident cool pret"),
    // Tableflip / Angry
    k!("(╯°□°)╯︵ ┻━┻", Flip, "Table flip", "flip table angry rage colere"),
    k!("┬─┬ノ( º _ ºノ)", Flip, "Put table back", "table calm respect poser"),
    k!("┻━┻ ︵ヽ(`Д´)ﾉ︵ ┻━┻", Flip, "Double table flip", "flip angry rage double"),
    k!("(ノಠ益ಠ)ノ彡┻━┻", Flip, "Rage flip", "angry flip rage"),
    k!("(ง •̀_•́)ง", Flip, "Ready to fight", "fight angry pret"),
    k!("(╬ಠ益ಠ)", Flip, "Furious", "angry mad furieux"),
    k!("(；一_一)", Flip, "Annoyed", "annoyed agace"),
    // Sad
    k!("(╥_╥)", Sad, "Crying", "cry sad pleure triste"),
    k!("(T_T)", Sad, "Tears", "sad cry triste"),
    k!("(ಥ﹏ಥ)", Sad, "Sobbing", "cry sad pleure"),
    k!("(っ- ‸ – ς)", Sad, "Tired sad", "tired sad fatigue triste"),
    k!("(；′⌒`)", Sad, "Disappointed", "sad disappointed decu"),
    k!("(×_×)", Sad, "Knocked out", "dead dizzy ko"),
    k!("(o_O)", Sad, "Confused", "confused shock surpris"),
    k!("(⊙_⊙;)", Sad, "Shocked", "shock surprised choque"),
];

macro_rules! s {
    ($g:expr, $c:ident, $n:expr, $kw:expr) => {
        SymbolEntry { glyph: $g, cat: SymbolCat::$c, name: $n, keywords: $kw }
    };
}

pub const ALL_SYMBOLS: &[SymbolEntry] = &[
    // Arrows
    s!("→", Arrows, "Right arrow", "arrow right fleche droite"),
    s!("←", Arrows, "Left arrow", "arrow left fleche gauche"),
    s!("↑", Arrows, "Up arrow", "arrow up fleche haut"),
    s!("↓", Arrows, "Down arrow", "arrow down fleche bas"),
    s!("↔", Arrows, "Left-right arrow", "arrow both fleche"),
    s!("↕", Arrows, "Up-down arrow", "arrow vertical fleche"),
    s!("↗", Arrows, "Up-right arrow", "arrow northeast"),
    s!("↘", Arrows, "Down-right arrow", "arrow southeast"),
    s!("↙", Arrows, "Down-left arrow", "arrow southwest"),
    s!("↖", Arrows, "Up-left arrow", "arrow northwest"),
    s!("⇒", Arrows, "Double right arrow", "implies arrow"),
    s!("⇐", Arrows, "Double left arrow", "arrow double"),
    s!("⇔", Arrows, "Double both arrow", "iff equivalent"),
    s!("↩", Arrows, "Return arrow", "enter return retour"),
    s!("↻", Arrows, "Clockwise arrow", "refresh reload"),
    s!("↺", Arrows, "Counter-clockwise", "undo"),
    // Math
    s!("±", Math, "Plus-minus", "math plus minus"),
    s!("×", Math, "Multiply", "math times mult fois"),
    s!("÷", Math, "Divide", "math division"),
    s!("≠", Math, "Not equal", "math diff different"),
    s!("≈", Math, "Approximately", "math approx environ"),
    s!("≤", Math, "Less or equal", "math leq"),
    s!("≥", Math, "Greater or equal", "math geq"),
    s!("∞", Math, "Infinity", "math infini"),
    s!("√", Math, "Square root", "math sqrt racine"),
    s!("∑", Math, "Sum", "math sigma somme"),
    s!("∏", Math, "Product", "math pi produit"),
    s!("∫", Math, "Integral", "math integral"),
    s!("∂", Math, "Partial derivative", "math partial"),
    s!("°", Math, "Degree", "temp angle degre"),
    s!("‰", Math, "Per mille", "percent math"),
    s!("½", Math, "One half", "fraction half demi"),
    s!("¼", Math, "One quarter", "fraction quarter quart"),
    s!("¾", Math, "Three quarters", "fraction"),
    s!("²", Math, "Squared", "power square carre"),
    s!("³", Math, "Cubed", "power cube"),
    // Currency
    s!("€", Currency, "Euro", "currency money euro"),
    s!("$", Currency, "Dollar", "currency money dollar"),
    s!("£", Currency, "Pound", "currency money livre"),
    s!("¥", Currency, "Yen", "currency money yen"),
    s!("₹", Currency, "Rupee", "currency money rupee"),
    s!("₩", Currency, "Won", "currency money won"),
    s!("₿", Currency, "Bitcoin", "crypto btc bitcoin"),
    s!("¢", Currency, "Cent", "currency cent"),
    s!("₽", Currency, "Ruble", "currency ruble"),
    s!("₺", Currency, "Lira", "currency lira"),
    // Punctuation & Legal
    s!("—", Punctuation, "Em dash", "dash tiret"),
    s!("–", Punctuation, "En dash", "dash tiret"),
    s!("…", Punctuation, "Ellipsis", "dots points"),
    s!("•", Punctuation, "Bullet", "dot point puce"),
    s!("·", Punctuation, "Middle dot", "dot point"),
    s!("«", Punctuation, "Left guillemet", "quote french guillemet"),
    s!("»", Punctuation, "Right guillemet", "quote french guillemet"),
    s!("“", Punctuation, "Left double quote", "quote"),
    s!("”", Punctuation, "Right double quote", "quote"),
    s!("©", Punctuation, "Copyright", "legal droit"),
    s!("®", Punctuation, "Registered", "trademark marque"),
    s!("™", Punctuation, "Trademark", "brand marque"),
    s!("§", Punctuation, "Section", "legal paragraphe"),
    s!("¶", Punctuation, "Pilcrow", "paragraph"),
    s!("†", Punctuation, "Dagger", "footnote"),
    s!("№", Punctuation, "Numero", "number numero"),
    // Greek
    s!("α", Greek, "Alpha", "greek alpha"),
    s!("β", Greek, "Beta", "greek beta"),
    s!("γ", Greek, "Gamma", "greek gamma"),
    s!("δ", Greek, "Delta", "greek delta"),
    s!("Δ", Greek, "Capital Delta", "greek delta diff"),
    s!("ε", Greek, "Epsilon", "greek epsilon"),
    s!("θ", Greek, "Theta", "greek theta angle"),
    s!("λ", Greek, "Lambda", "greek lambda"),
    s!("μ", Greek, "Mu / Micro", "greek mu micro"),
    s!("π", Greek, "Pi", "greek pi math"),
    s!("σ", Greek, "Sigma", "greek sigma"),
    s!("τ", Greek, "Tau", "greek tau"),
    s!("φ", Greek, "Phi", "greek phi"),
    s!("ω", Greek, "Omega", "greek omega"),
    s!("Ω", Greek, "Ohm / Omega", "greek omega ohm"),
    // Shapes & Box
    s!("■", Shapes, "Black square", "square box carre"),
    s!("□", Shapes, "White square", "square box carre"),
    s!("●", Shapes, "Black circle", "circle dot rond"),
    s!("○", Shapes, "White circle", "circle rond"),
    s!("▲", Shapes, "Up triangle", "triangle"),
    s!("▼", Shapes, "Down triangle", "triangle"),
    s!("◆", Shapes, "Black diamond", "diamond losange"),
    s!("◇", Shapes, "White diamond", "diamond losange"),
    s!("★", Shapes, "Black star", "star etoile"),
    s!("☆", Shapes, "White star", "star etoile"),
    s!("♠", Shapes, "Spade", "card pique"),
    s!("♣", Shapes, "Club", "card trefle"),
    s!("♥", Shapes, "Heart", "card coeur"),
    s!("♦", Shapes, "Diamond suit", "card carreau"),
    s!("♪", Shapes, "Music note", "music note musique"),
    s!("♫", Shapes, "Beamed notes", "music note musique"),
    // Check & Marks
    s!("✓", Check, "Check mark", "check ok oui valide"),
    s!("✔", Check, "Heavy check", "check ok valide"),
    s!("✕", Check, "Cross", "x close no croix"),
    s!("✖", Check, "Heavy cross", "x close no croix"),
    s!("⚠", Check, "Warning", "warn alert attention"),
    s!("⚡", Check, "Lightning", "fast bolt eclair"),
    s!("⌘", Check, "Command key", "mac cmd command"),
    s!("⌥", Check, "Option key", "mac alt option"),
    s!("⇧", Check, "Shift key", "shift maj"),
    s!("⌃", Check, "Control key", "ctrl control"),
    s!("⏎", Check, "Return symbol", "enter return"),
    s!("⌫", Check, "Backspace", "delete backspace"),
];

pub fn search_kaomoji(query: &str, cat: KaomojiCat, history: &EmojiHistory) -> Vec<EmojiHit> {
    let q = query.trim().to_ascii_lowercase();
    if !q.is_empty() {
        let tokens: Vec<&str> = q.split_whitespace().collect();
        return ALL_KAOMOJI
            .iter()
            .filter(|e| {
                let hay = format!("{} {}", e.name.to_ascii_lowercase(), e.keywords);
                tokens.iter().all(|t| hay.contains(t))
            })
            .map(|e| EmojiHit { glyph: e.art.to_string(), name: e.name.to_string() })
            .collect();
    }
    if cat == KaomojiCat::Recent {
        if !history.recent_kaomoji.is_empty() {
            return history
                .recent_kaomoji
                .iter()
                .map(|g| {
                    let name = ALL_KAOMOJI.iter().find(|e| e.art == g).map(|e| e.name).unwrap_or("Kaomoji");
                    EmojiHit { glyph: g.clone(), name: name.to_string() }
                })
                .collect();
        }
        return ALL_KAOMOJI.iter().map(|e| EmojiHit { glyph: e.art.to_string(), name: e.name.to_string() }).collect();
    }
    ALL_KAOMOJI.iter().filter(|e| e.cat == cat).map(|e| EmojiHit { glyph: e.art.to_string(), name: e.name.to_string() }).collect()
}

pub fn search_symbols(query: &str, cat: SymbolCat, history: &EmojiHistory) -> Vec<EmojiHit> {
    let q = query.trim().to_ascii_lowercase();
    if !q.is_empty() {
        let tokens: Vec<&str> = q.split_whitespace().collect();
        return ALL_SYMBOLS
            .iter()
            .filter(|e| {
                let hay = format!("{} {}", e.name.to_ascii_lowercase(), e.keywords);
                tokens.iter().all(|t| hay.contains(t))
            })
            .map(|e| EmojiHit { glyph: e.glyph.to_string(), name: e.name.to_string() })
            .collect();
    }
    if cat == SymbolCat::Recent {
        if !history.recent_symbols.is_empty() {
            return history
                .recent_symbols
                .iter()
                .map(|g| {
                    let name = ALL_SYMBOLS.iter().find(|e| e.glyph == g).map(|e| e.name).unwrap_or("Symbol");
                    EmojiHit { glyph: g.clone(), name: name.to_string() }
                })
                .collect();
        }
        return ALL_SYMBOLS.iter().map(|e| EmojiHit { glyph: e.glyph.to_string(), name: e.name.to_string() }).collect();
    }
    ALL_SYMBOLS.iter().filter(|e| e.cat == cat).map(|e| EmojiHit { glyph: e.glyph.to_string(), name: e.name.to_string() }).collect()
}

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

    #[test]
    fn searches_kaomoji_and_symbols() {
        let h = EmojiHistory::default();
        assert!(search_kaomoji("shrug", KaomojiCat::Recent, &h).iter().any(|x| x.glyph.contains("ツ")));
        assert!(search_kaomoji("table", KaomojiCat::Recent, &h).iter().any(|x| x.glyph.contains("┻━┻")));
        assert!(search_symbols("euro", SymbolCat::Recent, &h).iter().any(|x| x.glyph == "€"));
        assert!(search_symbols("infinity", SymbolCat::Recent, &h).iter().any(|x| x.glyph == "∞"));
    }
}
