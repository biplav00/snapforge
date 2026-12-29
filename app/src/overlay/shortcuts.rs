use global_hotkey::hotkey::{HotKey, Modifiers as HotKeyModifiers};
use gpui::{Keystroke, Modifiers};
use serde_json::{Map, Value};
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
    Record,
    WholeScreen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chord {
    key: String,
    modifiers: Modifiers,
}

pub struct Row {
    pub section: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    default: &'static str,
    command: Option<Command>,
}

pub fn rows() -> Vec<Row> {
    let row = |section, id, name, default, command| Row {
        section,
        id,
        name,
        default,
        command,
    };
    let global = |id, name, default| row("global", id, name, default, None);
    let action = |id, name, default, command| row("actions", id, name, default, Some(command));
    let mut rows = vec![
        global("screenshot", "Screenshot", "Cmd+Shift+S"),
        global("fullscreen", "Capture fullscreen", "Cmd+Shift+F"),
        global("record", "Record", "Cmd+Shift+R"),
        global("history", "History", "Cmd+Shift+H"),
        global("preferences", "Preferences", ""),
        action("save", "Save", "Cmd+S", Command::Save),
        action("copy", "Copy", "Cmd+C", Command::Copy),
        action("undo", "Undo", "Cmd+Z", Command::Undo),
        action("redo", "Redo", "Cmd+Shift+Z", Command::Redo),
        action("cancel", "Cancel", "Escape", Command::Cancel),
        action("forcequit", "Force Quit", "Cmd+Shift+C", Command::Quit),
    ];
    rows.extend(TOOLS.map(|tool| {
        let command = Some(Command::Tool(tool.tool));
        row(
            "tools",
            tool.config_id,
            tool.name,
            tool.default_key,
            command,
        )
    }));
    let sizes = [
        ("small", "Small", "1"),
        ("medium", "Medium", "2"),
        ("large", "Large", "3"),
    ];
    rows.extend(
        SIZES
            .iter()
            .zip(sizes)
            .map(|((_, width), (id, name, key))| {
                row("sizes", id, name, key, Some(Command::Width(*width)))
            }),
    );
    rows
}

pub fn global_rows() -> impl Iterator<Item = Row> {
    rows().into_iter().filter(|row| row.section == "global")
}

pub fn screenshot_label(config: &AppConfig) -> String {
    let row = global_rows().find(|row| row.id == "screenshot");
    let chord = row.and_then(|row| row.chord(config));
    chord.map_or_else(String::new, |chord| chord.label())
}

impl Row {
    pub fn chord(&self, config: &AppConfig) -> Option<Chord> {
        let stored = config.extra.get("hotkeys");
        let stored = stored.and_then(|keys| keys[self.section][self.id].as_str());
        stored
            .and_then(parse)
            .filter(|chord| self.refuse(chord).is_none())
            .or_else(|| parse(self.default))
    }

    pub fn refuse(&self, chord: &Chord) -> Option<&'static str> {
        let held = chord.modifiers;
        if self.section != "global" {
            let escape = chord.key == "escape" && !held.modified() && self.id != "cancel";
            return escape.then_some("Esc always cancels");
        }
        let with_modifier = held.control || held.alt || held.platform;
        if !with_modifier && !is_function_key(&chord.key) {
            Some(if MAC {
                "Add ⌘, ⌃ or ⌥, or press Esc"
            } else {
                "Add Ctrl or Alt, or press Esc"
            })
        } else if Some(chord) == parse("Cmd+,").as_ref() {
            Some("Other apps need that one. Try another, or Esc")
        } else if chord.hotkey().is_none() {
            Some("Can’t use that key. Try another, or Esc")
        } else {
            None
        }
    }

    pub fn set(&self, chord: &Chord, config: &mut AppConfig) {
        self.store(chord.stored(), config);
    }

    pub fn reset(&self, config: &mut AppConfig) {
        if self.chord(config) != parse(self.default) {
            self.store(self.default.into(), config);
        }
    }

    fn store(&self, text: String, config: &mut AppConfig) {
        let mut place = config.extra.entry("hotkeys".into()).or_default();
        for key in [self.section, self.id] {
            if !place.is_object() {
                *place = Value::Object(Map::new());
            }
            place = &mut place[key];
        }
        *place = text.into();
    }
}

