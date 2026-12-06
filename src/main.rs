use ainotate::cli::{Cli, Command};
use anyhow::{Result, bail};
use clap::Parser;

fn main() -> Result<()> {
    match Cli::parse().command() {
        Command::App => println!("ainotate"),
        Command::Review { .. } => bail!("The review command is not implemented yet."),
        Command::Mcp => bail!("The MCP server is not implemented yet."),
        Command::Install => bail!("The install command is not implemented yet."),
        Command::Uninstall => bail!("The uninstall command is not implemented yet."),
    }
    Ok(())
}
