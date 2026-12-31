use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Evidence,
    ResumeFolder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    pub field: Field,
    pub at: Option<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub problem: Option<String>,
}

#[cfg(windows)]
fn roots() -> Vec<PathBuf> {
    ('A'..='Z')
        .map(|letter| PathBuf::from(format!("{letter}:\\")))
        .filter(|root| root.is_dir())
        .collect()
}

#[cfg(not(windows))]
fn roots() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

impl Browser {
    pub fn open(field: Field, start: &str) -> Browser {
        let start = Path::new(start.trim());
        let mut browser = Browser {
            field,
            at: None,
            folders: Vec::new(),
            problem: None,
        };
        browser.go((start.is_absolute() && start.is_dir()).then(|| start.to_path_buf()));
        browser
    }

    pub fn go(&mut self, at: Option<PathBuf>) {
        self.problem = None;
        self.folders = match &at {
            None => roots(),
            Some(folder) => match std::fs::read_dir(folder) {
                Ok(entries) => {
                    let mut folders: Vec<PathBuf> = entries
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|path| path.is_dir())
                        .collect();
                    folders.sort();
                    folders
                }
                Err(error) => {
                    self.problem = Some(format!("cannot read this folder: {error}"));
                    Vec::new()
                }
            },
        };
        self.at = at;
    }

    pub fn up(&mut self) {
        let parent = self.at.as_deref().and_then(Path::parent);
        self.go(parent.map(Path::to_path_buf));
    }
}
