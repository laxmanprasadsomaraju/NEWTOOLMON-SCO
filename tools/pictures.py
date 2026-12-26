"""Turns the PNG screenshots of tools/pictures.cjs into small WebP files: python3 tools/pictures.py <from> <to>"""
import pathlib, sys
from PIL import Image

source, target = map(pathlib.Path, sys.argv[1:3])
for png in sorted(source.glob("*.png")):
    picture = Image.open(png).convert("RGB")
    width = min(picture.width, 2000)
    picture = picture.resize((width, round(picture.height * width / picture.width)), Image.LANCZOS)
    picture.save(target / f"{png.stem}.webp", quality=84, method=6)
