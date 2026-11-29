use std::path::PathBuf;

pub const DEFAULT_HOST: &str = "server.l2killer.com";
pub const DEFAULT_PORT: u16 = 2106;

/// The login server, kept by the settings store (`killer_platform::config`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { host: DEFAULT_HOST.to_string(), port: DEFAULT_PORT }
    }
}

impl ServerConfig {
    /// The file that holds the settings, for display.
    pub fn path() -> Option<PathBuf> {
        killer_platform::config::location()
    }

    pub fn from_login(login: killer_platform::config::Login) -> Self {
        let default = Self::default();
        Self { host: login.host.filter(|host| !host.is_empty()).unwrap_or(default.host), port: login.port.unwrap_or(default.port) }
    }

    pub fn load() -> Self {
        killer_platform::config::login().map(Self::from_login).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        killer_platform::config::set_login(&killer_platform::config::Login { host: Some(self.host.clone()), port: Some(self.port) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_platform::config::Login;

    #[test]
    fn a_missing_field_takes_the_default() {
        assert_eq!(ServerConfig::from_login(Login { host: Some("127.0.0.1".into()), port: Some(2107) }), ServerConfig { host: "127.0.0.1".into(), port: 2107 });
        assert_eq!(ServerConfig::from_login(Login { host: Some(String::new()), port: None }), ServerConfig::default());
    }
}
