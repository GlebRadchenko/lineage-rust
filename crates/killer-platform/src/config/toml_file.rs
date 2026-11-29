//! Every setting in one plain `config.toml`.
//!
//! An INI file is the table named after it (`Option.ini` is `[option]`, its `[Video]` section `[option.Video]`); a key
//! the INI repeats (`l2.ini`'s `Paths`) becomes an array, and keys before the first section sit in the table itself
//! (`graphics.ini`, `hud.ini`). Readers still get INI text. The login server is `[login]`, the inventory orders are
//! `[item_order]`, one hex string per original `iwo` file.

use super::{ConfigStore, Login};
use std::io;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

const LOGIN: &str = "login";
const ITEM_ORDER: &str = "item_order";

pub struct TomlConfig {
    path: PathBuf,
    table: Table,
}

impl TomlConfig {
    /// Reads `path`; a missing file is an empty configuration, written on the first change.
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let table = match std::fs::read_to_string(&path) {
            Ok(text) => text.parse::<Table>().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", path.display())))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Table::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { path, table })
    }

    /// Takes an INI file in unless the configuration already has it; written with [`TomlConfig::save`].
    pub fn import_ini(&mut self, file: &str, text: &str) -> bool {
        let Some(name) = table_name(file) else { return false };
        if self.table.contains_key(&name) {
            return false;
        }
        self.table.insert(name, Value::Table(ini_to_table(text)));
        true
    }

    pub fn save(&self) -> io::Result<()> {
        let text = toml::to_string_pretty(&self.table).map_err(io::Error::other)?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = self.path.with_extension("toml.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(temporary, &self.path)
    }
}

/// The table that holds an INI file: its name without the extension, in lower case.
fn table_name(file: &str) -> Option<String> {
    let name = Path::new(file).file_name()?.to_str()?;
    if !super::is_ini(name) {
        return None;
    }
    let stem = name[..name.len() - 4].to_ascii_lowercase();
    (!stem.is_empty() && stem != LOGIN && stem != ITEM_ORDER).then_some(stem)
}

fn push(table: &mut Table, key: &str, value: &str) {
    match table.get_mut(key) {
        Some(Value::Array(values)) => values.push(Value::String(value.to_owned())),
        Some(old @ Value::String(_)) => {
            let first = std::mem::replace(old, Value::Boolean(false));
            *old = Value::Array(vec![first, Value::String(value.to_owned())]);
        }
        _ => {
            table.insert(key.to_owned(), Value::String(value.to_owned()));
        }
    }
}

fn ini_to_table(text: &str) -> Table {
    let mut table = Table::new();
    let mut section: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            let name = name.trim().to_owned();
            table.entry(name.clone()).or_insert_with(|| Value::Table(Table::new()));
            section = Some(name);
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim());
        match &section {
            Some(name) => {
                if let Some(Value::Table(inner)) = table.get_mut(name) {
                    push(inner, key, value);
                }
            }
            None => push(&mut table, key, value),
        }
    }
    table
}

fn lines(out: &mut String, key: &str, value: &Value) {
    match value {
        Value::Array(values) => values.iter().for_each(|value| lines(out, key, value)),
        Value::Table(_) => {}
        Value::String(text) => out.push_str(&format!("{key}={text}\r\n")),
        other => out.push_str(&format!("{key}={other}\r\n")),
    }
}

fn table_to_ini(table: &Table) -> String {
    let mut out = String::new();
    for (key, value) in table {
        lines(&mut out, key, value);
    }
    for (name, value) in table {
        if let Value::Table(inner) = value {
            out.push_str(&format!("[{name}]\r\n"));
            for (key, value) in inner {
                lines(&mut out, key, value);
            }
        }
    }
    out
}

impl ConfigStore for TomlConfig {
    fn location(&self) -> Option<PathBuf> {
        Some(self.path.clone())
    }

    fn ini_text(&self, file: &str) -> Option<String> {
        match self.table.get(&table_name(file)?) {
            Some(Value::Table(table)) => Some(table_to_ini(table)),
            _ => None,
        }
    }

