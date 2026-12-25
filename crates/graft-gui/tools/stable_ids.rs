use std::process::Command;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let rustc = args.remove(0);
    let value =
        |flag: &str, args: &[String]| args.windows(2).find(|p| p[0] == flag).map(|p| p[1].clone());
    let name = value("--crate-name", &args).unwrap_or_default();
    if name.starts_with("graft_") {
        let kind = value("--crate-type", &args).unwrap_or_else(|| "test".into());
        for arg in &mut args {
            if arg.starts_with("metadata=") {
                *arg = format!("metadata={name}-{kind}");
            }
        }
    }
    let status = Command::new(rustc).args(args).status().expect("rustc runs");
    std::process::exit(status.code().unwrap_or(1));
}
