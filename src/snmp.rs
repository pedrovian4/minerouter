//! Acesso a roteadores por SNMP (v1/v2c), via net-snmp (`snmpget`/`snmpwalk`).
//!
//! Community string é a "senha" do SNMP v1/v2c: em claro. `public`/`private` são os padrões.

use std::process::Stdio;

use tokio::process::Command;

/// OIDs comuns de monitoramento (IF-MIB e sistema).
pub mod oid {
    /// Descrição do equipamento (modelo/firmware).
    pub const SYS_DESCR: &str = "1.3.6.1.2.1.1.1.0";
    /// Tempo ligado, em centésimos de segundo.
    pub const SYS_UPTIME: &str = "1.3.6.1.2.1.1.3.0";
    /// Octetos recebidos por interface (contador).
    pub const IF_IN_OCTETS: &str = "1.3.6.1.2.1.2.2.1.10";
    /// Octetos enviados por interface (contador).
    pub const IF_OUT_OCTETS: &str = "1.3.6.1.2.1.2.2.1.16";
}

/// Lê um único valor SNMP (ex.: `oid::SYS_DESCR`).
pub async fn get(host: &str, community: &str, oid: &str) -> Result<String, String> {
    let output = run("snmpget", &["-v2c", "-c", community, "-On", host, oid]).await?;
    parse_get(&output).ok_or_else(|| format!("snmpget não devolveu {oid}"))
}

/// Caminha uma subárvore SNMP e devolve pares (oid, valor).
pub async fn walk(host: &str, community: &str, oid: &str) -> Result<Vec<(String, String)>, String> {
    let output = run("snmpwalk", &["-v2c", "-c", community, "-On", host, oid]).await?;
    Ok(parse_walk(&output))
}

async fn run(bin: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(bin)
        .args(args)
        .env_clear()
        .env("LC_ALL", "C")
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("{bin} não encontrado. Instale o net-snmp (snmpget/snmpwalk).")
            } else {
                format!("{bin} falhou: {e}")
            }
        })?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// `OID = TIPO: valor` → o valor.
fn parse_get(output: &str) -> Option<String> {
    output.lines().find_map(|line| line.split_once(" = ").map(|(_, value)| value.trim().to_string()))
}

fn parse_walk(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| line.split_once(" = ").map(|(oid, value)| (oid.trim().to_string(), value.trim().to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_get() {
        let output = ".1.3.6.1.2.1.1.1.0 = STRING: Huawei EG8145X6\n";
        assert_eq!(parse_get(output).as_deref(), Some("STRING: Huawei EG8145X6"));
    }

    #[test]
    fn parses_walk() {
        let output = ".1.3.6.1.2.1.2.2.1.10.1 = Counter32: 12345\n\
                      .1.3.6.1.2.1.2.2.1.10.2 = Counter32: 67890\n";
        assert_eq!(
            parse_walk(output),
            [
                (".1.3.6.1.2.1.2.2.1.10.1".into(), "Counter32: 12345".into()),
                (".1.3.6.1.2.1.2.2.1.10.2".into(), "Counter32: 67890".into())
            ]
        );
    }
}
