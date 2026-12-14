use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::AppSettingsData;

#[derive(Debug, Clone)]
pub struct SettingsStore {
    pub base_path: PathBuf,
    settings_path_override: Option<PathBuf>,
    io_lock: Arc<Mutex<()>>,
}

#[derive(Debug)]
pub enum SettingsStoreError {
    Io(std::io::Error),
    TomlDe(toml::de::Error),
    TomlSer(toml::ser::Error),
}

impl fmt::Display for SettingsStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::TomlDe(error) => write!(f, "{error}"),
            Self::TomlSer(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SettingsStoreError {}

impl SettingsStoreError {
    /// Fixed description that is safe to log or export. `Display` is not: TOML
    /// errors quote the offending source line, which may hold a credential.
    pub fn redacted_summary(&self) -> &'static str {
        match self {
            Self::Io(_) => "I/O error",
            Self::TomlDe(_) => "TOML syntax or type error",
            Self::TomlSer(_) => "TOML serialization error",
        }
    }
}

impl From<std::io::Error> for SettingsStoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<toml::de::Error> for SettingsStoreError {
    fn from(value: toml::de::Error) -> Self {
        Self::TomlDe(value)
    }
}

impl From<toml::ser::Error> for SettingsStoreError {
    fn from(value: toml::ser::Error) -> Self {
        Self::TomlSer(value)
    }
}

impl SettingsStore {
    pub fn try_new() -> Result<Self, String> {
        let base_path = crate::platform::base_dirs()
            .ok_or("home directory not found — CrossHook requires a user home directory")?
            .config_dir()
            .join("crosshook");
        Ok(Self::with_base_path(base_path))
    }

    pub fn with_base_path(base_path: PathBuf) -> Self {
        Self {
            base_path,
            settings_path_override: None,
            io_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Use an explicit settings file while keeping the base directory for
    /// resolving the default profiles location. The file must exist on load.
    pub fn with_settings_path(mut self, path: PathBuf) -> Self {
        self.settings_path_override = Some(path);
        self
    }

    fn load_unlocked(&self) -> Result<AppSettingsData, SettingsStoreError> {
        let path = self.settings_path();
        if self.settings_path_override.is_some() {
            if !fs::metadata(&path)?.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "settings path must be a regular file",
                )
                .into());
            }
        } else if !path.exists() {
            return Ok(AppSettingsData::default());
        }

        let content = fs::read_to_string(&path)?;
        toml::from_str(&content).map_err(Into::into)
    }

    fn save_unlocked(&self, settings: &AppSettingsData) -> Result<(), SettingsStoreError> {
        crate::fs_util::write_atomic(
            &self.settings_path(),
            toml::to_string_pretty(settings)?.as_bytes(),
        )?;
        Ok(())
    }

    pub fn load(&self) -> Result<AppSettingsData, SettingsStoreError> {
        let _guard = self.io_lock.lock().expect("settings mutex poisoned");
        self.ensure_base_path()?;
        self.load_unlocked()
    }

    pub fn save(&self, settings: &AppSettingsData) -> Result<(), SettingsStoreError> {
        let _guard = self.io_lock.lock().expect("settings mutex poisoned");
        self.ensure_base_path()?;
        self.save_unlocked(settings)
    }

    /// Atomically load-mutate-save settings under a single process-local lock.
    /// The file is only written if `mutator` returns `Ok(_)`.
    pub fn update<F, T, E>(&self, mutator: F) -> Result<Result<T, E>, SettingsStoreError>
    where
        F: FnOnce(&mut AppSettingsData) -> Result<T, E>,
    {
        let _guard = self.io_lock.lock().expect("settings mutex poisoned");
        self.ensure_base_path()?;

        let mut settings = self.load_unlocked()?;
        let result = mutator(&mut settings);
        if result.is_ok() {
            self.save_unlocked(&settings)?;
        }
        Ok(result)
    }

    /// [`Self::update`] for a mutator that cannot fail: the file is always
    /// written.
    pub fn modify<T>(
        &self,
        mutator: impl FnOnce(&mut AppSettingsData) -> T,
    ) -> Result<T, SettingsStoreError> {
        self.update(|settings| Ok::<_, std::convert::Infallible>(mutator(settings)))
            .map(|result| match result {
                Ok(value) => value,
                Err(never) => match never {},
            })
    }

    pub fn settings_path(&self) -> PathBuf {
        self.settings_path_override
            .clone()
            .unwrap_or_else(|| self.base_path.join("settings.toml"))
    }

    fn ensure_base_path(&self) -> std::io::Result<()> {
        if self.settings_path_override.is_none() {
            fs::create_dir_all(&self.base_path)?;
        }
        Ok(())
    }
}
