//! Integração opcional com um LLM (DeepSeek, OpenAI-compatível) para identificar
//! dispositivos e sugerir testes de segurança.
//!
//! Configuração por variáveis de ambiente (nunca no repositório):
//! `DEEPSEEK_API_KEY` (obrigatória), `DEEPSEEK_BASE_URL` e `DEEPSEEK_MODEL` (opcionais).

use serde_json::{Value, json};

const KEY_ENV: &str = "DEEPSEEK_API_KEY";

/// Chama o chat (OpenAI-compatível). Requer `DEEPSEEK_API_KEY`.
pub async fn chat(system: &str, user: &str) -> Result<String, String> {
    let key = std::env::var(KEY_ENV).map_err(|_| format!("{KEY_ENV} não definida. Defina para usar a IA."))?;
    let base = std::env::var("DEEPSEEK_BASE_URL").unwrap_or_else(|_| "https://api.deepseek.com".into());
    let model = std::env::var("DEEPSEEK_MODEL").unwrap_or_else(|_| "deepseek-chat".into());

    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "stream": false
    });

    let response = reqwest::Client::new()
        .post(format!("{base}/chat/completions"))
        .header("Authorization", format!("Bearer {key}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("DeepSeek indisponível: {e}"))?;

    let status = response.status();
    let text = response.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("DeepSeek respondeu {status}: {}", text.chars().take(300).collect::<String>()));
    }

    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    value["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "resposta inesperada da DeepSeek".into())
}

/// Pede ao modelo para identificar um dispositivo a partir das pistas coletadas.
pub async fn identify_device(evidence: &str) -> Result<String, String> {
    chat(
        "Você identifica dispositivos de rede a partir de pistas (fabricante do chip pelo MAC, \
         nome mDNS, portas abertas, banner HTTP). Responda em português, curto e direto: o que \
         provavelmente é e por quê. Se não der para saber, diga quais pistas faltam.",
        evidence,
    )
    .await
}

/// Pede ao modelo sugestões de teste de segurança para o contexto dado.
pub async fn security_suggestions(context: &str) -> Result<String, String> {
    chat(
        "Você é um consultor de segurança de redes com autorização para testar. Dado o contexto, \
         sugira os próximos testes (não execute nada). Responda em português, em tópicos, do mais \
         relevante ao menos.",
        context,
    )
    .await
}
