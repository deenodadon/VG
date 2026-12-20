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
# One player's mat in the standard layout (875 x 495 "layout pixels", guardian
# circle at the top). Must match PX in src/tts/global.lua. Rendered at 2x.
K = 2
PX = {"VC": (437, 192), "FL": (270, 192), "FR": (604, 192), "BL": (270, 385), "BC": (437, 385), "BR": (604, 385)}

def mat():
    W, H = 875 * K, 495 * K
    img = Image.new("RGB", (W, H), (12, 14, 24))
    d = ImageDraw.Draw(img, "RGBA")
    d.rounded_rectangle([4, 4, W - 5, H - 5], 30, outline=(90, 110, 160), width=6)
    def text(x, y, t, size, col):
        d.text((x * K, y * K), t, font=font(size * K // 2, True), fill=col, anchor="mm")
    def circle(x, y, r, col, w=5):
        d.ellipse([(x - r) * K, (y - r) * K, (x + r) * K, (y + r) * K], outline=col, width=w * K // 2 + 2, fill=(255, 255, 255, 14))
    def rect(cx, cy, w, h, col):
        d.rounded_rectangle([(cx - w / 2) * K, (cy - h / 2) * K, (cx + w / 2) * K, (cy + h / 2) * K], 10 * K,
                            outline=col, width=3 * K, fill=(255, 255, 255, 18))
    # guardian circle (half on the mat, like the official layout)
    circle(437, 35, 60, (80, 200, 120))
    text(437, 40, "GUARDIAN", 22, (120, 230, 150))
    for n, (x, y) in PX.items():
        circle(x, y, 66, (240, 200, 70) if n == "VC" else (210, 180, 70))
        text(x, y, "VANGUARD" if n == "VC" else "REAR-GUARD", 26 if n == "VC" else 22,
             (255, 215, 90) if n == "VC" else (220, 195, 110))
    rect(120, 141, 130, 128, (170, 170, 190)); text(120, 141, "ORDER ZONE", 20, (210, 210, 225))
    rect(120, 349, 130, 232, (220, 110, 110)); text(120, 250, "DAMAGE ZONE", 20, (240, 150, 150))
    for k in range(1, 6):
        y = 318 + (k - 1) * 29.4
        d.line([(58 * K), y * K, 182 * K, y * K], fill=(220, 110, 110, 120), width=2 * K)
    rect(755, 202, 92, 132, (120, 160, 240)); text(755, 202, "DECK", 22, (160, 190, 255))
    rect(755, 367, 92, 132, (170, 170, 190)); text(755, 367, "DROP", 22, (210, 210, 225))
    rect(849, 203, 50, 132, (170, 170, 190)); text(849, 203, "RIDE", 16, (210, 210, 225))
    text(755, 40, "TRIGGER CHECK", 18, (230, 230, 120))
    text(120, 30, "CREST ZONE", 16, (160, 160, 180))
    text(437, 470, "CARDFIGHT!! VANGUARD  -  AUTOMATED TABLE", 18, (120, 140, 190))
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
    mat().save(os.path.join(OUT, "mat_player.png"), optimize=True)
    print("generated %d card faces in %s" % (len(cards), OUT))

if __name__ == "__main__":
    main()
