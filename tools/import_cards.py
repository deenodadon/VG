#!/usr/bin/env python3
"""Import scraped card data (JSON or CSV) into src/cards/imported.lua.

Each card needs at least a card number and a name. Recognised fields
(case-insensitive, extra fields are ignored):
  cardno | id | number      card number, e.g. "D-BT01/001EN" (used in deck lists)
  name                      card name
  grade                     3 or "Grade 3"
  power, shield, critical   numbers ("-" or empty = none)
  trigger                   Critical / Draw / Heal / Front / Over / Stand (may include "+10000")
  skill                     Boost / Intercept / Twin Drive!! / Triple Drive!!!
  type                      Normal Unit, Trigger Unit, G Unit, Normal Order, Blitz Order, Set Order...
  nation, clan, race
  gift                      "Imaginary Gift: Force" etc. (also detected from text)
  text | effect             card text
  image | image_url | img   picture URL (https://..., or file:///C:/... for local PNG/JPEG)

Images: --image-base URL --image-ext .png sets every card's image to
URL + cardno-with-slashes-replaced + ext (for a folder of your own scans).

Usage:
  python3 tools/import_cards.py scraped.json [more.csv ...] [--image-base https://.../] [--trigger-power 10000]
"""
import argparse, csv, json, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "src", "cards", "imported.lua")

ALIASES = {
    "cardno": ["cardno", "card_no", "card number", "id", "number", "no", "code"],
    "name": ["name", "card name", "cardname"],
    "grade": ["grade"], "power": ["power"], "shield": ["shield"], "critical": ["critical", "crit"],
    "trigger": ["trigger", "trigger icon"], "skill": ["skill", "skill icon", "icon"],
    "type": ["type", "card type"], "nation": ["nation"], "clan": ["clan"], "race": ["race"],
    "gift": ["gift", "imaginary gift"], "text": ["text", "effect", "ability", "card text"],
    "image": ["image", "image_url", "img", "imageurl", "picture", "url_image"],
}

def norm(rec):
    low = {str(k).strip().lower(): v for k, v in rec.items()}
    out = {}
    for key, names in ALIASES.items():
        for n in names:
            if n in low and low[n] not in (None, ""):
                out[key] = low[n]
                break
    return out

def num(v):
    if v is None:
        return None
    m = re.search(r"-?\d[\d,]*", str(v))
    return int(m.group(0).replace(",", "")) if m else None

def lua_str(s):
    return '"' + str(s).replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\r", "") + '"'

TRIGGERS = {"crit": "crit", "critical": "crit", "draw": "draw", "heal": "heal", "front": "front", "over": "over", "stand": "stand"}