pub fn clash(config: &AppConfig) -> Option<(String, Chord)> {
    let mut seen: Vec<(Chord, Vec<&str>)> = Vec::new();
    for row in rows() {
        let Some(chord) = row.chord(config) else {
            continue;
        };
        match seen.iter_mut().find(|(other, _)| other.same(&chord)) {
            Some((_, names)) => names.push(row.name),
            None => seen.push((chord, vec![row.name])),
        }
    }
    let (chord, names) = seen.into_iter().find(|(_, names)| names.len() > 1)?;
    let times = match names.len() {
        2 => "twice".to_string(),
        count => format!("{count} times"),
    };
    let text = format!(
        "{} is used {times}: {}.",
        chord.label(),
        names.join(" and ")
    );
    Some((text, chord))
}

pub struct Shortcuts(Vec<(Command, Chord)>);

impl Shortcuts {
    pub fn new(config: &AppConfig) -> Self {
        let rows = rows().into_iter();
        Self(
            rows.filter_map(|row| Some((row.command?, row.chord(config)?)))
                .collect(),
        )
    }

    pub fn find(&self, pressed: &Keystroke) -> Option<Command> {
        let pressed = Chord::from(pressed);
        let same = |(_, chord): &&(Command, Chord)| chord.same(&pressed);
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
            _ if is_function_key(token) => key = Some(token.into()),
            _ => return None,
        }
    }
    key.map(|key| Chord { key, modifiers })
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .is_some_and(|number| number.parse::<u8>().is_ok())
}

impl From<&Keystroke> for Chord {
    fn from(pressed: &Keystroke) -> Self {
        Self {
            key: pressed.key.clone(),
            modifiers: Modifiers {
                function: false,
                ..pressed.modifiers
            },
        }
        .unshifted()
    }
}

impl Chord {
    pub fn same(&self, other: &Self) -> bool {
        self.clone().unshifted() == other.clone().unshifted()
    }

    pub fn is_usable(&self) -> bool {
        parse(&self.stored()).as_ref() == Some(self)
    }

    pub fn hotkey(&self) -> Option<HotKey> {
        let chord = self.clone().unshifted();
        let key = chord.key.parse::<HotKey>().ok()?.key;
        let held = chord.modifiers;
        let mut modifiers = HotKeyModifiers::empty();
        modifiers.set(HotKeyModifiers::CONTROL, held.control);
        modifiers.set(HotKeyModifiers::ALT, held.alt);
        modifiers.set(HotKeyModifiers::SHIFT, held.shift);
        modifiers.set(HotKeyModifiers::META, held.platform);
        Some(HotKey::new(Some(modifiers), key))
    }

    fn unshifted(mut self) -> Self {
        if let Some(key) = unshifted(&self.key) {
            self.key = key.into();
            self.modifiers.shift = true;
        }
        self
    }

    fn stored(&self) -> String {
        let held = self.modifiers;
        let (cmd, ctrl) = if MAC {
            (held.platform, held.control)
        } else {
            (held.control, held.platform)
        };
        let mut text = String::new();
        for (is_held, name) in [
            (cmd, "Cmd+"),
            (ctrl, "Ctrl+"),
            (held.alt, "Alt+"),
            (held.shift, "Shift+"),
        ] {
            if is_held {
                text.push_str(name);
            }
        }
        text + &match self.key.as_str() {
            "+" => "Plus".into(),
            "pageup" => "PageUp".into(),
            "pagedown" => "PageDown".into(),
            key => capitalized(key),
        }
    }

    pub fn label(&self) -> String {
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
            key => return label + &capitalized(key),
        };
        label + name
    }
}

