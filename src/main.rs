use ainotate::cli::{Cli, Command};
use anyhow::{Result, bail};
use clap::Parser;

fn main() -> Result<()> {
    match Cli::parse().command() {
        Command::App => {
            if std::os::unix::process::parent_id() == 1 {
                ainotate::app::run_app();
            }
            ainotate::ipc::client::launch_app_bundle()?;
        }
        Command::Review { url, project } => ainotate::app::review_cli(url, project)?,
        Command::Mcp => ainotate::mcp::run_stdio()?,
        Command::Install => bail!("The install command is not implemented yet."),
        Command::Uninstall => bail!("The uninstall command is not implemented yet."),
    }
    Ok(())
}