    fn set_ini_text(&mut self, file: &str, text: &str) -> io::Result<()> {
        let name = table_name(file).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("{file}: not an INI file")))?;
        self.table.insert(name, Value::Table(ini_to_table(text)));
        self.save()
    }

    fn login(&self) -> Option<Login> {
        let table = self.table.get(LOGIN)?.as_table()?;
        Some(Login {
            host: table.get("host").and_then(Value::as_str).filter(|host| !host.is_empty()).map(str::to_owned),
            port: table.get("port").and_then(Value::as_integer).and_then(|port| u16::try_from(port).ok()),
        })
    }

    fn set_login(&mut self, login: &Login) -> io::Result<()> {
        let mut table = Table::new();
        if let Some(host) = &login.host {
            table.insert("host".into(), Value::String(host.clone()));
        }
        if let Some(port) = login.port {
            table.insert("port".into(), Value::Integer(i64::from(port)));
        }
        self.table.insert(LOGIN.into(), Value::Table(table));
        self.save()
    }

    fn item_order(&self, file: &str) -> Option<Vec<u8>> {
        let text = self.table.get(ITEM_ORDER)?.get(file)?.as_str()?;
        (0..text.len() / 2).map(|i| u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()).collect()
    }

    fn set_item_order(&mut self, file: &str, bytes: &[u8]) -> io::Result<()> {
        let text: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        if let Value::Table(orders) = self.table.entry(ITEM_ORDER).or_insert_with(|| Value::Table(Table::new())) {
            orders.insert(file.to_owned(), Value::String(text));
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ini_file_comes_back_with_its_sections_and_repeated_keys() {
        let text = "top=1\r\n; note\r\n[Core.System]\r\nPaths=../System/*.u\r\nPaths=../Maps/*.unr\r\nPurgeCacheDays=30\r\n[URL]\r\nServerAddr=login.example.com\r\n";
        let table = ini_to_table(text);
        assert_eq!(table["Core.System"]["Paths"].as_array().map(Vec::len), Some(2));
        assert_eq!(
            table_to_ini(&table),
            "top=1\r\n[Core.System]\r\nPaths=../System/*.u\r\nPaths=../Maps/*.unr\r\nPurgeCacheDays=30\r\n[URL]\r\nServerAddr=login.example.com\r\n"
        );
        let reparsed: Table = toml::to_string(&table).unwrap().parse().unwrap();
        assert_eq!(reparsed, table);
    }

    #[test]
    fn only_ini_files_have_a_table() {
        assert_eq!(table_name("Option.ini").as_deref(), Some("option"));
        assert_eq!(table_name("system/WindowsInfo.INI").as_deref(), Some("windowsinfo"));
        assert_eq!(table_name("l2.int"), None);
        assert_eq!(table_name("login.ini"), None);
    }

    #[test]
    fn every_setting_survives_a_reopen() {
        let path = std::env::temp_dir().join(format!("killer-config-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut config = TomlConfig::open(path.clone()).unwrap();
        assert!(config.import_ini("Option.ini", "[Video]\r\nGamma=1\r\n"));
        assert!(!config.import_ini("option.ini", "[Video]\r\nGamma=9\r\n"));
        config.set_ini_text("graphics.ini", "msaa=4\ntexture_pack=texture-pack\n").unwrap();
        config.set_login(&Login { host: Some("login.example.com".into()), port: Some(2106) }).unwrap();
        config.set_item_order("a_1.dat", &[1, 0, 0xff]).unwrap();
        let config = TomlConfig::open(path.clone()).unwrap();
        assert_eq!(config.ini_text("OPTION.INI").as_deref(), Some("[Video]\r\nGamma=1\r\n"));
        assert_eq!(config.ini_text("graphics.ini").as_deref(), Some("msaa=4\r\ntexture_pack=texture-pack\r\n"));
        assert_eq!(config.login(), Some(Login { host: Some("login.example.com".into()), port: Some(2106) }));
        assert_eq!(config.item_order("a_1.dat"), Some(vec![1, 0, 0xff]));
        let _ = std::fs::remove_file(path);
    }
}
