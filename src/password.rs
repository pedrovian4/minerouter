//! Ataques de senha: geração de wordlist, quebra offline e força bruta online.
//!
//! Por enquanto só a geração de candidatos a partir de palavras-chave, que é pura e não
//! toca na rede. Quebra offline (`crack_hash`) e força bruta (`brute_force_login`) entram
//! depois, na mesma fase.

use std::collections::HashSet;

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
}
