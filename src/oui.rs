//! Fabricante do aparelho pelo prefixo do MAC (OUI), usando a base do IEEE.
//!
//! A base (`oui.csv`) é embutida no binário pelo crate `mac_oui` e carregada uma única vez.

use std::sync::LazyLock;

use mac_oui::Oui;

/// Base carregada uma única vez (a primeira consulta parseia o CSV do IEEE).
static DB: LazyLock<Result<Oui, String>> = LazyLock::new(Oui::default);

/// Fabricante do MAC (ex.: "Apple"), ou `None` se desconhecido ou inválido.
pub fn vendor(mac: &str) -> Option<String> {
    let db = DB.as_ref().ok()?;
    // O parser do `mac_oui` aceita "aa:bb:cc:..." (com ou sem letras maiúsculas).
    let normalized = mac.trim().replace('-', ":");
    db.lookup_by_mac(&normalized).ok()?.map(|entry| clean(&entry.company_name))
}

/// Encurta nomes como "Apple, Inc." para "Apple".
fn clean(company: &str) -> String {
    company.split(',').next().unwrap_or(company).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_common_vendors() {
        assert!(vendor("b8:27:eb:11:22:33").unwrap_or_default().contains("Raspberry"));
        assert!(vendor("8c:85:90:11:22:33").unwrap_or_default().contains("Apple"));
    }

    #[test]
    fn invalid_mac_is_none() {
        assert_eq!(vendor("não é mac"), None);
        assert_eq!(vendor("zz:zz:zz:zz:zz:zz"), None);
    }
}
