//! Configura o ambiente: concede ao `tcpdump` a capability de capturar pacotes sem sudo.
//!
//! `minerouter setup` roda `sudo setcap cap_net_raw,cap_net_admin+eip` no tcpdump, para que a
//! captura de tráfego (top_talkers) funcione sem precisar de root toda vez.

use std::path::{Path, PathBuf};

/// Procura o `tcpdump` no PATH.
pub fn find_tcpdump() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join("tcpdump");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// True se o binário já tem `cap_net_raw`.
pub fn has_capability(path: &Path) -> bool {
    match std::process::Command::new("getcap").arg(path).output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout).contains("cap_net_raw"),
        Err(_) => false,
    }
}

/// Concede a capability via `sudo setcap`. O sudo pede a senha no terminal.
async fn grant_capability(path: &Path) -> Result<(), String> {
    let status = tokio::process::Command::new("sudo")
        .args(["setcap", "cap_net_raw,cap_net_admin+eip"])
        .arg(path)
        .status()
        .await
        .map_err(|e| format!("não consegui rodar o sudo: {e}"))?;
    if status.success() { Ok(()) } else { Err("sudo setcap falhou (senha recusada ou sem permissão)".into()) }
}

/// Configura tudo o que a captura precisa. Imprime o progresso.
pub async fn setup() -> anyhow::Result<()> {
    let Some(tcpdump) = find_tcpdump() else {
        anyhow::bail!("tcpdump não encontrado. Instale com `sudo apt install tcpdump`.");
    };

    if has_capability(&tcpdump) {
        println!("O {} já tem a capability de captura. Nada a fazer.", tcpdump.display());
        return Ok(());
    }

    println!(
        "Concedendo a capability de captura ao {} (o sudo vai pedir a sua senha)...",
        tcpdump.display()
    );
    grant_capability(&tcpdump).await.map_err(anyhow::Error::msg)?;

    if has_capability(&tcpdump) {
        println!("Pronto. A captura de tráfego agora funciona sem sudo.");
    } else {
        anyhow::bail!("a capability não foi aplicada. Verifique com `getcap {}`.", tcpdump.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tcpdump_in_path() {
        // Num sistema com tcpdump, deve achar; sem ele, só None. Aqui só garantimos que não panica.
        let _ = find_tcpdump();
    }
}
