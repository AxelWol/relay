"""Fails if a picture of the screen does not show the first page of Relay: an app can run and still have
an empty window, or only say that it could not start.

Looks for our logo: dark green with a yellow seal. Only the first page has it.
Usage: shows-relay.py picture   (needs `sips` of macOS or `convert` of ImageMagick, except for BMP)"""
import shutil, struct, subprocess, sys, tempfile

NEAR = 14
COLOURS = {"green": ((0x0B, 0x5C, 0x6B), 0.002), "yellow": ((0xF2, 0xB7, 0x05), 0.00003)}

picture = sys.argv[1]
if not picture.endswith(".bmp"):
    bmp = tempfile.mkdtemp() + "/picture.bmp"
    if shutil.which("sips"):
        command = ["sips", "-s", "format", "bmp", picture, "--out", bmp]
    else:
        command = ["convert", picture, "-type", "TrueColor", "BMP3:" + bmp]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    picture = bmp
with open(picture, "rb") as f:
    data = f.read()
start = struct.unpack_from("<I", data, 10)[0]
width, height = struct.unpack_from("<ii", data, 18)
size = struct.unpack_from("<H", data, 28)[0] // 8
height = abs(height)
line = (width * size + 3) // 4 * 4
found = dict.fromkeys(COLOURS, 0)
seen = 0
for y in range(0, height, 2):
    row = data[start + y * line :][: width * size]
    for x in range(0, width * size, size * 2):
        seen += 1
        # A BMP stores blue, green, red.
        for name, (colour, _) in COLOURS.items():
            found[name] += all(abs(row[x + 2 - i] - colour[i]) <= NEAR for i in range(3))
for name, (_, part) in COLOURS.items():
    print(f"{sys.argv[1]}: {found[name] / seen:.3%} {name}, at least {part:.3%} expected")
sys.exit(any(found[name] / seen < part for name, (_, part) in COLOURS.items()))
