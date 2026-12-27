"""Turn the rendered PNG files into the small pictures that ship with the app.

    python art/pack.py <covers folder> <icons folder>
"""
import glob
import os
import sys

from PIL import Image

out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../apps/desktop/public/art")
for kind, folder in zip(("covers", "icons"), sys.argv[1:]):
    os.makedirs(os.path.join(out, kind), exist_ok=True)
    total = 0
    for f in sorted(glob.glob(os.path.join(folder, "*.png"))):
        name = os.path.splitext(os.path.basename(f))[0]
        im = Image.open(f)
        to = os.path.join(out, kind, name + ".webp")
        if kind == "covers":
            im.convert("RGB").resize((1600, 667), Image.LANCZOS).save(to, quality=78, method=6)
            small = os.path.join(out, kind, name + "-s.webp")
            im.convert("RGB").resize((480, 200), Image.LANCZOS).save(small, quality=76, method=6)
            total += os.path.getsize(small)
        else:
            im.convert("RGBA").resize((192, 192), Image.LANCZOS).save(to, quality=84, method=6)
        total += os.path.getsize(to)
    print(kind, round(total / 1024), "KB")
