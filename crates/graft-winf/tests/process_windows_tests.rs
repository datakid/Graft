#![cfg(windows)]

use graft_winf::{boot_id, process_is_alive};
use std::process::{Child, Command};

fn spawn_sleeper() -> Child {
    Command::new("cmd")
        .args(["/C", "ping -n 60 127.0.0.1 > nul"])
        .spawn()
        .expect("spawn a child that runs for a minute")
}

#[test]
fn w_proc_01_this_process_is_alive() {
    assert_eq!(process_is_alive(std::process::id()), Ok(true));
}

#[test]
fn w_proc_01_a_running_child_is_alive() {
    let mut child = spawn_sleeper();
    let alive = process_is_alive(child.id());
    child.kill().expect("kill the child");
    child.wait().expect("wait for the child");
    assert_eq!(alive, Ok(true));
}

#[test]
fn w_proc_01_a_child_that_was_waited_on_is_dead() {
    let mut child = spawn_sleeper();
    let pid = child.id();
    child.kill().expect("kill the child");
    child.wait().expect("wait for the child");
    assert_eq!(process_is_alive(pid), Ok(false));
}

#[test]
fn w_proc_01_a_child_that_was_dropped_is_dead() {
    let mut child = spawn_sleeper();
    let pid = child.id();
    child.kill().expect("kill the child");
    child.wait().expect("wait for the child");
    drop(child);
    assert_eq!(process_is_alive(pid), Ok(false));
}

#[test]
fn w_proc_02_boot_id_is_stable_across_two_calls() {
    let first = boot_id().expect("first boot id");
    let second = boot_id().expect("second boot id");
    assert_eq!(first, second);
}

#[test]
fn w_proc_02_boot_id_is_non_empty_lowercase_hex() {
    let id = boot_id().expect("boot id");
    assert!(!id.is_empty());
    assert!(id
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
}
