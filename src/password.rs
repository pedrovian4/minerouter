//! Ataques de senha: geração de wordlist, quebra offline e força bruta online.
//!
//! Por enquanto só a geração de candidatos a partir de palavras-chave, que é pura e não
//! toca na rede. Quebra offline (`crack_hash`) e força bruta (`brute_force_login`) entram
//! depois, na mesma fase.

use std::collections::HashSet;
use std::process::Stdio;

use tokio::process::Command;

/// Opções do gerador. Tudo ligado por padrão, exceto os anos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordlistOptions {
    /// Anos a combinar (ex.: 2020..=2025). Vazio = sem ano.
    pub years: Vec<u16>,
    /// Formas de capitalização (minusculas, Capitalizado, MAIÚSCULAS).
    pub capitalization: bool,
    /// Substituições leet (a→@, e→3, o→0, s→$, i→1, t→7).
    pub leet: bool,
    /// Sufixos e prefixos numéricos (1, 12, 123, 1234...).
    pub numeric: bool,
    /// Sufixos de símbolo (!, @, #).
    pub symbols: bool,
}

impl Default for WordlistOptions {
    fn default() -> Self {
        Self { years: Vec::new(), capitalization: true, leet: true, numeric: true, symbols: true }
    }
}

/// Gera candidatos de senha a partir das palavras-chave, ordenados pelos padrões humanos
/// mais comuns (palavra, palavra + número, palavra + ano, palavra + símbolo).
pub fn generate_wordlist(keywords: &[String], options: &WordlistOptions) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |word: String| {
        if !word.is_empty() && seen.insert(word.clone()) {
            out.push(word);
        }
    };

    let years: Vec<String> = options.years.iter().map(|y| y.to_string()).collect();

    for keyword in keywords {
        let base = keyword.trim();
        if base.is_empty() {
            continue;
        }
        for form in base_forms(base, options) {
            push(form.clone());
            if options.numeric {
                for n in ["1", "12", "123", "1234", "01", "0"] {
                    push(format!("{form}{n}"));
                    push(format!("{n}{form}"));
                }
            }
            if options.symbols {
                for s in ["!", "@", "#"] {
                    push(format!("{form}{s}"));
                }
            }
            for year in &years {
                push(format!("{form}{year}"));
                push(format!("{year}{form}"));
                if options.symbols {
                    for s in ["!", "@", "#"] {
                        push(format!("{form}{year}{s}"));
                    }
                }
            }
        }
    }
    out
}

/// Formas básicas de uma palavra: como veio, minúsculas, sem espaços, capitalizada,
/// MAIÚSCULAS e as variantes leet.
fn base_forms(word: &str, options: &WordlistOptions) -> Vec<String> {
    let lower = word.to_lowercase();
    let joined: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
    let mut forms = vec![word.to_string(), lower.clone(), joined.clone()];
    if options.capitalization {
        forms.push(titlecase(&lower));
        forms.push(lower.to_uppercase());
        forms.push(titlecase(&joined));
        // Junção capitalizada: "sao joao" vira "SaoJoao".
        let camel: String = titlecase(&lower).chars().filter(|c| !c.is_whitespace()).collect();
        forms.push(camel);
    }
    if options.leet {
        forms.push(leet(&lower));
        forms.push(leet(&joined));
        if options.capitalization {
            forms.push(leet(&titlecase(&lower)));
            forms.push(leet(&titlecase(&joined)));
        }
    }
    dedup_ordered(forms)
}

fn titlecase(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut start = true;
    for c in word.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c.is_whitespace();
    }
    out
}

fn leet(word: &str) -> String {
    word.chars()
        .map(|c| match c {
            'a' => '@',
            'e' => '3',
            'o' => '0',
            's' => '$',
            'i' => '1',
            't' => '7',
            other => other,
        })
        .collect()
}

fn dedup_ordered(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|item| seen.insert(item.clone())).collect()
}

/// Quebra um hash offline com o hashcat. `mode` é o modo do hashcat (0=MD5, 100=SHA1,
/// 1400=SHA256, 1000=NTLM). Retorna a senha encontrada, ou `None` se a wordlist não servir.
pub async fn crack_hash(hash: &str, mode: u16, passwords: &[String]) -> Result<Option<String>, String> {
    if !available("hashcat", &["--version"]).await {
        return Err("hashcat não encontrado. Instale o hashcat para quebrar hashes.".into());
    }
    let dir = scratch_dir();
    let hash_path = dir.join("hash.txt");
    let wordlist_path = dir.join("wordlist.txt");
    let pot_path = dir.join("pot.txt");
    std::fs::write(&hash_path, format!("{hash}\n")).map_err(|e| format!("não gravou o hash: {e}"))?;
    std::fs::write(&wordlist_path, passwords.join("\n")).map_err(|e| format!("não gravou a wordlist: {e}"))?;

    let output = Command::new("hashcat")
        .args([
            "-m", &mode.to_string(),
            "-a", "0",
            "--potfile-path", pot_path.to_str().unwrap_or_default(),
            "--quiet",
            hash_path.to_str().unwrap_or_default(),
            wordlist_path.to_str().unwrap_or_default(),
        ])
        .output()
        .await
        .map_err(|e| format!("hashcat falhou: {e}"))?;

    let pot = std::fs::read_to_string(&pot_path).unwrap_or_default();
    let found = parse_potfile(&pot);
    let _ = std::fs::remove_dir_all(&dir);
    match (found, output.status.code()) {
        (Some(password), _) => Ok(Some(password)),
        // Saída 1 = esgotou a wordlist sem quebrar; não é erro.
        (None, Some(1)) => Ok(None),
        (None, _) if output.status.success() => Ok(None),
        (None, code) => {
            let tail = String::from_utf8_lossy(&output.stderr).lines().last().unwrap_or_default().trim().to_string();
            Err(format!("hashcat encerrou com {code:?}: {tail}"))
        }
    }
}

