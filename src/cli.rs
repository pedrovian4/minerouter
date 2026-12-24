//! Linha de comando, compartilhada pelos binários `minerouter` e `mr`.

use clap::{Parser, Subcommand};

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
}

#[tokio::main]
pub async fn main() {
    let result = match Args::parse().command {
        Some(Command::Mcp) => crate::mcp::serve_stdio().await,
        None => crate::runner::run().await,
    };
    if let Err(e) = &result {
        eprintln!("minerouter: {e:#}");
    }
    // A leitura de stdin do tokio seguraria o encerramento normal do runtime.
    std::process::exit(result.is_err().into());
}
