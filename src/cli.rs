use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(version, about = "Capture website feedback on macOS")]
pub struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Debug, PartialEq, Eq, Subcommand)]
pub enum Command {
    #[command(skip)]
    App,
    /// Open a website for review.
    Review {
        url: String,
        /// Directory that will hold the review notes.
        #[arg(long, value_name = "DIR")]
        project: Option<PathBuf>,
    },
    /// Serve review tools over MCP stdio.
    Mcp,
    /// Set up the CLI and agent integrations.
    Install,
    /// Remove the CLI and agent integrations.
    Uninstall,
}

impl Cli {
    pub fn command(&self) -> Command {
        self.command.clone().unwrap_or(Command::App)
    }
}

pub fn normalize_url(url: &str) -> String {
    let has_scheme = url.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
    });
    if has_scheme {
        url.to_owned()
    } else {
        format!("http://{url}")
    }
}
