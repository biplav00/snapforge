use gpui::{Keystroke, Modifiers};
use snapforge_storage::config::AppConfig;

use super::tools::{SIZES, TOOLS, Tool};

const MAC: bool = cfg!(target_os = "macos");
const PLAIN: &str = "`1234567890-=[]\\;',./";
const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Tool(Tool),
    Color([u8; 3]),
    Width(u8),
    ToggleStyle,
    Undo,
    Redo,
    Copy,
    Save,
    Cancel,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
struct Chord {
    key: String,
    modifiers: Modifiers,
}

pub struct Shortcuts(Vec<(Command, Chord)>);

impl Shortcuts {
    pub fn new(config: &AppConfig) -> Self {
        let mut all = Vec::new();
        let mut add = |command, section: &str, id: &str, default: &str| {
            let stored = config.extra.get("hotkeys").map(|keys| &keys[section][id]);
            let stored = stored.and_then(|chord| chord.as_str());
            all.extend(
                stored
                    .and_then(parse)
                    .or_else(|| parse(default))
                    .map(|chord| (command, chord)),
            );
        };
        add(Command::Quit, "actions", "forcequit", "Cmd+Shift+C");
        add(Command::Redo, "actions", "redo", "Cmd+Shift+Z");
        add(Command::Undo, "actions", "undo", "Cmd+Z");
        add(Command::Save, "actions", "save", "Cmd+S");
        add(Command::Copy, "actions", "copy", "Cmd+C");
        add(Command::Cancel, "actions", "cancel", "Escape");
        for ((_, width), (id, key)) in
            SIZES
                .iter()
                .zip([("small", "1"), ("medium", "2"), ("large", "3")])
        {
            add(Command::Width(*width), "sizes", id, key);
        }
        for tool in TOOLS {
            add(
                Command::Tool(tool.tool),
                "tools",
                tool.config_id,
                tool.default_key,
            );
        }
        Self(all)
    }

    pub fn find(&self, pressed: &Keystroke) -> Option<Command> {
        let same = |(_, chord): &&(Command, Chord)| chord.matches(pressed);
        self.0.iter().find(same).map(|(command, _)| *command)
    }

    pub fn label(&self, command: Command) -> String {
        let chord = self.0.iter().find(|(c, _)| *c == command);
        chord.map_or_else(String::new, |(_, chord)| chord.label())
    }
}

fn parse(text: &str) -> Option<Chord> {
    let text = text.replace(' ', "").to_lowercase();
    let (text, plus) = match text.strip_suffix('+') {
        Some(rest) => (rest.trim_end_matches('+'), true),
        None => (text.as_str(), false),
    };
    let mut modifiers = Modifiers::default();
    let mut key = plus.then(|| "+".to_string());
    for token in text.split('+').filter(|token| !token.is_empty()) {
        match token {
            "cmd" | "command" if MAC => modifiers.platform = true,
            "cmd" | "command" => modifiers.control = true,
            "ctrl" | "control" if MAC => modifiers.control = true,
            "ctrl" | "control" => modifiers.platform = true,
            "alt" | "opt" | "option" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "esc" => key = Some("escape".into()),
            "return" => key = Some("enter".into()),
            "del" => key = Some("delete".into()),
            "pgup" => key = Some("pageup".into()),
            "pgdown" => key = Some("pagedown".into()),
            "plus" => key = Some("+".into()),
            "escape" | "enter" | "space" | "tab" | "backspace" | "delete" | "left" | "right"
            | "up" | "down" | "home" | "end" | "pageup" | "pagedown" => key = Some(token.into()),
            _ if token.chars().count() == 1 => key = Some(token.into()),
            _ if token.strip_prefix('f').is_some_and(is_number) => key = Some(token.into()),
            _ => return None,
        }
    }
    key.map(|key| Chord { key, modifiers })
}

fn is_number(text: &str) -> bool {
    text.parse::<u8>().is_ok()
}

impl Chord {
    fn matches(&self, pressed: &Keystroke) -> bool {
        let modifiers = Modifiers {
            function: false,
            ..pressed.modifiers
        };
        if pressed.key == self.key && modifiers == self.modifiers {
            return true;
        }
        let with_shift = Modifiers {
            shift: true,
            ..modifiers
        };
        self.modifiers == with_shift && unshifted(&pressed.key) == Some(&self.key)
    }

