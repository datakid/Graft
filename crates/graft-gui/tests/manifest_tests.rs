#![cfg(all(windows, target_env = "msvc"))]

#[test]
fn u_gui_the_window_program_asks_for_administrator_rights() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_graft-gui")).expect("read graft-gui.exe");
    let wanted = b"level='requireAdministrator'";
    assert!(program.windows(wanted.len()).any(|part| part == wanted));
}
