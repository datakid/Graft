const PROGRAMS: [(&str, &[u8]); 2] = [
    ("graft.exe", include_bytes!("../icon/graft.res")),
    ("graft-gui.exe", include_bytes!("../icon/graft-gui.res")),
];
const WORKSPACE: &str = include_str!("../../../Cargo.toml");
const VERSION_RESOURCE: usize = 16;

fn word(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn long(bytes: &[u8], at: usize) -> usize {
    word(bytes, at) | word(bytes, at + 2) << 16
}

fn aligned(at: usize) -> usize {
    at.next_multiple_of(4)
}

fn version_block(res: &[u8]) -> &[u8] {
    let mut at = 0;
    while at < res.len() {
        let (data, header) = (long(res, at), long(res, at + 4));
        if word(res, at + 8) == 0xffff && word(res, at + 10) == VERSION_RESOURCE {
            return &res[at + header..at + header + data];
        }
        at = aligned(at + header + data);
    }
    panic!("no version resource");
}

fn text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16(&units).expect("UTF-16")
}

fn strings(block: &[u8], at: usize, found: &mut Vec<(String, String)>) {
    let (end, value_len, is_text) = (
        at + word(block, at),
        word(block, at + 2),
        word(block, at + 4) == 1,
    );
    let key = text(&block[at + 6..end]);
    let value_at = aligned(at + 6 + (key.encode_utf16().count() + 1) * 2);
    let value_len = if is_text { value_len * 2 } else { value_len };
    if is_text && value_len > 0 {
        let value = text(&block[value_at..end.min(value_at + value_len)]);
        found.push((key, value));
    }
    let mut child = aligned(value_at + value_len);
    while child < end {
        strings(block, child, found);
        child = aligned(child + word(block, child));
    }
}

fn version_of(program: &str) -> &'static str {
    if program == "graft-gui.exe" {
        return env!("CARGO_PKG_VERSION");
    }
    WORKSPACE
        .split_once("[workspace.package]")
        .and_then(|(_, table)| table.split_once("version = \""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(version, _)| version)
        .expect("the workspace version")
}

#[test]
fn w43_each_program_names_itself_and_its_crate_version() {
    for (program, res) in PROGRAMS {
        let mut found = Vec::new();
        strings(version_block(res), 0, &mut found);
        let value = |name: &str| {
            found
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(value("ProductName"), Some("Graft"), "{program}");
        assert_eq!(value("FileVersion"), Some(version_of(program)), "{program}");
        assert_eq!(
            value("ProductVersion"),
            Some(version_of(program)),
            "{program}"
        );
        assert_eq!(value("OriginalFilename"), Some(program));
    }
}

#[test]
fn w43_the_numeric_versions_are_the_crate_version() {
    for (program, res) in PROGRAMS {
        let block = version_block(res);
        let fixed = block
            .windows(4)
            .position(|window| window == 0xfeef_04bd_u32.to_le_bytes())
            .expect("fixed file information");
        let mut parts = version_of(program)
            .split(['.', '-'])
            .map(|part| part.parse::<usize>().unwrap_or_default());
        let mut next = || parts.next().unwrap_or_default();
        let (major, minor, patch) = (next(), next(), next());
        for at in [fixed + 8, fixed + 16] {
            assert_eq!(long(block, at), major << 16 | minor, "{program}");
            assert_eq!(long(block, at + 4), patch << 16, "{program}");
        }
    }
}

#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn w43_the_built_window_program_holds_its_version_resource() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_graft-gui")).expect("read the program");
    let block = version_block(PROGRAMS[1].1);
    assert!(program.windows(block.len()).any(|window| window == block));
}
