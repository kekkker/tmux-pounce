mod action;
mod commands;
mod config;
mod dirs;
mod formatter;
mod hinter;
mod huffman;
mod input_socket;
mod log;
mod patterns;
mod state;
mod style;
mod tmux;
mod view;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use action::Overrides;

#[derive(Parser)]
#[command(
    name = "tmux-fingers",
    version,
    about = "Copy pasting in tmux with letter hints"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show hints over a pane
    Start {
        /// Pane id (also accepts tmux target-pane tokens like {left})
        pane_id: String,
        /// Mode: "default" or "jump"
        #[arg(long, default_value = "default", value_parser = ["default", "jump"])]
        mode: String,
        /// Comma separated list of pattern names
        #[arg(long)]
        patterns: Option<String>,
        /// Jump to every occurrence of this text instead of pattern matches
        /// (implies --mode jump)
        #[arg(long, conflicts_with = "patterns", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        seek: Option<String>,
        /// Command to which the output will be piped
        #[arg(long)]
        main_action: Option<String>,
        /// Command to which the output will be piped when holding CTRL key
        #[arg(long)]
        ctrl_action: Option<String>,
        /// Command to which the output will be piped when holding ALT key
        #[arg(long)]
        alt_action: Option<String>,
        /// Command to which the output will be piped when holding SHIFT key
        #[arg(long)]
        shift_action: Option<String>,
    },
    /// Read @fingers-* options and set up key bindings
    LoadConfig,
    /// Deliver a key press to a running `start`
    #[command(hide = true)]
    SendInput { input: String },
    /// Print the version
    Version,
    /// Print debugging information
    Info,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let Some(command) = cli.command else {
        use clap::CommandFactory;
        let _ = Cli::command().print_help();
        return ExitCode::SUCCESS;
    };

    if let Err(e) = dirs::ensure() {
        eprintln!(
            "tmux-fingers: could not create {}: {e}",
            dirs::root().display()
        );
        return ExitCode::FAILURE;
    }

    match command {
        Command::Start {
            pane_id,
            mode,
            patterns,
            seek,
            main_action,
            ctrl_action,
            alt_action,
            shift_action,
        } => {
            commands::start::run(commands::start::Args {
                pane: pane_id,
                jump: mode == "jump" || seek.is_some(),
                patterns,
                seek,
                overrides: Overrides {
                    main: main_action,
                    ctrl: ctrl_action,
                    alt: alt_action,
                    shift: shift_action,
                },
            });
        }
        Command::LoadConfig => return commands::load_config::run(),
        Command::SendInput { input } => {
            if let Err(e) = input_socket::send_message(&dirs::socket_path(), &input) {
                log::error(format!("send-input {input}: {e}"));
                return ExitCode::FAILURE;
            }
        }
        Command::Version => println!("{}", env!("CARGO_PKG_VERSION")),
        Command::Info => commands::info(),
    }
    ExitCode::SUCCESS
}
