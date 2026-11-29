//! The settings where they always were: the desktop client's own files (`config.toml` with the login server,
//! `graphics.ini`, `hud.ini`) in the user's application data folder, the original client's INI files in the game
//! client's `system` folder and the inventory orders in its `iwo` folder.

use super::{ConfigStore, Login, client_root};
use std::io;
use std::path::{Path, PathBuf};

const LOGIN_FILE: &str = "config.toml";
/// The desktop client's own INI files, kept beside `config.toml`; every other INI file is the game client's.
const OWN_FILES: [&str; 2] = ["graphics.ini", "hud.ini"];
/// `Lineage2Ver` in UTF-16: an encrypted file, left to the client's data readers.
const ENCRYPTED: &[u8] = b"L\0i\0n\0e\0a\0g\0e\x002\0V\0e\0r\0";

#[derive(Default)]
pub struct LegacyConfig {
    app_dir: Option<PathBuf>,
    /// The game client's folder when it is not the one of [`super::set_client_root`].
    client_root: Option<PathBuf>,
}

impl LegacyConfig {
    /// `app_dir` is the client's folder in the user's application data (`%APPDATA%\killer`).
    pub fn new(app_dir: Option<PathBuf>) -> Self {
        Self { app_dir, client_root: None }
    }

    pub fn with_client_root(self, root: PathBuf) -> Self {
        Self { client_root: Some(root), ..self }
    }

    fn client_root(&self) -> Option<PathBuf> {
        self.client_root.clone().or_else(client_root)
    }

    fn path(&self, file: &str) -> Option<PathBuf> {
        if OWN_FILES.iter().any(|own| own.eq_ignore_ascii_case(file)) {
            return self.app_dir.as_ref().map(|dir| dir.join(file));
        }
        let system = self.client_root()?.join("system");
        Some(find_file_by_name(&system, file).unwrap_or_else(|| system.join(file)))
    }
}

fn find_file_by_name(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path()).find(|path| path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

#[derive(Clone, Copy)]
enum Encoding {
    Plain,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

fn decode(bytes: &[u8]) -> Option<(String, Encoding)> {
    let units = |rest: &[u8], little: bool| -> Option<String> {
        let units: Vec<u16> = rest.chunks_exact(2).map(|b| if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => units(rest, true).map(|text| (text, Encoding::Utf16Le)),
        [0xfe, 0xff, rest @ ..] => units(rest, false).map(|text| (text, Encoding::Utf16Be)),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8(rest.to_vec()).ok().map(|text| (text, Encoding::Utf8Bom)),
        _ => String::from_utf8(bytes.to_vec()).ok().map(|text| (text, Encoding::Plain)),
    }
}

fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Plain => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xef, 0xbb, 0xbf][..], text.as_bytes()].concat(),
        Encoding::Utf16Le => [vec![0xff, 0xfe], text.encode_utf16().flat_map(u16::to_le_bytes).collect()].concat(),
        Encoding::Utf16Be => [vec![0xfe, 0xff], text.encode_utf16().flat_map(u16::to_be_bytes).collect()].concat(),
    }
}

/// Replaces a file through a temporary beside it, so a crash leaves the old or the new file, never half of one.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("killer-{}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

/// The login server of the legacy `config.toml`: its `[login]` section, read leniently.
pub fn parse_login(text: &str) -> Login {
    let mut login = Login::default();
    let mut in_login = true;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_login = section.trim() == "login";
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if !in_login {
            continue;
        }
        let value = value.trim().trim_matches('"');
        match key.trim() {
            "host" if !value.is_empty() => login.host = Some(value.to_owned()),
            "port" => login.port = value.parse().ok().or(login.port),
            _ => {}
        }
    }
    login
}

pub fn login_text(host: &str, port: u16) -> String {
    format!("[login]\nhost = \"{host}\"\nport = {port}\n")
}

impl ConfigStore for LegacyConfig {
    fn location(&self) -> Option<PathBuf> {
        self.app_dir.as_ref().map(|dir| dir.join(LOGIN_FILE))
    }

    fn ini_text(&self, file: &str) -> Option<String> {
        let bytes = std::fs::read(self.path(file)?).ok()?;
        if bytes.starts_with(ENCRYPTED) {
            return None;
        }
        decode(&bytes).map(|(text, _)| text)
    }

    fn set_ini_text(&mut self, file: &str, text: &str) -> io::Result<()> {
        let path = self.path(file).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{file}: no folder for it")))?;
        let encoding = std::fs::read(&path).ok().and_then(|bytes| decode(&bytes)).map_or(Encoding::Plain, |(_, encoding)| encoding);
        replace(&path, &encode(text, encoding))
    }

    fn login(&self) -> Option<Login> {
        let text = std::fs::read_to_string(self.location()?).ok()?;
        Some(parse_login(&text))
    }

    fn set_login(&mut self, login: &Login) -> io::Result<()> {
        let path = self.location().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no application data folder"))?;
        let (host, port) = (login.host.clone().unwrap_or_default(), login.port.unwrap_or_default());
        replace(&path, login_text(&host, port).as_bytes())
    }

    fn item_order(&self, file: &str) -> Option<Vec<u8>> {
        std::fs::read(self.client_root()?.join("iwo").join(file)).ok()
    }

    fn set_item_order(&mut self, file: &str, bytes: &[u8]) -> io::Result<()> {
        let root = self.client_root().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "sem pasta do cliente"))?;
        let dir = root.join("iwo");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(file), bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_host_and_port_and_leaves_the_rest_to_the_defaults() {
        let parsed = parse_login("# comentário\n[login]\nhost = \"127.0.0.1\"\nport = 2107\n");
        assert_eq!(parsed, Login { host: Some("127.0.0.1".into()), port: Some(2107) });
        assert_eq!(parse_login(""), Login::default());
        assert_eq!(parse_login("[login]\nport = abc\nhost = \"\"\n"), Login::default());
        assert_eq!(parse_login("[outra]\nhost = \"x\"\n"), Login::default());
        assert_eq!(parse_login("host = y\nport=1\n"), Login { host: Some("y".into()), port: Some(1) });
        assert_eq!(parse_login(&login_text("server.l2killer.com", 2106)), Login { host: Some("server.l2killer.com".into()), port: Some(2106) });
    }

    #[test]
    fn an_ini_file_keeps_its_encoding_and_an_encrypted_one_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("killer-legacy-config-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("system")).unwrap();
        std::fs::write(dir.join("system/Option.ini"), encode("[Video]\r\nGamma=1\r\n", Encoding::Utf16Le)).unwrap();
        std::fs::write(dir.join("system/l2.ini"), [ENCRYPTED, &[1, 2, 3]].concat()).unwrap();
        let mut store = LegacyConfig::new(Some(dir.join("app"))).with_client_root(dir.clone());
        assert_eq!(store.ini_text("option.ini").as_deref(), Some("[Video]\r\nGamma=1\r\n"));
        store.set_ini_text("option.ini", "[Video]\r\nGamma=2\r\n").unwrap();
        assert!(std::fs::read(dir.join("system/Option.ini")).unwrap().starts_with(&[0xff, 0xfe]));
        assert_eq!(store.ini_text("l2.ini"), None);
        store.set_ini_text("graphics.ini", "msaa=4\n").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("app/graphics.ini")).unwrap(), "msaa=4\n");
        let _ = std::fs::remove_dir_all(dir);
    }
}