fn capitalized(key: &str) -> String {
    let mut letters = key.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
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

    fn pressed(keys: &str) -> Chord {
        Chord::from(&Keystroke::parse(keys.to_string().leak()).unwrap())
    }

    #[test]
    fn pressed_keys_are_stored_the_way_the_old_app_did() {
        for (keys, stored) in [
            ("a", "A"),
            (&format!("{CMD}-shift-s"), "Cmd+Shift+S"),
            ("alt-f5", "Alt+F5"),
            ("shift-1", "Shift+1"),
            ("!", "Shift+1"),
            ("pageup", "PageUp"),
            ("escape", "Escape"),
            (&format!("{CMD}-space"), "Cmd+Space"),
        ] {
            let chord = pressed(keys);
            assert!(chord.is_usable(), "{keys}");
            assert_eq!(chord.stored(), stored);
        }
        assert!(!pressed("volumeup").is_usable());
    }

    #[test]
    fn the_ids_are_the_old_ones() {
        let ids: Vec<_> = rows().iter().map(|row| row.id).collect();
        assert_eq!(
            ids.join(" "),
            "screenshot fullscreen record history preferences \
             save copy undo redo cancel forcequit \
             arrow rect circle line dottedline freehand text highlight blur steps colorpicker \
             measure small medium large"
        );
    }

    #[test]
    fn a_global_key_needs_a_modifier_and_nothing_is_used_twice() {
        let all = rows();
        let screenshot = &all[0];
        for refused in ["s", "shift-s", &format!("{CMD}-,")] {
            assert!(screenshot.refuse(&pressed(refused)).is_some(), "{refused}");
        }
        for fine in ["f5", "alt-s", &format!("{CMD}-s")] {
            assert!(screenshot.refuse(&pressed(fine)).is_none(), "{fine}");
        }
        assert!(clash(&AppConfig::default()).is_none());
        let twice = config(r#"{"global":{"history":"shift+cmd+r","record":"Cmd+Shift+R"}}"#);
        let (text, _) = clash(&twice).unwrap();
        assert!(
            text.ends_with("is used twice: Record and History."),
            "{text}"
        );
        let across = config(r#"{"global":{"record":"Cmd+C"}}"#);
        let (text, _) = clash(&across).unwrap();
        assert!(text.ends_with("Record and Copy."), "{text}");
        let old_default = config(r#"{"global":{"preferences":"Cmd+,"}}"#);
        assert!(all[4].chord(&old_default).is_none());
    }

    #[test]
    fn the_system_gets_the_same_keys() {
        use global_hotkey::hotkey::Code;
        let main = if MAC {
            HotKeyModifiers::META
        } else {
            HotKeyModifiers::CONTROL
        };
        let shift = HotKeyModifiers::SHIFT;
        for (text, modifiers, key) in [
            ("Cmd+Shift+S", main | shift, Code::KeyS),
            ("Cmd+Plus", main | shift, Code::Equal),
            ("Alt+!", HotKeyModifiers::ALT | shift, Code::Digit1),
            ("Cmd+Return", main, Code::Enter),
            ("F5", HotKeyModifiers::empty(), Code::F5),
        ] {
            let hotkey = parse(text).unwrap().hotkey();
            assert_eq!(hotkey, Some(HotKey::new(Some(modifiers), key)), "{text}");
        }
        for key in "`1234567890-=[]\\;',./abcdefghijklmnopqrstuvwxyz".chars() {
            assert!(parse(&key.to_string()).unwrap().hotkey().is_some(), "{key}");
        }
        for key in
            "escape enter space tab backspace delete left right up down home end pageup pagedown"
                .split(' ')
        {
            assert!(parse(key).unwrap().hotkey().is_some(), "{key}");
        }
        let unknown = parse("Cmd+é").unwrap();
        assert!(rows()[0].refuse(&unknown).is_some());
    }

    #[test]
    fn reset_only_writes_what_differs() {
        let mut config = config(r#"{"tools":{"arrow":"Q"},"later":{"x":"Y"}}"#);
        for row in rows() {
            row.reset(&mut config);
        }
        let expected = serde_json::json!({"tools":{"arrow":"A"},"later":{"x":"Y"}});
        assert_eq!(config.extra["hotkeys"], expected);
    }
}
