use graft_winf::{forget_note, note_before_disabling, AUTOMOUNT_RECORD};
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("graft_w36_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[test]
fn w36_01_the_setting_is_noted_before_it_is_turned_off() {
    let folder = folder("on");
    assert!(note_before_disabling(&folder, true).expect("note"));
    assert!(folder.join(AUTOMOUNT_RECORD).is_file());
    std::fs::remove_dir_all(&folder).expect("tidy");
}

#[test]
fn w36_02_a_setting_the_person_had_off_is_not_noted() {
    let folder = folder("off");
    assert!(!note_before_disabling(&folder, false).expect("note"));
    assert!(!folder.join(AUTOMOUNT_RECORD).exists());
}

#[test]
fn w36_03_a_note_left_by_a_killed_run_is_still_owed_when_it_reads_off() {
    let folder = folder("left");
    note_before_disabling(&folder, true).expect("note");
    assert!(note_before_disabling(&folder, false).expect("note again"));
    assert!(folder.join(AUTOMOUNT_RECORD).is_file());
    std::fs::remove_dir_all(&folder).expect("tidy");
}

#[test]
fn w36_04_a_forgotten_note_owes_nothing() {
    let folder = folder("forget");
    note_before_disabling(&folder, true).expect("note");
    forget_note(&folder).expect("forget");
    assert!(!note_before_disabling(&folder, false).expect("note"));
    forget_note(&folder).expect("forget twice");
    std::fs::remove_dir_all(&folder).expect("tidy");
}

#[test]
fn w36_05_a_note_that_cannot_be_written_is_an_error() {
    let folder = folder("blocked");
    std::fs::write(&folder, b"a file where the folder should be").expect("block");
    assert!(note_before_disabling(&folder, true).is_err());
    std::fs::remove_file(&folder).expect("tidy");
}
