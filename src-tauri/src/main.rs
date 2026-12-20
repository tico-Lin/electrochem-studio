// Prevents an extra console window on Windows release GUI launches while preserving CLI output.
#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use clap::Parser;
use electrochem_studio_lib::cli::{execute_cli_command, Cli, Commands};

fn main() {
    let cli = Cli::parse();
    match cli.command {
        None | Some(Commands::Gui) => electrochem_studio_lib::run(),
        Some(cmd) => {
            if let Err(err) = execute_cli_command(cmd) {
                eprintln!("Error: {err}");
                std::process::exit(1);
            }
        }
    }
}