/// Testa senha fraca ao vivo contra um serviço (`ssh`, `telnet`, `ftp`), via hydra.
/// Retorna a senha encontrada, ou `None` se nenhuma funcionar.
pub async fn brute_force(
    service: &str,
    target: &str,
    username: &str,
    passwords: &[String],
) -> Result<Option<String>, String> {
    if !available("hydra", &["-h"]).await {
        return Err("hydra não encontrado. Instale o hydra para força bruta online.".into());
    }
    let dir = scratch_dir();
    let wordlist_path = dir.join("wordlist.txt");
    std::fs::write(&wordlist_path, passwords.join("\n")).map_err(|e| format!("não gravou a wordlist: {e}"))?;

    let output = Command::new("hydra")
        .args([
            "-l", username,
            "-P", wordlist_path.to_str().unwrap_or_default(),
            "-t", "1", "-w", "1", "-f", "-I",
            &format!("{service}://{target}"),
        ])
        .output()
        .await
        .map_err(|e| format!("hydra falhou: {e}"))?;

    let text = String::from_utf8_lossy(&output.stdout);
    let found = parse_hydra_output(&text).map(|(_, password)| password);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(found)
}

/// True se o binário existe (sem depender do código de saída do probe).
async fn available(name: &str, probe: &[&str]) -> bool {
    Command::new(name).args(probe).stdout(Stdio::null()).stderr(Stdio::null()).status().await.is_ok()
}

fn scratch_dir() -> std::path::PathBuf {
    let nanos =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("minerouter-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// Extrai a senha de um potfile do hashcat (`hash:senha`).
fn parse_potfile(pot: &str) -> Option<String> {
    pot.lines().find_map(|line| line.split_once(':').and_then(|(_, password)| (!password.is_empty()).then(|| password.to_string())))
}

/// Extrai `(login, senha)` de uma linha de sucesso do hydra.
fn parse_hydra_output(output: &str) -> Option<(String, String)> {
    output.lines().find_map(|line| {
        let login = field_after(line, "login:")?;
        let password = field_after(line, "password:")?;
        Some((login, password))
    })
}

fn field_after(line: &str, key: &str) -> Option<String> {
    line.split(key).nth(1)?.split_whitespace().next().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(keywords: &[&str], options: &WordlistOptions) -> Vec<String> {
        generate_wordlist(&keywords.iter().map(|k| k.to_string()).collect::<Vec<_>>(), options)
    }

    #[test]
    fn combines_name_year_number_and_symbol() {
        let options = WordlistOptions { years: vec![2024], ..Default::default() };
        let list = words(&["saojoao"], &options);
        for expected in ["saojoao", "saojoao2024", "2024saojoao", "saojoao123", "123saojoao", "Saojoao", "SAOJOAO", "saojoao!", "saojoao2024!"] {
            assert!(list.contains(&expected.to_string()), "faltou {expected}");
        }
    }

    #[test]
    fn joins_spaces_and_applies_leet() {
        let list = words(&["sao joao"], &WordlistOptions::default());
        assert!(list.contains(&"saojoao".to_string()));
        assert!(list.contains(&"SaoJoao".to_string()));
        assert!(list.contains(&"$@0j0@0".to_string()), "{list:?}");
    }

    #[test]
    fn years_only_when_provided() {
        let list = words(&["mercado"], &WordlistOptions::default());
        assert!(!list.iter().any(|w| w.contains("2024")));
    }

    #[test]
    fn no_duplicates_and_no_empty() {
        let options = WordlistOptions { years: vec![2024], ..Default::default() };
        let list = words(&["a", "A", "a "], &options);
        assert!(list.iter().all(|w| !w.is_empty()));
        let unique: HashSet<_> = list.iter().collect();
        assert_eq!(unique.len(), list.len());
    }

    #[test]
    fn ignores_blank_keywords() {
        let list = words(&["", "  ", "mercado"], &WordlistOptions::default());
        assert!(list.contains(&"mercado".to_string()));
    }

    #[test]
    fn parses_potfile_and_hydra_output() {
        assert_eq!(parse_potfile("5f4dcc3b5aa765d61d8327deb882cf99:password\n"), Some("password".into()));
        assert_eq!(parse_potfile(""), None);
        assert_eq!(parse_potfile("hash:\n"), None);
        let hydra = "[22][ssh] host: 192.168.0.1   login: admin   password: secret";
        assert_eq!(parse_hydra_output(hydra), Some(("admin".into(), "secret".into())));
        assert_eq!(parse_hydra_output("sem combinação"), None);
    }
}
