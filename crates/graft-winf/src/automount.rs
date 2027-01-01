use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

pub const AUTOMOUNT_RECORD: &str = "automount-was-on.txt";

const RECORD_TEXT: &str =
    "GRAFT turned automatic mounting of new volumes off and has not turned it back on yet.\n";

pub fn automount_is_owed(folder: &Path) -> bool {
    folder.join(AUTOMOUNT_RECORD).is_file()
}

pub fn note_before_disabling(folder: &Path, enabled_now: bool) -> io::Result<bool> {
    if automount_is_owed(folder) {
        return Ok(true);
    }
    if !enabled_now {
        return Ok(false);
    }
    fs::create_dir_all(folder)?;
    let mut file = File::create(folder.join(AUTOMOUNT_RECORD))?;
    file.write_all(RECORD_TEXT.as_bytes())?;
    file.sync_all()?;
    Ok(true)
}

pub fn forget_note(folder: &Path) -> io::Result<()> {
    match fs::remove_file(folder.join(AUTOMOUNT_RECORD)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}
