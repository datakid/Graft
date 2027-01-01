use graft_gui::icon::{viewport, window_icon};

const ICO: &[u8] = include_bytes!("../icon/graft.ico");
const RESOURCES: [&[u8]; 2] = [
    include_bytes!("../icon/graft.res"),
    include_bytes!("../icon/graft-gui.res"),
];

fn word(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn long(bytes: &[u8], at: usize) -> usize {
    word(bytes, at) | word(bytes, at + 2) << 16
}

fn images() -> Vec<(usize, &'static [u8])> {
    (0..word(ICO, 4))
        .map(|index| 6 + 16 * index)
        .map(|entry| {
            let side = if ICO[entry] == 0 {
                256
            } else {
                usize::from(ICO[entry])
            };
            let (len, at) = (long(ICO, entry + 8), long(ICO, entry + 12));
            (side, &ICO[at..at + len])
        })
        .collect()
}

#[test]
fn w40_the_icon_has_the_five_sizes() {
    let sides: Vec<usize> = images().iter().map(|(side, _)| *side).collect();
    assert_eq!(sides, [16, 24, 32, 48, 256]);
}

#[test]
fn w40_the_linked_resource_holds_every_image_of_the_icon_file() {
    for (side, image) in images() {
        for resource in RESOURCES {
            assert!(
                resource.windows(image.len()).any(|window| window == image),
                "{side} px image is not in a linked resource"
            );
        }
    }
}

#[test]
fn w40_the_window_gets_the_largest_image_the_right_way_up() {
    let icon = window_icon();
    assert_eq!((icon.width, icon.height), (256, 256));
    assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    let pixel = |x: usize, y: usize| &icon.rgba[(y * 256 + x) * 4..][..4];
    assert_eq!(pixel(0, 0)[3], 0, "rounded corner");
    assert_eq!(pixel(128, 8), [0xf2, 0xef, 0xe6, 255], "tile");
    let orange = |x, y| pixel(x, y) == [0xc2, 0x40, 0x1f, 255];
    let above = (0..256).filter(|x| (0..128).any(|y| orange(*x, y))).count();
    let below = (0..256)
        .filter(|x| (192..256).any(|y| orange(*x, y)))
        .count();
    assert!(above > 0 && below == 0, "{above} {below}");
    assert!(viewport().icon.is_some());
}
