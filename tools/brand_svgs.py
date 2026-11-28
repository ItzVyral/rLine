"""Génère les SVG sources de l'identité rLine à partir de la planche design.

Les tracés (glyphe « r », barre, mot « rLine ») sont extraits tels quels de
`design/rLine - Visual design (tiny version).svg` pour rester fidèles au design.
Usage : python tools/brand_svgs.py
"""
import re, pathlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
SRC = (ROOT / "design" / "rLine - Visual design (tiny version).svg").read_text(encoding="utf8")
OUT = ROOT / "assets" / "brand"
OUT.mkdir(parents=True, exist_ok=True)

CERISE, VELVET, WHITE, DARK = "#E5202D", "#A3141C", "#FFFFFF", "#0B0B10"

def path_at(prefix: str) -> str:
    m = re.search(r'<path d="(M' + re.escape(prefix) + r'[^"]*)"', SRC)
    assert m, prefix
    return m.group(1)

# Glyphe de l'icône light (boîte 1267,94 – 133.382 x 131)
R_GLYPH = path_at("1317.36 183.42")
BAR = path_at("1351.18 157.082")
BOX_X, BOX_Y, BOX_W, BOX_H = 1267.0, 94.0, 133.382, 131.0

# Mot-symbole « rLine » (carte logo)
WORD = [path_at(p) for p in ("548.271 189.686", "589.664 193.009", "653.239 190.117", "685.528 193.009", "753.72 194.433")]

def glyph_group(size: float, r_fill: str, bar_fill: str, scale_boost: float = 1.0) -> str:
    """Glyphe centré dans un carré `size`, mêmes proportions que la planche."""
    s = size / BOX_W * scale_boost
    cx, cy = BOX_X + BOX_W / 2, BOX_Y + BOX_H / 2
    return (f'<g transform="translate({size/2} {size/2}) scale({s:.5f}) translate({-cx:.3f} {-cy:.3f})">'
            f'<path d="{R_GLYPH}" fill="{r_fill}"/><path d="{BAR}" fill="{bar_fill}"/></g>')

def icon(variant: str, rounded: bool, size: int = 1024) -> str:
    rx = size * 0.2237 if rounded else 0  # coin type « squircle » iOS
    clip = f'<clipPath id="c"><rect width="{size}" height="{size}" rx="{rx}"/></clipPath>'
    if variant == "light":
        bg = f'<rect width="{size}" height="{size}" fill="{WHITE}"/>'
        glyph = glyph_group(size, "#000000", CERISE)
        defs = ""
    else:
        defs = (f'<radialGradient id="g" cx="0.5" cy="1.05" r="0.85">'
                f'<stop offset="0" stop-color="{CERISE}"/><stop offset="0.35" stop-color="{VELVET}"/>'
                f'<stop offset="0.75" stop-color="#3A0408"/><stop offset="1" stop-color="#14030A"/></radialGradient>')
        bg = f'<rect width="{size}" height="{size}" fill="#1A0206"/><rect width="{size}" height="{size}" fill="url(#g)"/>'
        glyph = glyph_group(size, "#F5EBEB", CERISE)
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">'
            f'<defs>{clip}{defs}</defs><g clip-path="url(#c)">{bg}{glyph}</g></svg>\n')

def tinted() -> str:
    """Variante « tinted » iOS 18 : glyphe en niveaux de gris sur fond noir."""
    size = 1024
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">'
            f'<rect width="{size}" height="{size}" fill="#000"/>{glyph_group(size, "#FFFFFF", "#BBBBBB")}</svg>\n')

def glyph_only(r_fill: str, size: int = 256, boost: float = 2.15) -> str:
    """Glyphe seul sur fond transparent (tray, favicon) — agrandi pour la lisibilité en 16 px."""
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">'
            f'{glyph_group(size, r_fill, CERISE, boost)}</svg>\n')

def wordmark(r_fill: str, rest_fill: str) -> str:
    x0, y0, x1, y1 = 536.0, 128.0, 777.0, 196.0
    fills = [r_fill] + [rest_fill] * 4
    paths = "".join(f'<path d="{d}" fill="{f}"/>' for d, f in zip(WORD, fills))
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x0} {y0} {x1-x0} {y1-y0}" '
            f'width="{(x1-x0)*2:.0f}" height="{(y1-y0)*2:.0f}">{paths}</svg>\n')

files = {
    "icon-light.svg": icon("light", rounded=False),
    "icon-dark.svg": icon("dark", rounded=False),
    "icon-tinted.svg": tinted(),
    "icon-light-rounded.svg": icon("light", rounded=True),
    "icon-dark-rounded.svg": icon("dark", rounded=True),
    "glyph-white.svg": glyph_only("#FFFFFF"),
    "glyph-black.svg": glyph_only("#000000"),
    "glyph-muted.svg": glyph_only("#8A8A93"),
    "logo-white.svg": wordmark(WHITE, WHITE),
    "logo-white-cerise.svg": wordmark(CERISE, WHITE),
    "logo-dark.svg": wordmark(DARK, DARK),
    "logo-dark-cerise.svg": wordmark(CERISE, DARK),
}
for name, svg in files.items():
    (OUT / name).write_text(svg, encoding="utf8")
    print("écrit", OUT / name)