    fn label(&self) -> String {
        let held = self.modifiers;
        let mut label = String::new();
        for (is_held, mac, other) in [
            (held.control, "⌃", "Ctrl+"),
            (held.alt, "⌥", "Alt+"),
            (held.shift, "⇧", "Shift+"),
            (held.platform, "⌘", "Win+"),
        ] {
            if is_held {
                label.push_str(if MAC { mac } else { other });
            }
        }
        let name = match self.key.as_str() {
            "escape" => "Esc",
            "left" => "←",
            "right" => "→",
            "up" => "↑",
            "down" => "↓",
            key if key.chars().count() == 1 || key.starts_with('f') => {
                return label + &key.to_uppercase();
            }
            key => {
                let (first, rest) = key.split_at(1);
                return label + &first.to_uppercase() + rest;
            }
        };
        label + name
    }
}

fn unshifted(symbol: &str) -> Option<&'static str> {
    let index = SHIFTED.find(symbol).filter(|_| symbol.len() == 1)?;
    PLAIN.get(index..=index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = if MAC { "cmd" } else { "ctrl" };

    fn config(hotkeys: &str) -> AppConfig {
        serde_json::from_str(&format!(r#"{{"hotkeys":{hotkeys}}}"#)).unwrap()
    }

    fn press(shortcuts: &Shortcuts, keys: &str) -> Option<Command> {
        shortcuts.find(&Keystroke::parse(keys.to_string().leak()).unwrap())
    }

    #[test]
    fn the_defaults_are_the_old_ones() {
        let keys = Shortcuts::new(&AppConfig::default());
        for (key, tool) in "arcldfthbnim".chars().zip(TOOLS) {
            assert_eq!(
                press(&keys, &key.to_string()),
                Some(Command::Tool(tool.tool))
            );
        }
        for (key, width) in [("1", 1), ("2", 2), ("3", 4)] {
            assert_eq!(press(&keys, key), Some(Command::Width(width)));
        }
        for (chord, command) in [
            (format!("{CMD}-s"), Command::Save),
            (format!("{CMD}-c"), Command::Copy),
            (format!("{CMD}-z"), Command::Undo),
            (format!("{CMD}-shift-z"), Command::Redo),
            (format!("{CMD}-shift-c"), Command::Quit),
            ("escape".into(), Command::Cancel),
        ] {
            assert_eq!(press(&keys, &chord), Some(command), "{chord}");
        }
        assert_eq!(press(&keys, "alt-a"), None);
        assert_eq!(press(&keys, "shift-a"), None);
    }

    #[test]
    fn stored_keys_win_and_unusable_ones_fall_back() {
        let keys = Shortcuts::new(&config(
            r#"{"tools":{"arrow":"Shift+1","rect":"F5","text":"Cmd++","line":"Hyper+Q","blur":7},
                "actions":{"save":"Cmd + Alt + Return","redo":"Cmd+Shift"}}"#,
        ));
        assert_eq!(press(&keys, "a"), None);
        assert_eq!(press(&keys, "shift-1"), Some(Command::Tool(Tool::Arrow)));
        assert_eq!(press(&keys, "!"), Some(Command::Tool(Tool::Arrow)));
        assert_eq!(press(&keys, "f5"), Some(Command::Tool(Tool::Rectangle)));
        assert_eq!(press(&keys, "l"), Some(Command::Tool(Tool::Line)));
        assert_eq!(press(&keys, "b"), Some(Command::Tool(Tool::Redact)));
        let plus = Keystroke {
            key: "+".into(),
            modifiers: Modifiers {
                platform: MAC,
                control: !MAC,
                ..Modifiers::default()
            },
            key_char: None,
        };
        assert_eq!(keys.find(&plus), Some(Command::Tool(Tool::Text)));
        assert_eq!(
            press(&keys, &format!("{CMD}-alt-enter")),
            Some(Command::Save)
        );
        assert_eq!(press(&keys, &format!("{CMD}-shift-z")), Some(Command::Redo));
    }

    #[test]
    fn labels_read_like_the_system_menus() {
        let keys = Shortcuts::new(&config(r#"{"actions":{"copy":"Cmd+Backspace"}}"#));
        assert_eq!(keys.label(Command::Cancel), "Esc");
        assert_eq!(keys.label(Command::Tool(Tool::Arrow)), "A");
        let (redo, copy) = if MAC {
            ("⇧⌘Z", "⌘Backspace")
        } else {
            ("Ctrl+Shift+Z", "Ctrl+Backspace")
        };
        assert_eq!(keys.label(Command::Redo), redo);
        assert_eq!(keys.label(Command::Copy), copy);
    }
}