def convert(r, args):
    cardno = str(r.get("cardno", "")).strip()
    name = str(r.get("name", "")).strip()
    if not cardno or not name:
        return None
    text = str(r.get("text", "") or "").strip()
    typ = str(r.get("type", "") or "").lower()
    d = {"id": cardno, "name": name}
    g = num(r.get("grade"))
    d["grade"] = g if g is not None else 0
    if "order" in typ:
        d["type"] = "order"
        d["subtype"] = "blitz" if "blitz" in typ else ("set" if "set" in typ else "normal")
    elif "g unit" in typ or "g guardian" in typ or typ.strip() == "g":
        d["type"] = "g"
        if "guardian" in typ or "G Guardian" in text:
            d["gguardian"] = True
    for k in ("power", "shield", "critical"):
        v = num(r.get(k))
        if v is not None:
            d[k] = v
    trig = str(r.get("trigger", "") or "").lower()
    for k, v in TRIGGERS.items():
        if k in trig:
            d["trigger"] = v
            tp = num(trig)
            d["triggerPower"] = 100000000 if v == "over" else (tp or args.trigger_power)
            break
    sk = str(r.get("skill", "") or "").lower()
    if "triple" in sk: d["skill"] = "triple"
    elif "twin" in sk: d["skill"] = "twin"
    elif "intercept" in sk: d["skill"] = "intercept"
    elif "boost" in sk: d["skill"] = "boost"
    gift = (str(r.get("gift", "") or "") + " " + text).lower()
    for gname in ("force", "accel", "protect"):
        if "imaginarygift:" + gname in gift.replace(" ", ""):
            d["gift"] = gname
            break
    if "persona ride" in text.lower() or "persona" in str(r.get("skill", "")).lower():
        d["persona"] = True
    if re.search(r"\bsentinel\b", text, re.I):
        d["sentinel"] = True
    for k in ("nation", "clan", "race"):
        if r.get(k):
            d[k] = str(r[k]).strip()
    if text:
        d["text"] = text
    img = r.get("image")
    if args.image_base:
        img = args.image_base + re.sub(r"[/\\ ]", "-", cardno) + args.image_ext
    if img:
        d["image"] = str(img).strip()
    # pattern-based auto scripts (common, unambiguous effects only)
    auto, t = [], text.lower()
    if d.get("sentinel") and "cannot be hit" in t:
        auto.append("perfectGuard")
    if "rode upon" in t and re.search(r"going second|went second", t) and "draw" in t:
        auto.append("starterDraw")
    if "rode upon" in t and re.search(r"call this (card|unit) to", t):
        auto.append("rideCall")
    if "forerunner" in t:
        auto.append("forerunner")
    if auto:
        d["auto"] = auto
    # anything left that the auto scripts do not cover is flagged for the Manual panel
    tags = len(re.findall(r"\[(auto|act|cont)\]|【(自|起|永)】", t)) - len(re.findall(r"\[cont\][^\n]{0,6}sentinel", t))
    covered = len(auto) > 0 and tags <= len(auto)
    if text and not d.get("trigger") and not covered and not (d.get("trigger") and len(text) < 40):
        d["unscripted"] = True
    return d

def to_lua(d):
    parts = []
    for k in ("id", "name", "grade", "power", "shield", "critical", "type", "subtype", "trigger", "triggerPower",
              "skill", "gift", "persona", "sentinel", "gguardian", "nation", "clan", "race", "image", "unscripted", "text"):
        if k in d:
            v = d[k]
            if isinstance(v, bool): parts.append("%s = %s" % (k, "true" if v else "false"))
            elif isinstance(v, int): parts.append("%s = %d" % (k, v))
            else: parts.append("%s = %s" % (k, lua_str(v)))
    if "auto" in d:
        parts.append("auto = { %s }" % ", ".join(lua_str(a) for a in d["auto"]))
    return "  F({ " + ", ".join(parts) + " }),"

def load(path):
    if path.lower().endswith(".csv"):
        with open(path, newline="", encoding="utf-8-sig") as fh:
            return list(csv.DictReader(fh))
    with open(path, encoding="utf-8") as fh:
        data = json.load(fh)
    if isinstance(data, dict):
        data = data.get("cards") or list(data.values())
    return data

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--image-base", default=None)
    ap.add_argument("--image-ext", default=".png")
    ap.add_argument("--trigger-power", type=int, default=10000)
    ap.add_argument("--out", default=OUT)
    args = ap.parse_args()
    cards, seen = [], set()
    for f in args.files:
        for rec in load(f):
            d = convert(norm(rec), args)
            if d and d["id"] not in seen:
                seen.add(d["id"])
                cards.append(d)
    lines = ["-- GENERATED by tools/import_cards.py - do not edit by hand.",
             "-- Put effect scripts for these cards in cards/scripts.lua instead.",
             "local L = require(\"cards.lib\")", "local F = L.finish", "return {"]
    lines += [to_lua(d) for d in cards]
    lines.append("}")
    with open(args.out, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    un = sum(1 for d in cards if d.get("unscripted"))
    au = sum(1 for d in cards if d.get("auto"))
    print("imported %d cards -> %s" % (len(cards), args.out))
    print("Effects are read from the card text when the table loads. To see which ones are fully automatic, run:")
    print("  lua5.2 tools/check_cards.lua")

if __name__ == "__main__":
    main()
