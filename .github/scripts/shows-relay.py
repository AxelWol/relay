"""Fails if a picture of the screen does not show Relay: an app can run and still have an empty window.

Looks for the dark green of our logo and buttons. A home screen or a system dialog does not have it.
Usage: shows-relay.py picture   (needs `sips` of macOS or `convert` of ImageMagick, except for BMP)"""
import shutil, struct, subprocess, sys, tempfile

GREEN, NEAR, PART = (0x0B, 0x5C, 0x6B), 14, 0.002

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
found = seen = 0
for y in range(0, height, 2):
    row = data[start + y * line :][: width * size]
    for x in range(0, width * size, size * 2):
        seen += 1
        # A BMP stores blue, green, red.
        found += all(abs(row[x + 2 - i] - GREEN[i]) <= NEAR for i in range(3))
print(f"{sys.argv[1]}: {found / seen:.2%} in the green of Relay, at least {PART:.2%} expected")
sys.exit(found / seen < PART)
