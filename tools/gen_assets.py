#!/usr/bin/env python3
"""Generate placeholder card faces and a card back for every card in the
database (assets/cards/<id>.png). Real card images can replace these by
setting `image = "https://..."` on a card definition."""
import json, os, subprocess, sys, textwrap
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets", "cards")
W, H = 500, 700
FONT_DIR = "/usr/share/fonts/truetype/dejavu/"

def font(size, bold=False):
    name = "DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf"
    try:
        return ImageFont.truetype(os.path.join(FONT_DIR, name), size)
    except OSError:
        return ImageFont.load_default()

PALETTE = {  # frame colours per nation/clan
    "Flame Empire": (190, 50, 30), "Radiant Sanctuary": (215, 170, 40),
    "Stormfang": (40, 110, 190), "Moonlit Troupe": (130, 60, 160),
}
TRIG = {"crit": ("CRITICAL", (230, 200, 0)), "draw": ("DRAW", (40, 160, 230)),
        "heal": ("HEAL", (60, 190, 90)), "front": ("FRONT", (220, 120, 40)),
        "stand": ("STAND", (200, 60, 200)), "over": ("OVER", (240, 240, 240))}

def wrap_lines(draw, text, fnt, width):
    lines = []
    for para in text.split("\n"):
        words, cur = para.split(" "), ""
        for w in words:
            t = (cur + " " + w).strip()
            if draw.textlength(t, font=fnt) <= width:
                cur = t
            else:
                if cur:
                    lines.append(cur)
                cur = w
        lines.append(cur)
    return lines

