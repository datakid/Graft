use std::process::ExitCode;

#[cfg(not(windows))]
use graft_cli::{execute as run_command, HELP};
#[cfg(windows)]
use graft_cli::{windows::execute as run_command, windows::HELP};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print!("{HELP}");
        return ExitCode::from(graft_cli::EXIT_USAGE as u8);
    }
    match graft_cli::parse(&args) {
        Ok(options) => ExitCode::from(run_command(&options) as u8),
        Err(error) => {
            eprintln!("usage error: {}", error.message);
            print!("{HELP}");
            ExitCode::from(graft_cli::EXIT_USAGE as u8)
        }
    }
}
