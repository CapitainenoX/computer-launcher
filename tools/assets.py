"""Builds the launcher's images and the two title-screen resource packs from the owner's own art.

Sources (owner's art, not third-party): Computer Game/assets (logo, banner, kit sheets on magenta)
and Computeur SMP/assets (logo). Run: python tools/assets.py
"""
import json
import zipfile
from io import BytesIO
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage as nd

ROOT = Path(__file__).resolve().parent.parent
DESK = ROOT.parent
GAME = DESK / "Computer Game" / "assets"
SMP = DESK / "Computeur SMP" / "assets"
OUT = ROOT / "src" / "assets"
PACKS = ROOT / "packs"


def key(im):
    """Magenta to transparency (same method as Computer Game/pack/art.py)."""
    a = np.array(im.convert("RGB")).astype(float)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    m = np.minimum(r, b) - g
    bg = (r > 205) & (b > 205) & (g < 60)
    near = nd.binary_dilation(bg, iterations=3) & ~bg
    mix = np.where(near, np.clip(m / 255, 0, .96), 0)
    al = np.where(bg, 0, 1 - mix)
    col = np.clip((a - mix[..., None] * np.array([255, 0, 255])) / np.maximum(1 - mix, .04)[..., None], 0, 255)
    col[bg] = 0
    return Image.fromarray(np.dstack([col, al * 255]).round().astype(np.uint8), "RGBA")


def shrink(im, w, h):
    """Area-correct scaling that does not darken the edges."""
    a = np.array(im.convert("RGBA")).astype(float)
    a[..., :3] *= a[..., 3:] / 255
    ch = [np.array(Image.fromarray(a[..., i].astype(np.float32)).resize((w, h), Image.LANCZOS)) for i in range(4)]
    al = np.clip(ch[3], 0, 255)
    col = [np.clip(c / np.maximum(al, 1) * 255, 0, 255) for c in ch[:3]]
    return Image.fromarray(np.dstack(col + [al]).round().astype(np.uint8), "RGBA")


def trim(im):
    box = im.getchannel("A").point(lambda v: 255 if v > 8 else 0).getbbox()
    return im.crop(box) if box else im


def fit(im, w, h):
    im = trim(im)
    k = min(w / im.width, h / im.height)
    return shrink(im, max(1, round(im.width * k)), max(1, round(im.height * k)))


def gray(im):
    """Black and white version, alpha kept (the launcher is monochrome)."""
    im = im.convert("RGBA")
    g = im.convert("L")
    return Image.merge("RGBA", (g, g, g, im.getchannel("A")))


def square(im, size):
    im = fit(im, size, size)
    c = Image.new("RGBA", (size, size))
    c.alpha_composite(im, ((size - im.width) // 2, (size - im.height) // 2))
    return c


def icons():
    (OUT / "icons").mkdir(parents=True, exist_ok=True)
    nav = key(Image.open(GAME / "kit" / "nav.png"))
    n = nav.width // 4
    names = "grid sword bolt face hat people gear door gift star tag spark back plus loop lock".split()
    for i, k in enumerate(names):
        cell = nav.crop((i % 4 * n, i // 4 * n, i % 4 * n + n, i // 4 * n + n))
        gray(square(cell, 64)).save(OUT / "icons" / f"{k}.png")
    hud = key(Image.open(GAME / "kit2" / "hud.png"))
    for name, box in {"bars1": (790, 405, 885, 495), "bars2": (790, 500, 885, 590),
                      "bars3": (790, 600, 885, 690), "head1": (1055, 600, 1145, 690),
                      "head2": (1160, 600, 1250, 690)}.items():
        gray(square(hud.crop(box), 64)).save(OUT / "icons" / f"{name}.png")
    lobby = key(Image.open(GAME / "kit2" / "lobby3.png"))
    q = lobby.width // 4
    for name, (cx, cy) in {"crown": (0, 0), "button": (2, 0), "hourglass": (1, 3), "sliders": (3, 3)}.items():
        gray(square(lobby.crop((cx * q, cy * q, cx * q + q, cy * q + q)), 64)).save(OUT / "icons" / f"{name}.png")


def logos():
    game = Image.open(GAME / "logo.png").convert("RGBA")
    smp = Image.open(SMP / "computer-smp-logo.png").convert("RGBA")
    square(game, 320).save(OUT / "logo-game.png")
    square(smp, 320).save(OUT / "logo-smp.png")
    fit(Image.open(GAME / "banner.png").convert("RGBA"), 900, 104).save(OUT / "banner-game.png")
    fit(Image.open(SMP / "computer-smp-logo-texte.png").convert("RGBA"), 900, 104).save(OUT / "banner-smp.png")
    # The computer alone (top of the logo) for the app icon and the splash.
    pc = game.crop((230, 0, 800, 620))
    square(pc, 1024).save(ROOT / "src-tauri" / "app-icon.png")
    square(pc, 256).save(OUT / "computer.png")


def title_pack(name, banner, label):
    """Replaces the Minecraft title (textures/gui/title/minecraft.png, 1024x256, top 176 rows shown)."""
    tex = Image.new("RGBA", (1024, 256))
    b = fit(banner, 1000, 168)
    tex.alpha_composite(b, ((1024 - b.width) // 2, (176 - b.height) // 2))
    meta = {"pack": {"description": f"§a{label}§r\n§7Logo du titre", "min_format": 79, "max_format": 999}}
    icon = square(Image.open(GAME / "logo.png").convert("RGBA"), 128)
    buf = BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("pack.mcmeta", json.dumps(meta, ensure_ascii=False, indent=2))
        for path, im in [("assets/minecraft/textures/gui/title/minecraft.png", tex), ("pack.png", icon)]:
            data = BytesIO(); im.save(data, "PNG"); z.writestr(path, data.getvalue())
    PACKS.mkdir(exist_ok=True)
    (PACKS / f"{name}.zip").write_bytes(buf.getvalue())
    tex.save(PACKS / f"{name}-preview.png")


if __name__ == "__main__":
    icons()
    logos()
    title_pack("computer-title-game", Image.open(GAME / "banner.png").convert("RGBA"), "Computer Game")
    title_pack("computer-title-smp", Image.open(SMP / "computer-smp-logo-texte.png").convert("RGBA"), "Computer SMP")
    print("ok")
