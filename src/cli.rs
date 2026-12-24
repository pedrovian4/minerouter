//! Linha de comando, compartilhada pelos binários `minerouter` e `mr`.

use std::sync::Arc;

use clap::{Parser, Subcommand};

use crate::settings::SystemStore;

/// Gerencia o roteador pelo terminal.
#[derive(Parser)]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Inicia o servidor MCP (stdio)
    Mcp,
    /// Serve o MCP por HTTP, para acesso remoto (ex.: pelo celular)
    Remote {
        /// Endereço para escutar (padrão: 127.0.0.1:4000).
        #[arg(long, default_value = "127.0.0.1:4000")]
        bind: String,
        /// Token de acesso. Se ausente, usa MINEROUTER_TOKEN ou gera um e imprime.
        #[arg(long)]
        token: Option<String>,
        /// URL que o celular alcança, para o QR de conexão. Padrão: derivada do --bind.
        #[arg(long)]
        qr_url: Option<String>,
    },
    /// Configura o ambiente: concede a capability de captura ao tcpdump (pede a senha do sudo)
    Setup,
}

#[tokio::main]
pub async fn main() {
    let result = match Args::parse().command {
        Some(Command::Mcp) => crate::mcp::serve_stdio().await,
        Some(Command::Remote { bind, token, qr_url }) => {
            crate::remote::serve_remote(Arc::new(SystemStore), &bind, token.as_deref(), qr_url.as_deref()).await
        }
        Some(Command::Setup) => crate::setup::setup().await,
        None => crate::runner::run().await,
    };
    if let Err(e) = &result {
        eprintln!("minerouter: {e:#}");
    }
    // A leitura de stdin do tokio seguraria o encerramento normal do runtime.
    std::process::exit(result.is_err().into());
}
