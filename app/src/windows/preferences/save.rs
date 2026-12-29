use std::path::Path;
use std::{fs, io};

use serde_json::{Map, Value, json};
use snapforge_storage::config::{AppConfig, ConfigError, expand_home};

pub fn write(path: &Path, saved: &AppConfig, draft: &AppConfig) -> Result<AppConfig, ConfigError> {
    let (old, new) = (json!(saved), json!(draft));
    let on_disk = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let mut config = on_disk
        .filter(Value::is_object)
        .unwrap_or_else(|| old.clone());
    apply(&mut config, &old, &new);
    let mut config: AppConfig = serde_json::from_value(config)?;
    config.normalize();
    config.save_to(path)?;
    Ok(config)
}

pub fn differ(saved: &AppConfig, draft: &AppConfig) -> bool {
    json!(saved) != json!(draft)
}

fn apply(target: &mut Value, old: &Value, new: &Value) {
    if old == new {
        return;
    }
    let Value::Object(fields) = new else {
        *target = new.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    for (key, value) in fields {
        let before = old.get(key).unwrap_or(&Value::Null);
        if before != value {
            apply(&mut target[key], before, value);
        }
    }
}

pub fn short(folder: &Path) -> String {
    let home = expand_home(Path::new("~"));
    match folder.strip_prefix(home) {
        Ok(rest) if !cfg!(windows) => Path::new("~").join(rest).display().to_string(),
        _ => folder.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> AppConfig {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn only_the_edited_settings_change() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.json");
        let saved = config(r#"{"jpg_quality":80,"recording":{"fps":60}}"#);
        let mut draft = saved.clone();
        draft.recording.show_clicks = true;
        draft.extra.insert("theme".into(), "Dark".into());
        fs::write(
            &path,
            r#"{"jpg_quality":55,"last_region":{"x":1,"y":2,"w":3,"h":4},"new_key":[1],
                "recording":{"fps":24},"hotkeys":{"tools":{"arrow":"Q"}}}"#,
        )
        .unwrap();
        write(&path, &saved, &draft).unwrap();
        let written: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["jpg_quality"], 55);
        assert_eq!(written["last_region"]["w"], 3);
        assert_eq!(written["new_key"], json!([1]));
        assert_eq!(written["hotkeys"]["tools"]["arrow"], "Q");
        assert_eq!(written["theme"], "Dark");
        assert_eq!(written["recording"]["fps"], 24);
        assert_eq!(written["recording"]["show_clicks"], true);
    }

    #[test]
    fn a_missing_or_broken_file_keeps_the_settings_on_screen() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.json");
        let saved = config(r#"{"jpg_quality":80}"#);
        let mut draft = saved.clone();
        draft.show_notification = false;
        for broken in [None, Some("{ not json"), Some("[]")] {
            if let Some(text) = broken {
                fs::write(&path, text).unwrap();
            }
            let written = write(&path, &saved, &draft).unwrap();
            assert_eq!(written.jpg_quality, 80);
            assert!(!written.show_notification);
        }
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(write(&path, &saved, &draft).is_err());
    }
}
