"""Assemble rendered frames into an animated GIF of the simulation.

usage: python make_gif.py out.gif frame1.png frame2.png ... [--hold=2000] [--ms=350]
"""

import sys

from PIL import Image

WIDTH = 1080


def main() -> None:
    out = sys.argv[1]
    args = sys.argv[2:]
    hold = 2000
    delay = 350
    paths = []
    for arg in args:
        if arg.startswith("--hold="):
            hold = int(arg.split("=", 1)[1])
        elif arg.startswith("--ms="):
            delay = int(arg.split("=", 1)[1])
        else:
            paths.append(arg)

    frames = []
    for path in paths:
        img = Image.open(path).convert("RGB")
        scale = WIDTH / img.width
        img = img.resize((WIDTH, round(img.height * scale)), Image.LANCZOS)
        frames.append(img.convert("P", palette=Image.ADAPTIVE, colors=128))

    durations = [delay] * (len(frames) - 1) + [hold]
    frames[0].save(
        out,
        save_all=True,
        append_images=frames[1:],
        duration=durations,
        loop=0,
        optimize=True,
        disposal=2,
    )
    print(f"wrote {out} with {len(frames)} frames")


if __name__ == "__main__":
    main()
