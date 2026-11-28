#!/usr/bin/env python3
"""Create platform icon resources from the checked-in raster artwork."""
import pathlib
import struct
import subprocess

base = pathlib.Path(__file__).resolve().parent
source = base / "icon-source.svg.png"
iconset = base / "Current.iconset"
if not all((iconset / name).exists() for name in ("icon_16x16.png", "icon_32x32.png", "icon_32x32@2x.png", "icon_128x128.png", "icon_256x256.png")):
    iconset.mkdir(exist_ok=True)
    sizes = [("icon_16x16.png", 16), ("icon_16x16@2x.png", 32),
             ("icon_32x32.png", 32), ("icon_32x32@2x.png", 64),
             ("icon_128x128.png", 128), ("icon_128x128@2x.png", 256),
             ("icon_256x256.png", 256), ("icon_256x256@2x.png", 512),
             ("icon_512x512.png", 512), ("icon_512x512@2x.png", 1024)]
    for name, size in sizes:
        subprocess.run(["sips", "-z", str(size), str(size), str(source), "--out", str(iconset / name)], check=True, stdout=subprocess.DEVNULL)

if subprocess.os.name == "posix" and subprocess.sys.platform == "darwin":
    subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(base / "Current.icns")], check=True)
images = [(16, "icon_16x16.png"), (32, "icon_32x32.png"), (64, "icon_32x32@2x.png"), (128, "icon_128x128.png"), (256, "icon_256x256.png")]
data = [(size, (iconset / name).read_bytes()) for size, name in images]
offset = 6 + 16 * len(data)
directory, payload = b"", b""
for size, image in data:
    directory += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(image), offset)
    payload += image
    offset += len(image)
(base / "Current.ico").write_bytes(struct.pack("<HHH", 0, 1, len(data)) + directory + payload)
