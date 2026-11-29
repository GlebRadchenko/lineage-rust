//! Where the client's settings live, behind one [`ConfigStore`].
//!
//! The settings are the original client's INI files (`Option.ini`, `WindowsInfo.ini`, `l2.ini`, ...), the desktop
//! client's own ones (`graphics.ini`, `hud.ini`), the login server and the inventory order of each character. Callers
//! only use the functions of this module; which store answers is chosen once, at start-up, with [`install`]:
//!
//! - [`LegacyConfig`]: the files where they always were (the user's application data folder and the game client's
//!   `system` and `iwo` folders);
//! - [`TomlConfig`]: one plain `config.toml` for everything (a portable install).
//!
//! Without an installed store the legacy one answers.

use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
mod legacy;
#[cfg(not(target_arch = "wasm32"))]
mod toml_file;

#[cfg(not(target_arch = "wasm32"))]
pub use legacy::LegacyConfig;
#[cfg(not(target_arch = "wasm32"))]
pub use toml_file::TomlConfig;

/// The login server; a missing field takes the client's default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Login {
    pub host: Option<String>,
    pub port: Option<u16>,
}

pub trait ConfigStore: Send {
    /// The file a player would open to change the settings, for display.
    fn location(&self) -> Option<PathBuf>;
    /// An INI file's text, `None` when this store does not have it (a game client file it does not hold, an
    /// encrypted one: the client's data readers take those).
    fn ini_text(&self, file: &str) -> Option<String>;
    fn set_ini_text(&mut self, file: &str, text: &str) -> io::Result<()>;
    fn login(&self) -> Option<Login>;
    fn set_login(&mut self, login: &Login) -> io::Result<()>;
    /// The inventory order of a character, the original client's `iwo/<file>` bytes.
    fn item_order(&self, file: &str) -> Option<Vec<u8>>;
    fn set_item_order(&mut self, file: &str, bytes: &[u8]) -> io::Result<()>;
}

static STORE: Mutex<Option<Box<dyn ConfigStore>>> = Mutex::new(None);
static CLIENT_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Makes `store` answer every settings call from now on.
pub fn install(store: Box<dyn ConfigStore>) {
    if let Ok(mut current) = STORE.lock() {
        *current = Some(store);
    }
}

/// The game client's folder, where the legacy store keeps the original client's settings.
pub fn set_client_root(root: PathBuf) {
    if let Ok(mut current) = CLIENT_ROOT.lock() {
        *current = Some(root);
    }
}

pub fn client_root() -> Option<PathBuf> {
    CLIENT_ROOT.lock().ok()?.clone()
}

fn with<T>(f: impl FnOnce(&mut dyn ConfigStore) -> T) -> Option<T> {
    let mut store = STORE.lock().ok()?;
    #[cfg(not(target_arch = "wasm32"))]
    if store.is_none() {
        *store = Some(Box::new(LegacyConfig::default()));
    }
    store.as_mut().map(|store| f(store.as_mut()))
}

fn unavailable() -> io::Error {
    io::Error::other("no settings store")
}

/// Whether a file is one of the settings this module keeps (an INI file).
pub fn is_ini(file: &str) -> bool {
    file.len() > 4 && file.get(file.len() - 4..).is_some_and(|extension| extension.eq_ignore_ascii_case(".ini"))
}

pub fn location() -> Option<PathBuf> {
    with(|store| store.location()).flatten()
}

pub fn ini_text(file: &str) -> Option<String> {
    with(|store| store.ini_text(file)).flatten()
}

pub fn set_ini_text(file: &str, text: &str) -> io::Result<()> {
    with(|store| store.set_ini_text(file, text)).unwrap_or_else(|| Err(unavailable()))
}

pub fn login() -> Option<Login> {
    with(|store| store.login()).flatten()
}

pub fn set_login(login: &Login) -> io::Result<()> {
    with(|store| store.set_login(login)).unwrap_or_else(|| Err(unavailable()))
}

pub fn item_order(file: &str) -> Option<Vec<u8>> {
    with(|store| store.item_order(file)).flatten()
}

pub fn set_item_order(file: &str, bytes: &[u8]) -> io::Result<()> {
    with(|store| store.set_item_order(file, bytes)).unwrap_or_else(|| Err(unavailable()))
}
