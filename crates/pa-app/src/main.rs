mod cli;
mod gui;

use anyhow::Result;
use clap::Parser;
use cli::{Cli, Commands, run_cli_command};
use std::path::PathBuf;

fn main() -> Result<()> {
    let raw_args: Vec<String> = std::env::args().collect();

    // Windows Explorer Drag-and-Drop support:
    if raw_args.len() == 2 {
        let arg = &raw_args[1];
        let lower = arg.to_ascii_lowercase();
        if (lower.ends_with(".3mf") || lower.ends_with(".stl")) && PathBuf::from(arg).exists() {
            return gui::launch_gui(Some(PathBuf::from(arg)));
        }
    }

    let parsed = Cli::parse();
    let dest_dir = parsed.dest_dir.clone();
    let command = parsed.command.unwrap_or(Commands::Gui { input: None });

    if let Some(gui_file) = run_cli_command(command, dest_dir.as_deref())? {
        gui::launch_gui(gui_file)?;
    }

    Ok(())
}
