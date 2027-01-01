use eframe::egui::{IconData, ViewportBuilder};

const ICON_FILE: &[u8] = include_bytes!("../icon/graft.ico");
const DIRECTORY_AT: usize = 6;
const ENTRY_LEN: usize = 16;
const BITMAP_HEADER_LEN: usize = 40;

fn number(bytes: &[u8], at: usize, len: usize) -> usize {
    bytes[at..at + len]
        .iter()
        .rev()
        .fold(0, |total, byte| (total << 8) | usize::from(*byte))
}

pub fn window_icon() -> IconData {
    let (side, at) = (0..number(ICON_FILE, 4, 2))
        .map(|index| DIRECTORY_AT + index * ENTRY_LEN)
        .map(|entry| {
            let side = match ICON_FILE[entry] {
                0 => 256,
                side => usize::from(side),
            };
            (side, number(ICON_FILE, entry + 12, 4))
        })
        .max()
        .unwrap_or_default();
    let pixels = &ICON_FILE[at + BITMAP_HEADER_LEN..][..side * side * 4];
    let rgba = pixels
        .chunks_exact(side * 4)
        .rev()
        .flat_map(|row| row.chunks_exact(4))
        .flat_map(|bgra| [bgra[2], bgra[1], bgra[0], bgra[3]])
        .collect();
    IconData {
        rgba,
        width: side as u32,
        height: side as u32,
    }
}

pub fn viewport() -> ViewportBuilder {
    ViewportBuilder::default()
        .with_inner_size([820.0, 560.0])
        .with_min_inner_size([640.0, 420.0])
        .with_icon(window_icon())
}
