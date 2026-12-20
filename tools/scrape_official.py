#!/usr/bin/env python3
"""Scrape card data from the official English card list (en.cf-vanguard.com)
into a JSON file that tools/import_cards.py understands.

NOTE: written without access to the site from the development sandbox, so the
HTML selectors are best-effort. If the site layout differs, adjust
`parse_detail()` (it also falls back to reading "Grade 3", "Power 13000"...
lines from the page text). Please scrape politely (there is a delay between
requests) and only for personal use.

Requirements:  pip install requests beautifulsoup4

Usage examples:
  # every card linked from a card-list search page (follows ?page=N)
  python3 tools/scrape_official.py --search "https://en.cf-vanguard.com/cardlist/cardsearch/?expansion=XXX" -o set.json
  # specific card numbers
  python3 tools/scrape_official.py --cardno D-SS01/001EN D-SS01/002EN -o mydeck.json
  # card numbers listed in a text file (one per line, "4 D-BT01/001EN" also works)
  python3 tools/scrape_official.py --list mydeck.txt -o mydeck.json
"""
import argparse, json, re, sys, time
from urllib.parse import urljoin, quote

try:
    import requests
    from bs4 import BeautifulSoup
except ImportError:
    sys.exit("Please run: pip install requests beautifulsoup4")

BASE = "https://en.cf-vanguard.com"
DETAIL = BASE + "/cardlist/?cardno={}"
HEADERS = {"User-Agent": "Mozilla/5.0 (personal deck import tool)"}

def get(url):
    r = requests.get(url, headers=HEADERS, timeout=30)
    r.raise_for_status()
    return r.text

def search_cardnos(url, max_pages=60, delay=1.0):
    found, page = [], 1
    while page <= max_pages:
        sep = "&" if "?" in url else "?"
        html = get(url + ("%spage=%d" % (sep, page) if page > 1 else ""))
        new = []
        for m in re.finditer(r"cardno=([A-Za-z0-9\-/%]+)", html):
            no = requests.utils.unquote(m.group(1))
            if no not in found and no not in new:
                new.append(no)
        if not new:
            break
        found += new
        page += 1
        time.sleep(delay)
    return found

def text_of(soup, *classes):
    for c in classes:
        el = soup.select_one("." + c)
        if el:
            t = el.get_text("\n", strip=True)
            if t:
                return t
    return ""

def parse_detail(html, cardno):
    soup = BeautifulSoup(html, "html.parser")
    root = soup.select_one(".cardlist_detail") or soup.select_one(".cardlist-detail") or soup
    data = root.select_one(".data") or root
    card = {"cardno": cardno}
    card["name"] = text_of(data, "name", "card-name", "cardname").split("\n")[0]
    for key in ("grade", "power", "critical", "shield", "skill", "gift", "trigger", "nation", "race", "type", "clan"):
        card[key] = text_of(data, key)
    card["text"] = text_of(data, "effect", "text", "card-text")
    img = root.select_one(".image img") or root.select_one("img[src*='cardlist']")
    if img and img.get("src"):
        card["image"] = urljoin(BASE, img["src"])
    # fallback: read "Label value" lines from the page text
    full = data.get_text("\n", strip=True)
    for key, pat in (("grade", r"Grade\s*(\d+)"), ("power", r"Power\s*([\d,]+)"), ("critical", r"Critical\s*(\d+)"),
                     ("shield", r"Shield\s*([\d,]+|-)")):
        if not card.get(key):
            m = re.search(pat, full)
            if m:
                card[key] = m.group(1)
    if not card.get("trigger"):
        m = re.search(r"(Critical|Draw|Heal|Front|Over|Stand)\s*Trigger", full, re.I)
        if m:
            card["trigger"] = m.group(1)
    for k in list(card):
        if card[k] == "":
            del card[k]
    return card

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--search", nargs="*", default=[], help="card-list search URLs")
    ap.add_argument("--cardno", nargs="*", default=[], help="card numbers")
    ap.add_argument("--list", help="text file with card numbers")
    ap.add_argument("-o", "--out", default="scraped.json")
    ap.add_argument("--delay", type=float, default=1.0)
    args = ap.parse_args()
    nos = list(args.cardno)
    if args.list:
        for line in open(args.list, encoding="utf-8"):
            m = re.search(r"([A-Za-z0-9]+-[A-Za-z0-9]+/[A-Za-z0-9]+)", line)
            if m and m.group(1) not in nos:
                nos.append(m.group(1))
    for url in args.search:
        for no in search_cardnos(url, delay=args.delay):
            if no not in nos:
                nos.append(no)
    cards = []
    for i, no in enumerate(nos):
        try:
            cards.append(parse_detail(get(DETAIL.format(quote(no, safe="/"))), no))
            print("[%d/%d] %s %s" % (i + 1, len(nos), no, cards[-1].get("name", "?")))
        except Exception as e:  # keep going on single failures
            print("[%d/%d] %s FAILED: %s" % (i + 1, len(nos), no, e))
        time.sleep(args.delay)
    with open(args.out, "w", encoding="utf-8") as fh:
        json.dump(cards, fh, indent=1, ensure_ascii=False)
    print("saved %d cards to %s - next: python3 tools/import_cards.py %s" % (len(cards), args.out, args.out))

if __name__ == "__main__":
    main()
