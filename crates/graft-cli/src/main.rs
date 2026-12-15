use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print!("{}", graft_cli::HELP);
        return ExitCode::from(graft_cli::EXIT_USAGE as u8);
    }
    match graft_cli::parse(&args) {
        Ok(options) => ExitCode::from(graft_cli::execute(&options) as u8),
        Err(error) => {
            eprintln!("usage error: {}", error.message);
            print!("{}", graft_cli::HELP);
            ExitCode::from(graft_cli::EXIT_USAGE as u8)
        }
    }
}
