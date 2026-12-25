use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{FontData, FontDefinitions, FontFamily};

fn candidates(monospace: bool) -> Vec<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let names: [&str; 2] = if monospace {
            ["consola.ttf", "cour.ttf"]
        } else {
            ["segoeui.ttf", "arial.ttf"]
        };
        names
            .iter()
            .map(|name| PathBuf::from(&root).join("Fonts").join(name))
            .collect()
    } else {
        let name = if monospace {
            "DejaVuSansMono.ttf"
        } else {
            "DejaVuSans.ttf"
        };
        vec![PathBuf::from("/usr/share/fonts/truetype/dejavu").join(name)]
    }
}

fn first_readable(monospace: bool) -> Result<Vec<u8>, String> {
    let paths = candidates(monospace);
    paths
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .ok_or_else(|| format!("no system font found, looked for {paths:?}"))
}

pub fn system_fonts() -> Result<FontDefinitions, String> {
    let mut fonts = FontDefinitions::empty();
    for (name, monospace, family) in [
        ("ui", false, FontFamily::Proportional),
        ("mono", true, FontFamily::Monospace),
    ] {
        let data = FontData::from_owned(first_readable(monospace)?);
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        fonts
            .families
            .entry(family)
            .or_default()
            .push(name.to_string());
    }
    Ok(fonts)
}