def face(card):
    base = PALETTE.get(card.get("nation") or card.get("clan"), (90, 90, 100))
    if card.get("type") == "g":
        base = (200, 200, 210)
    img = Image.new("RGB", (W, H), (20, 20, 28))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([6, 6, W - 7, H - 7], 24, fill=base)
    d.rounded_rectangle([22, 70, W - 23, 400], 12, fill=tuple(int(c * 0.45) for c in base))
    # grade badge
    g = card.get("grade", 0)
    d.ellipse([16, 12, 82, 78], fill=(15, 15, 20), outline=(255, 255, 255), width=3)
    gtxt = str(g) if card.get("type") != "order" else "O"
    d.text((49, 45), gtxt, font=font(40, True), fill="white", anchor="mm")
    # name
    nf = font(30 if len(card["name"]) < 22 else 23, True)
    d.text((96, 30), card["name"], font=nf, fill="white", anchor="lm")
    # big art placeholder: type + skill
    kind = {"g": "G UNIT", "order": "ORDER", "crest": "CREST"}.get(card.get("type"), "UNIT")
    if card.get("gguardian"):
        kind = "G GUARDIAN"
    if card.get("sentinel"):
        kind += "  -  SENTINEL"
    d.text((W // 2, 120), kind, font=font(26, True), fill=(255, 255, 255), anchor="mm")
    sk = {"boost": "BOOST", "intercept": "INTERCEPT", "twin": "TWIN DRIVE!!", "triple": "TRIPLE DRIVE!!!"}.get(card.get("skill"))
    if sk:
        d.text((W // 2, 160), sk, font=font(22), fill=(230, 230, 230), anchor="mm")
    if card.get("gift"):
        d.text((W // 2, 195), "IMAGINARY GIFT: " + card["gift"].upper(), font=font(20, True), fill=(255, 240, 160), anchor="mm")
    if card.get("persona"):
        d.text((W // 2, 225), "PERSONA RIDE", font=font(20, True), fill=(255, 200, 200), anchor="mm")
    if card.get("trigger"):
        name, col = TRIG[card["trigger"]]
        d.rounded_rectangle([W - 150, 245, W - 35, 300], 10, fill=col)
        d.text((W - 92, 272), name, font=font(20, True), fill="black", anchor="mm")
        tp = card.get("triggerPower") or 10000
        d.text((W - 92, 320), "+%d" % tp if tp < 1000000 else "+100M", font=font(18, True), fill="white", anchor="mm")
    sub = card.get("nation") or card.get("clan") or ""
    d.text((W // 2, 380), sub, font=font(20), fill=(220, 220, 220), anchor="mm")
    # stats
    y = 415
    if card.get("type") in (None, "unit", "g") and card.get("power") is not None:
        d.text((30, y), "POWER %d" % card["power"], font=font(26, True), fill="white")
        if card.get("shield") is not None:
            d.text((W - 30, y), "SHIELD %d" % card["shield"], font=font(22, True), fill="white", anchor="ra")
        if card.get("critical", 1) != 1:
            d.text((W // 2, y + 34), "CRITICAL %d" % card["critical"], font=font(20), fill="white", anchor="ma")
        y += 40
    # text box
    d.rounded_rectangle([18, y + 10, W - 19, H - 50], 10, fill=(245, 245, 240))
    txt = card.get("text") or ""
    size = 19
    while size > 11:
        f = font(size)
        lines = wrap_lines(d, txt, f, W - 60)
        if len(lines) * (size + 4) <= (H - 60) - (y + 20):
            break
        size -= 1
    ty = y + 18
    for ln in lines:
        d.text((30, ty), ln, font=f, fill=(20, 20, 20))
        ty += size + 4
    d.text((W // 2, H - 28), card["id"] + "  -  Vanguard TTS demo card", font=font(15), fill=(240, 240, 240), anchor="mm")
    return img

def back():
    img = Image.new("RGB", (W, H), (25, 30, 70))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([6, 6, W - 7, H - 7], 24, outline=(220, 190, 80), width=8, fill=(30, 40, 110))
    for r in range(200, 40, -30):
        d.ellipse([W // 2 - r, H // 2 - r, W // 2 + r, H // 2 + r], outline=(90, 120, 220), width=3)
    d.text((W // 2, H // 2), "VANGUARD", font=font(54, True), fill=(240, 210, 90), anchor="mm")
    d.text((W // 2, H // 2 + 60), "Automated TTS", font=font(26), fill=(220, 220, 240), anchor="mm")
    return img


# ---------------------------------------------------------------- mat
# Must match CIRCLE_POS / ZONE_POS / MAT_W x MAT_H in src/tts/global.lua.
MAT_W, MAT_H, PPU = 40, 26, 60
CIRCLES = {"VC": (0, -6.0), "FL": (-4.5, -6.0), "FR": (4.5, -6.0), "BL": (-4.5, -10.2), "BC": (0, -10.2), "BR": (4.5, -10.2)}
ACCEL = {"A1": (-9, -6.0), "A2": (9, -6.0)}

def mat():
    img = Image.new("RGB", (MAT_W * PPU, MAT_H * PPU), (14, 18, 34))
    d = ImageDraw.Draw(img, "RGBA")
    def P(x, z):
        return ((x + MAT_W / 2) * PPU, (MAT_H / 2 - z) * PPU)
    def text(x, z, t, size, col, flip):
        f = font(size, True)
        tw, th = d.textlength(t, font=f), size
        layer = Image.new("RGBA", (int(tw) + 8, th + 12), (0, 0, 0, 0))
        ImageDraw.Draw(layer).text((4, 2), t, font=f, fill=col)
        if flip:
            layer = layer.rotate(180)
        cx, cy = P(x, z)
        img.paste(layer, (int(cx - layer.width / 2), int(cy - layer.height / 2)), layer)
    def circle(x, z, r, col, width=6, fill=None):
        cx, cy = P(x, z)
        d.ellipse([cx - r * PPU, cy - r * PPU, cx + r * PPU, cy + r * PPU], outline=col, width=width, fill=fill)
    def rect(x, z, w, h, col, fill=(255, 255, 255, 14)):
        x0, y0 = P(x - w / 2, z + h / 2)
        x1, y1 = P(x + w / 2, z - h / 2)
        d.rounded_rectangle([x0, y0, x1, y1], 18, outline=col, width=5, fill=fill)
    # halves
    d.rectangle([0, MAT_H * PPU / 2, MAT_W * PPU, MAT_H * PPU], fill=(16, 26, 52))
    d.rectangle([0, 0, MAT_W * PPU, MAT_H * PPU / 2], fill=(46, 18, 26))
    d.line([0, MAT_H * PPU / 2, MAT_W * PPU, MAT_H * PPU / 2], fill=(220, 190, 90), width=4)
    for pl in (1, 2):
        s = 1 if pl == 1 else -1
        flip = pl == 2
        acc = (110, 170, 255, 255) if pl == 1 else (255, 120, 120, 255)
        soft = acc[:3] + (120,)
        for name, (x, z) in CIRCLES.items():
            col = (240, 200, 70, 255) if name == "VC" else acc
            circle(s * x, s * z, 1.9, col, 7, fill=(255, 255, 255, 18))
            text(s * x, s * z, "VANGUARD" if name == "VC" else "REAR-GUARD", 26, col, flip)
        for name, (x, z) in ACCEL.items():
            circle(s * x, s * z, 1.9, soft, 3)
            text(s * x, s * z, "(accel)", 20, soft, flip)
        rect(0, s * -2.0, 12, 3.4, (170, 230, 255, 200))
        text(0, s * -2.0, "GUARDIAN CIRCLE", 30, (170, 230, 255, 220), flip)
        zones = [("DECK", 13.5, -10.2, 2.6, 3.6), ("DROP", 13.5, -6.0, 2.6, 3.6), ("SOUL", 9, -10.2, 2.6, 3.6),
                 ("ORDER", 13.5, -2.0, 2.6, 3.6), ("TRIGGER", -9, -2.0, 2.6, 3.6),
                 ("DAMAGE", -13.5, -7.0, 3.8, 9.6), ("RIDE DECK", 17.5, -6.8, 2.7, 9.2), ("G ZONE", -17.5, -6.6, 2.7, 10.4)]
        for t, x, z, w, h in zones:
            col = (255, 110, 110, 230) if t == "DAMAGE" else acc
            rect(s * x, s * z, w, h, col)
            text(s * x, s * (z + h / 2 - 0.45), t, 24, col, flip)
        text(0, s * -12.5, "PLAYER %d" % pl, 30, acc, flip)
    return img

def main():
    os.makedirs(OUT, exist_ok=True)
    data = subprocess.check_output(["lua5.2", "tools/export_cards.lua"], cwd=ROOT)
    cards = json.loads(data)
    for c in cards:
        if c.get("type") == "crest":
            continue
        face(c).save(os.path.join(OUT, c["id"] + ".png"), optimize=True)
    back().save(os.path.join(OUT, "back.png"), optimize=True)
    mat().save(os.path.join(OUT, "mat.png"), optimize=True)
    print("generated %d card faces in %s" % (len(cards), OUT))

if __name__ == "__main__":
    main()
