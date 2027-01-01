import pathlib
import struct
import subprocess
import tempfile
import tomllib
import zlib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
LOGO = ROOT / "logo"
SIZES = (16, 24, 32, 48, 256)


def svg_for(size):
    app = (LOGO / "graft-app-icon.svg").read_text()
    if size > 32:
        return app
    tile = app[: app.index("<g ")]
    small = (LOGO / "graft-mark-small.svg").read_text()
    paths = small[small.index("<path") : small.rindex("</svg>")]
    return f'{tile}<g transform="translate(51 56) scale(.78)">{paths}</g></svg>'


def pixels(png):
    position, data = 8, b""
    while position < len(png):
        length = struct.unpack(">I", png[position : position + 4])[0]
        kind = png[position + 4 : position + 8]
        body = png[position + 8 : position + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour = struct.unpack(">IIBB", body[:10])
            assert (depth, colour) == (8, 6)
        if kind == b"IDAT":
            data += body
        position += 12 + length
    raw, stride = zlib.decompress(data), width * 4
    rows, previous = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, row = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for x in range(stride):
            left = row[x - 4] if x >= 4 else 0
            up = previous[x]
            corner = previous[x - 4] if x >= 4 else 0
            if kind == 1:
                row[x] = (row[x] + left) & 255
            elif kind == 2:
                row[x] = (row[x] + up) & 255
            elif kind == 3:
                row[x] = (row[x] + (left + up) // 2) & 255
            elif kind == 4:
                guess = left + up - corner
                nearest = min((left, up, corner), key=lambda value: abs(guess - value))
                row[x] = (row[x] + nearest) & 255
        rows.append(bytes(row))
        previous = row
    return rows


def image(size, work):
    source = work / f"{size}.svg"
    source.write_text(svg_for(size))
    png = subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), str(source)],
        check=True,
        capture_output=True,
    ).stdout
    bgra = b"".join(
        bytes((row[x + 2], row[x + 1], row[x], row[x + 3]))
        for row in reversed(pixels(png))
        for x in range(0, size * 4, 4)
    )
    mask = bytes(((size + 31) // 32) * 4 * size)
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, len(bgra), 0, 0, 0, 0)
    return header + bgra + mask


def version_of(manifest, table):
    data = tomllib.loads(manifest.read_text())
    for key in table:
        data = data[key]
    return data["version"]


def version_resource(program, version):
    numbers = ",".join(version.split("-")[0].split(".") + ["0"])
    strings = {
        "ProductName": "Graft",
        "FileDescription": "Graft",
        "FileVersion": version,
        "ProductVersion": version,
        "OriginalFilename": program,
    }
    values = "".join(f'      VALUE "{key}", "{value}"\n' for key, value in strings.items())
    return (
        f"1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\n"
        "FILEOS 0x40004\nFILETYPE 0x1\nBEGIN\n"
        '  BLOCK "StringFileInfo"\n  BEGIN\n    BLOCK "040904B0"\n    BEGIN\n'
        f"{values}"
        "    END\n  END\n"
        '  BLOCK "VarFileInfo"\n  BEGIN\n    VALUE "Translation", 0x409, 1200\n  END\n'
        "END\n"
    )


def main():
    programs = (
        ("graft.res", "graft.exe", version_of(ROOT / "Cargo.toml", ("workspace", "package"))),
        ("graft-gui.res", "graft-gui.exe", version_of(HERE.parent / "Cargo.toml", ("package",))),
    )
    with tempfile.TemporaryDirectory() as directory:
        work = pathlib.Path(directory)
        images = [image(size, work) for size in SIZES]
        offset = 6 + 16 * len(images)
        entries = b""
        for size, data in zip(SIZES, images):
            entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
            offset += len(data)
        ico = struct.pack("<HHH", 0, 1, len(images)) + entries + b"".join(images)
        (HERE / "graft.ico").write_bytes(ico)
        (work / "graft.ico").write_bytes(ico)
        for resource, program, version in programs:
            (work / "graft.rc").write_text('1 ICON "graft.ico"\n' + version_resource(program, version))
            subprocess.run(["llvm-rc", "/FO", str(HERE / resource), "graft.rc"], check=True, cwd=work)


main()
