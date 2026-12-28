#![cfg(all(windows, feature = "live-vhd"))]

use graft_winf::KeepAwake;
use std::process::Command;

fn system_requests() -> String {
    let output = Command::new("powercfg")
        .arg("/requests")
        .output()
        .expect("run powercfg");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "powercfg /requests: {text}");
    text.lines()
        .skip_while(|line| line.trim() != "SYSTEM:")
        .skip(1)
        .take_while(|line| !line.trim().ends_with(':'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn this_process_is_listed() -> bool {
    let exe = std::env::current_exe().expect("this test binary");
    let name = exe.file_name().expect("a file name").to_string_lossy();
    system_requests().contains(name.as_ref())
}

#[test]
fn w_power_01_windows_lists_the_request_only_while_a_guard_lives() {
    assert!(!this_process_is_listed(), "{}", system_requests());
    let first = KeepAwake::request().expect("the first guard");
    let second = KeepAwake::request().expect("the second guard");
    assert!(this_process_is_listed(), "{}", system_requests());
    drop(first);
    assert!(this_process_is_listed(), "{}", system_requests());
    drop(second);
    assert!(!this_process_is_listed(), "{}", system_requests());
}
