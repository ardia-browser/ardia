from pathlib import Path

from PIL import Image

from phone_app_icons import MAC, PARTS, SOURCE, capture_mac_icon, gradient, silhouette

OUT = Path("output/brand/ardia/final")
OUT.mkdir(parents=True, exist_ok=True)
LZ = Image.Resampling.LANCZOS


def fit(image, size, fraction):
    side = round(size * fraction)
    result = Image.new("RGBA", (size, size))
    result.paste(image.resize((side, side), LZ), ((size - side) // 2, (size - side) // 2))
    return result


native_mac, _ = capture_mac_icon(MAC / "AppIcon.icon")
tile = Image.open(SOURCE / "app-icon.png").convert("RGBA")
square = gradient("C5D9EA 9BB9D2")
square.paste(tile, mask=tile)
square.save(OUT / "tile-square-1024.png")
square.resize((180, 180), LZ).save(OUT / "apple-touch-icon.png")
for px in (16, 32, 64, 128, 180, 256, 512, 1024):
    native_mac.resize((px, px), LZ).save(OUT / f"icon-{px}.png")

base = [Image.open(MAC / f"AppIcon.icon/Assets/{part}-light.png").convert("RGBA") for part in PARTS]
mark = Image.open(SOURCE / "mark.png").convert("RGBA")
bounds = mark.getbbox()
mark.crop(bounds).save(OUT / "mark-trim.png")
glyph = silhouette(base)
glyph = glyph.crop(glyph.getbbox())

for scale in (1, 2, 3):
    suffix = "" if scale == 1 else f"@{scale}x"
    fit(glyph, 16 * scale, 1).save(OUT / f"new-tab-mark{suffix}.png")
