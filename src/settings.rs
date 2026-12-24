//! Host e usuário ficam em arquivo; a senha, só no chaveiro do sistema.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

const SERVICE: &str = "minerouter";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Login {
    pub host: String,
    pub user: String,
    pub password: String,
}

/// As implementações bloqueiam (o chaveiro pode pedir desbloqueio), então chame
/// de dentro de `spawn_blocking`.
pub trait Store: Send + Sync + 'static {
    fn load(&self) -> Login;
    /// O erro é uma mensagem pronta para mostrar ao usuário.
    fn save(&self, login: &Login) -> Result<(), String>;
    fn forget(&self, login: &Login);
}

#[derive(Serialize, Deserialize)]
struct Config {
    host: String,
    user: String,
}

pub struct SystemStore;

fn path() -> PathBuf {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config"));
    root.join("minerouter").join("config.json")
}

fn entry(host: &str, user: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("{user}@{host}"))
}

impl Store for SystemStore {
    fn load(&self) -> Login {
        let config = std::fs::read(path()).ok().and_then(|raw| serde_json::from_slice::<Config>(&raw).ok());
        let Some(Config { host, user }) = config else {
            return Login::default();
        };
        let password = entry(&host, &user).and_then(|e| e.get_password()).unwrap_or_default();
        Login { host, user, password }
    }

    fn save(&self, login: &Login) -> Result<(), String> {
        let path = path();
        let config = Config { host: login.host.clone(), user: login.user.clone() };
        std::fs::create_dir_all(path.parent().expect("o caminho sempre tem pasta"))
            .and_then(|()| std::fs::write(&path, serde_json::to_vec(&config)?))
            .map_err(|e| format!("Não foi possível gravar {}: {e}", path.display()))?;
        entry(&login.host, &login.user)
            .and_then(|e| e.set_password(&login.password))
            .map_err(|_| "Sem chaveiro no sistema: a senha não foi salva.".into())
    }

    fn forget(&self, login: &Login) {
        // Não havia nada salvo ou não há chaveiro: nos dois casos não resta o que apagar.
        let _ = std::fs::remove_file(path());
        let _ = entry(&login.host, &login.user).and_then(|e| e.delete_credential());
    }
}
