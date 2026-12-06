use ainotate::cli::{Cli, Command};
use ainotate::install::{InstallPaths, ProcessRunner, SmAppServiceLoginItem, install, uninstall};
use anyhow::Result;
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
        command @ (Command::Install | Command::Uninstall) => {
            let paths = InstallPaths::default_for_user()?;
            let run = if command == Command::Install {
                install
            } else {
                uninstall
            };
            for line in run(&paths, &ProcessRunner, &SmAppServiceLoginItem)? {
                println!("{line}");
            }
        }
    }
    Ok(())
}
