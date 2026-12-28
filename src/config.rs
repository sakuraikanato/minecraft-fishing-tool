use crate::settings::Settings;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

pub struct ConfigFile {
    path: PathBuf,
    // Refuse to overwrite edits made after the GUI loaded the file.
    loaded: Option<String>,
}

impl ConfigFile {
    pub fn beside_exe() -> Result<Self, String> {
        let path = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("config.json");
        Ok(Self::new(path))
    }

    pub fn new(path: PathBuf) -> Self {
        Self { path, loaded: None }
    }

    fn read(&self) -> Result<Option<String>, String> {
        match fs::read_to_string(&self.path) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("config.json を読めません。{e}")),
        }
    }

    pub fn load(&mut self) -> Result<Settings, String> {
        self.load_or_init(Settings::legacy_or_default)
    }

    fn load_or_init(&mut self, initial: impl FnOnce() -> Settings) -> Result<Settings, String> {
        if let Some(text) = self.read()? {
            let settings = Settings::from_json(&text).map_err(|e| format!("config.json　{e}"))?;
            self.loaded = Some(text);
            Ok(settings)
        } else {
            let settings = initial();
            self.loaded = None;
            self.save(&settings)?;
            Ok(settings)
        }
    }

    pub fn save(&mut self, settings: &Settings) -> Result<(), String> {
        let text = settings.to_json()?;
        if self.read()? != self.loaded {
            return Err(
                "config.json が外部で変更されました。上書きせずに停止しました。設定を確認し、アプリを再起動してください。".into(),
            );
        }
        self.write_atomic(&text)
            .map_err(|e| format!("config.json を保存できません。{e}"))?;
        self.loaded = Some(text);
        Ok(())
    }

    fn write_atomic(&self, text: &str) -> io::Result<()> {
        let temp = self
            .path
            .with_file_name(format!(".config-{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp)?;
        let written = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        let result = written.and_then(|_| fs::rename(&temp, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_run_external_edits_and_safe_replacement() {
        let dir = std::env::temp_dir().join(format!(
            "mft-設定-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let mut file = ConfigFile::new(path.clone());
        let mut expected = Settings {
            key: b'V',
            ..Settings::default()
        };
        assert_eq!(file.load_or_init(|| expected.clone()).unwrap(), expected);
        let mut file = ConfigFile::new(path.clone());
        assert_eq!(file.load_or_init(|| panic!()).unwrap(), expected);
        expected.timeouts_ms.reel = 420;
        file.save(&expected).unwrap();
        assert_eq!(file.load().unwrap(), expected);
        fs::write(&path, "{bad").unwrap();
        assert!(file.load().is_err());
        assert!(file.save(&expected).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{bad");
        fs::write(&path, include_str!("../config.json")).unwrap();
        assert!(file.save(&expected).is_err());
        assert_eq!(file.load().unwrap(), Settings::default());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
