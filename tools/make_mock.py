"""Draws the made-up cover art and writes assets/mock/library.json.

Every artist, album, song and lyric here is invented. Run: python tools/make_mock.py
"""
import json, math, random
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageOps

root = Path(__file__).resolve().parent.parent / "assets"
S = 1024  # drawn at twice the saved size


def grad(size, a, b, angle=0):
    g = Image.linear_gradient("L").resize((int(size[0] * 1.5), int(size[1] * 1.5)), Image.BICUBIC).rotate(angle, Image.BICUBIC)
    x, y = (g.width - size[0]) // 2, (g.height - size[1]) // 2
    return ImageOps.colorize(g.crop((x, y, x + size[0], y + size[1])), a, b)


def sun(d, im, p, r):
    cx, cy, rad = S * r.uniform(.35, .65), S * r.uniform(.38, .5), S * r.uniform(.2, .28)
    d.ellipse((cx - rad, cy - rad, cx + rad, cy + rad), fill=p[2])
    for i in range(7):
        y = S * (.56 + i * .066)
        d.rectangle((0, y, S, y + S * (.012 + i * .007)), fill=p[3])


def rings(d, im, p, r):
    cx, cy = S * r.uniform(.2, .8), S * r.uniform(.2, .8)
    for i in range(11, 0, -1):
        rad = i * S * .085
        d.ellipse((cx - rad, cy - rad, cx + rad, cy + rad), fill=p[1 + i % 3])


def hills(d, im, p, r):
    rad = S * .11
    cx = S * r.uniform(.25, .75)
    d.ellipse((cx - rad, S * .17, cx + rad, S * .17 + 2 * rad), fill=p[2])
    for k in range(4):
        base, amp, ph = S * (.48 + k * .13), S * (.1 - k * .014), r.uniform(0, 7)
        pts = [(x, base + amp * math.sin(x / S * (4 + k) + ph) + amp * .4 * math.sin(x / S * 11 + ph * 2)) for x in range(0, S + 16, 16)]
        c = tuple(int(a + (b - a) * k / 3) for a, b in zip(p[1], p[3]))
        d.polygon(pts + [(S, S), (0, S)], fill=c)


def petals(d, im, p, r):
    for _ in range(r.randint(3, 5)):
        cx, cy, rad, off = S * r.uniform(.1, .9), S * r.uniform(.1, .9), S * r.uniform(.13, .24), r.uniform(0, 6)
        col = r.choice(p[1:4])
        for i in range(5):
            a = off + i * math.tau / 5
            x, y, q = cx + math.cos(a) * rad * .62, cy + math.sin(a) * rad * .62, rad * .5
            d.ellipse((x - q, y - q, x + q, y + q), fill=col)
        d.ellipse((cx - rad * .2, cy - rad * .2, cx + rad * .2, cy + rad * .2), fill=p[0])


def bars(d, im, p, r):
    x = 0
    while x < S:
        w = S * r.choice([.04, .06, .09, .13])
        h = S * r.uniform(.2, .95)
        d.rectangle((x, S - h, x + w - 6, S), fill=r.choice(p[1:4]))
        x += w


def tiles(d, im, p, r):
    n = r.choice([4, 5, 6]); q = S / n
    for i in range(n):
        for j in range(n):
            c, k, x, y = r.choice(p[:4]), r.randrange(4), i * q, j * q
            d.pieslice((x - (k % 2) * q, y - (k // 2) * q, x - (k % 2) * q + 2 * q, y - (k // 2) * q + 2 * q),
                       [0, 90, 270, 180][0] + {0: 180, 1: 270, 2: 90, 3: 0}[k], {0: 270, 1: 360, 2: 180, 3: 90}[k], fill=c)


def haze(d, im, p, r):
    for _ in range(7):
        rad = S * r.uniform(.2, .45); x, y = S * r.random(), S * r.random()
        d.ellipse((x - rad, y - rad, x + rad, y + rad), fill=r.choice(p[:4]))
    im.paste(im.filter(ImageFilter.GaussianBlur(S * .09)))


def lines(d, im, p, r):
    for k in range(24):
        y0, ph = S * (k / 22), r.uniform(0, .6)
        pts = [(x, y0 + S * .05 * math.sin(x / S * 6 + k * .33 + ph) ) for x in range(0, S + 16, 16)]
        d.line(pts, fill=p[1 + k % 3], width=14, joint="curve")


h = lambda s: tuple(int(s[i:i + 2], 16) for i in (0, 2, 4))
PALETTES = [[h(c) for c in row.split()] for row in """
3b1c32 e0607e f6c5d0 6a1e55
10243e 2f6690 f4d35e 0b132b
1d3b2a 5fa777 f1e3b5 12271c
2b1b47 7b4fc9 f09ae0 150c28
40120f d8452e ffb45c 1f0806
0d3b40 1fa2a6 f7efe0 06201f
2a2a2e 8a8f98 f2f2ef 121214
472a10 d98e32 fbe3b0 221204
1a1f5c 4e6bff c9d6ff 0b0e30
4a1630 ff6b8b ffd9a0 240816""".strip().splitlines()]
STYLES = [petals, sun, hills, rings, haze, lines, bars, tiles]


def cover(name, seed, pal, style, size=512):
    r = random.Random(seed); p = PALETTES[pal]
    im = grad((S, S), p[0], p[1], r.uniform(-40, 40)); style(ImageDraw.Draw(im), im, p, r)
    im.resize((size, size), Image.LANCZOS).save(root / f"art/{name}.jpg", quality=86)


def banner(name, seed, pal):
    r = random.Random(seed); p = PALETTES[pal]; W, H = 2880, 900
    im = grad((W, H), p[0], p[1], 30); d = ImageDraw.Draw(im)
    for k in range(5):
        pts = [(x, H * (.35 + k * .13) + 90 * math.sin(x / 420 + k * 1.7 + seed)) for x in range(0, W + 24, 24)]
        d.polygon(pts + [(W, H), (0, H)], fill=tuple(int(a + (b - a) * k / 4) for a, b in zip(p[1], p[3])))
    d.ellipse((W * .68, H * .08, W * .68 + 330, H * .08 + 330), fill=p[2])
    im.resize((W // 2, H // 2), Image.LANCZOS).save(root / f"art/{name}.jpg", quality=86)


(root / "art").mkdir(exist_ok=True)

# id, name, listeners, palette, description
ARTISTS = [
    ("hana", "Hana Mizuki", "1.2M monthly audience", 0, "Hana Mizuki writes small, bright songs about trains, weather and the people who almost stay."),
    ("glass", "Glass Harbour", "684K monthly audience", 1, "A four-piece from a town with one pier and three rehearsal rooms."),
    ("fern", "Fern & Hollow", "412K monthly audience", 2, "Acoustic duo. Two guitars, one microphone, plenty of birds."),
    ("neon", "Neon Orchard", "2.4M monthly audience", 3, "Synth-pop for the last train home."),
    ("rosso", "Rosso Vale", "930K monthly audience", 4, "Desert guitars and a very patient drummer."),
    ("tide", "Tidewater Club", "517K monthly audience", 5, "House music with the windows open."),
    ("quiet", "The Quiet Hours", "288K monthly audience", 6, "Piano, tape hiss and a room at the end of the corridor."),
    ("amber", "Amber Kessler", "1.8M monthly audience", 7, "Soul singer, bandleader, collector of broken organs."),
    ("orbit", "Low Orbit", "746K monthly audience", 8, "Instrumental music for long distances."),
    ("sorbet", "Sorbet", "365K monthly audience", 9, "Bedroom pop, made in an actual kitchen."),
]
# id, title, artist, year, style, songs
ALBUMS = [
    ("a1", "Petal Weather", "hana", "2026", 0, "Petal Weather|Platform Nine|Umbrella Season|Paper Lanterns|Soft Forecast|Last Stop, Kitahama|Window Seat|Slow Bloom|Letters in April"),
    ("a2", "Pier Lights", "glass", "2025", 1, "Pier Lights|Saltwater Radio|Harbour Town|Undertow|Forty Fathoms|The Ferryman's Daughter|Low Tide|Signal Flags"),
    ("a3", "Moss and Timber", "fern", "2024", 2, "Moss and Timber|Kindling|Fox on the Road|Old Growth|Creek Song|Lantern Hill|Nightjar|First Frost"),
    ("a4", "Afterglow Arcade", "neon", "2026", 3, "Afterglow Arcade|Midnight Vending|Cassette Heart|Laser Garden|Hologram Summer|Pixel Rain|Last Train Neon|Credits Roll|Insert Coin"),
    ("a5", "Dry Season", "rosso", "2023", 1, "Dry Season|Copper Sky|Long Way to Alma|Dust Devils|Rattlesnake Waltz|Ghost Motel|Red Clay|Sundown Service"),
    ("a6", "Open Windows", "tide", "2025", 5, "Open Windows|Balcony|Blue Parasol|Sea Level|Warm Current|Night Swim|Terrace Dub|Salt on the Glass"),
    ("a7", "Room 12", "quiet", "2022", 4, "Room 12|Dust in the Light|Radiator|Half Past Three|Snow Against the Window|Letter Unsent|The Lift Is Out|Goodnight, Corridor"),
    ("a8", "Golden Hour Revue", "amber", "2024", 3, "Golden Hour Revue|Honey on the Radio|Second Helping|Brass Tacks|Velvet Rope|Sunday Best|Don't Wait Up|Encore, Please"),
    ("a9", "Apogee", "orbit", "2025", 7, "Apogee|Solar Wind|Station Keeping|Dark Side Picnic|Re-entry|Telemetry|Quiet Sun|Splashdown"),
    ("a10", "Two Scoops", "sorbet", "2026", 6, "Two Scoops|Freezer Burn|Lemon Days|Sticky Fingers|Corner Shop|Brain Freeze|Waffle Cone|Melt"),
    ("a11", "Winter Timetable", "hana", "2024", 3, "Winter Timetable|Kotatsu|Breath on Glass|Seven Below|Snow Line|Thaw"),
    ("a12", "Night Market", "neon", "2023", 7, "Night Market|Steam and Signs|Lucky Cat|Rooftop Antenna|Plastic Moon|Closing Time"),
]
artists, albums, tracks = [], [], []
pal = {a[0]: a[3] for a in ARTISTS}
for i, (aid, name, aud, p, desc) in enumerate(ARTISTS):
    cover(f"artist-{aid}", 500 + i, p, STYLES[(i * 3 + 4) % 8], 320)
    artists.append({"id": aid, "name": name, "subtitle": aud, "description": desc, "art": f"artist-{aid}", "banner": f"banner-{aid}"})
    banner(f"banner-{aid}", 900 + i, p)
for i, (bid, title, artist, year, style, songs) in enumerate(ALBUMS):
    cover(bid, 100 + i, (pal[artist] + (5 if bid in ("a11", "a12") else 0)) % 10, STYLES[style])
    r = random.Random(bid); ids = []
    for j, t in enumerate(songs.split("|")):
        tid = f"{bid}-{j + 1}"; ids.append(tid)
        who = [artist] + (["sorbet"] if tid in ("a4-3", "a1-5") else ["hana"] if tid == "a6-3" else [])
        tracks.append({"id": tid, "title": t, "artists": who, "album": bid, "art": bid,
                       "seconds": r.randint(148, 312), "plays": int(9_000_000 / (j * .7 + 1) * r.uniform(.5, 1.4))})
    albums.append({"id": bid, "title": title, "artist": artist, "year": year, "art": bid, "tracks": ids})
tracks[0]["seconds"] = 214
every = [t["id"] for t in tracks]


def pick(seed, n, *only):
    pool = [t["id"] for t in tracks if not only or t["artists"][0] in only]
    random.Random(seed).shuffle(pool); return pool[:n]


# id, title, author, palette, style, description, tracks
PLAYLISTS = [
    ("p1", "Liked Music", "Auto playlist", 9, 4, "Music you like in any YouTube app will be shown here.", pick(1, 64)),
    ("p2", "Morning platform", "Mio", 0, 2, "For the 7:42, standing.", pick(2, 18, "hana", "fern", "sorbet")),
    ("p3", "Rain on the skylight", "Mio", 6, 5, "Grey days, warm drinks.", pick(3, 24, "quiet", "fern", "orbit")),
    ("p4", "Last train neon", "Mio", 3, 6, "Everything after 23:00.", pick(4, 22, "neon", "tide", "orbit")),
    ("p5", "Kitchen disco", "Mio", 7, 7, "Dishes get done. Eventually.", pick(5, 20, "amber", "tide", "sorbet", "neon")),
    ("p6", "Long drive, no map", "Mio", 4, 1, "Windows down, volume up.", pick(6, 26, "rosso", "glass", "amber")),
    ("p7", "Deep work", "Mio", 8, 3, "No words, mostly.", pick(7, 30, "orbit", "quiet", "tide")),
    ("p8", "Petals", "Mio", 9, 0, "Spring, whatever the month.", pick(8, 16, "hana", "sorbet", "fern")),
    ("p9", "Songs to finish a book to", "Jun", 2, 4, "Nothing louder than a page turning.", pick(9, 15, "quiet", "fern")),
    ("p10", "Harbour nights", "Glass Harbour", 1, 2, "Picked by the band.", pick(10, 14, "glass", "rosso", "tide")),
    ("p11", "Sunday best", "Mio", 7, 5, "Slow coffee.", pick(11, 17, "amber", "fern", "hana")),
    ("p12", "Gym, allegedly", "Mio", 4, 6, "It counts if you own the shoes.", pick(12, 21, "neon", "rosso", "amber")),
]
MIXES = [("m1", "My Supermix", "Hana Mizuki, Neon Orchard, Low Orbit and more", 9, 4, 21), ("m2", "My Mix 1", "Glass Harbour, Rosso Vale and more", 1, 4, 22),
         ("m3", "My Mix 2", "The Quiet Hours, Fern & Hollow and more", 2, 4, 23), ("m4", "My Mix 3", "Tidewater Club, Sorbet and more", 5, 4, 24),
         ("m5", "Discover Mix", "New music, every Wednesday", 8, 3, 25), ("m6", "Replay Mix", "The songs you keep coming back to", 3, 3, 26)]
playlists = []
for i, (pid, t, a, p, st, d, ts) in enumerate(PLAYLISTS):
    cover(pid, 300 + i, p, STYLES[st])
    playlists.append({"id": pid, "title": t, "author": a, "art": pid, "description": d, "owned": a == "Mio", "kind": "playlist", "tracks": ts})
for i, (pid, t, a, p, st, seed) in enumerate(MIXES):
    cover(pid, 400 + i, p, STYLES[st])
    playlists.append({"id": pid, "title": t, "author": a, "art": pid, "description": "", "owned": False, "kind": "mix", "tracks": pick(seed, 25)})
cover("me", 77, 0, petals, 320)

al = lambda s: [f"album:{x}" for x in s.split()]
so = lambda xs: [f"song:{x}" for x in xs]
pl = lambda s: [f"playlist:{x}" for x in s.split()]
ar = lambda s: [f"artist:{x}" for x in s.split()]
home = [
    {"title": "Listen again", "layout": "cards", "items": al("a1") + pl("p4") + al("a9") + ar("neon") + al("a6") + pl("p8") + al("a8 a2") + pl("p3") + al("a10 a5 a4")},
    {"title": "Quick picks", "layout": "songs", "rows": 4, "subtitle": "Start radio from a song", "items": so(pick(31, 20))},
    {"title": "Mixed for you", "layout": "cards", "more": True, "items": pl("m1 m2 m3 m4 m5 m6")},
    {"title": "Hana Mizuki", "layout": "cards", "more": True, "subtitle": "Similar to", "art": "artist-hana", "round": True, "items": ar("sorbet fern quiet amber") + al("a3 a10 a7 a11") + pl("p9")},
    {"title": "New releases", "layout": "cards", "more": True, "items": al("a4 a1 a10 a9 a2 a6 a8 a3 a12")},
    {"title": "Forgotten favourites", "layout": "songs", "rows": 4, "items": so(pick(32, 16))},
    {"title": "From the community", "layout": "cards", "items": pl("p10 p9 p5 p6 p11 p12 p7 p2")},
]
explore = [
    {"title": "New albums & singles", "layout": "cards", "more": True, "items": al("a4 a1 a10 a9 a6 a2 a8 a3 a11 a12 a5 a7")},
    {"title": "Moods & genres", "layout": "buttons", "more": True, "buttons": ["Chill", "Commute", "Energise", "Feel good", "Focus", "Party", "Romance", "Sleep", "Workout", "Indie & alternative", "J-Pop", "Jazz"], "items": []},
    {"title": "Trending", "layout": "songs", "rows": 4, "items": so(pick(33, 20))},
    {"title": "New music videos", "layout": "cards", "items": so(pick(34, 10))},
]
lyrics = [(6, "The forecast said petals by noon"), (11.5, "I packed an umbrella for you"), (17, "Platform empty, kettle on"), (22.5, "The seven forty-two is gone"),
          (28.5, ""), (33, "And it's petal weather"), (37, "Falling slow on the rails"), (41.5, "We said we'd go together"), (46, "When the wind turns pale"),
          (51, "Petal weather"), (54.5, "Stay a little while"), (60, ""), (66, "You wrote your name on fogged-up glass"), (71.5, "It faded as the stations passed"),
          (77, "I kept the ticket, kept the seat"), (82.5, "Pink confetti at my feet"), (89, "And it's petal weather"), (93, "Falling slow on the rails"),
          (97.5, "We said we'd go together"), (102, "When the wind turns pale"), (108, "Petal weather"), (112, "Stay a little while"), (118, ""),
          (126, "Let it snow in April"), (131, "Let the timetable lie"), (136.5, "Every train is early"), (142, "When you're saying goodbye"), (149, ""),
          (156, "And it's petal weather"), (160, "Falling slow on the rails"), (164.5, "We'll get there together"), (169, "Or we'll learn to fail"),
          (175, "Petal weather"), (179, "Stay a little while"), (186, "Stay a little while"), (195, "")]
library = {
    "account": {"name": "Mio Sato", "handle": "@miosato", "art": "me"},
    "channels": [{"name": "Mio Sato", "handle": "@miosato", "art": "me"}, {"name": "Platform Nine Tapes", "handle": "@platformnine", "art": "p8"}],
    "artists": artists, "albums": albums, "tracks": tracks, "playlists": playlists,
    "folders": [{"id": "f1", "name": "Moods", "playlists": ["p3", "p5", "p8", "p11"]}, {"id": "f2", "name": "Getting things done", "playlists": ["p7", "p12"]}],
    "pins": ["playlist:p1", "album:a1", "artist:neon"],
    "sidebar": ["f1", "p2", "p4", "p6", "f2", "p9", "p10"],
    "filters": ["Relax", "Energise", "Feel good", "Workout", "Commute", "Focus", "Party", "Romance", "Sad", "Sleep"],
    "home": home, "explore": explore,
    "queue": {"source": "album:a1", "tracks": albums[0]["tracks"] + pick(41, 14)},
    "lyrics": {"a1-1": [{"t": t, "text": x} for t, x in lyrics]},
    "credits": [["Performed by", ["Hana Mizuki"]], ["Written by", ["Hana Mizuki", "Tomo Arai"]], ["Produced by", ["Tomo Arai", "Wren Castellan"]],
                ["Mixed by", ["Ida Lindqvist"]], ["Mastered by", ["Paper Crane Audio"]]],
}
(root / "mock/library.json").write_text(json.dumps(library, indent=1, ensure_ascii=False), encoding="utf8", newline="\n")
names = [a[0] for a in ALBUMS] + [p[0] for p in PLAYLISTS] + [m[0] for m in MIXES] + [f"artist-{a[0]}" for a in ARTISTS]
sheet = Image.new("RGB", (10 * 160, 4 * 160))
for i, n in enumerate(names):
    sheet.paste(Image.open(root / f"art/{n}.jpg").resize((160, 160)), (i % 10 * 160, i // 10 * 160))
(root.parent / "logs").mkdir(exist_ok=True); sheet.save(root.parent / "logs/covers.png")
print(len(tracks), "tracks,", len(names), "covers")

# GPUI has no mipmaps: small and medium copies keep covers sharp in rows and cards,
# and a blurred one stands in for the expanded player's backdrop blur.
from PIL import ImageFilter
for sub in ("s", "m", "blur"):
    (root / f"art/{sub}").mkdir(exist_ok=True)
for f in sorted((root / "art").glob("*.jpg")):
    if f.name.startswith("banner"):
        continue
    im = Image.open(f)
    im.resize((96, 96), Image.LANCZOS).save(root / f"art/s/{f.name}", quality=88)
    im.resize((256, 256), Image.LANCZOS).save(root / f"art/m/{f.name}", quality=87)
    im.resize((160, 160), Image.LANCZOS).filter(ImageFilter.GaussianBlur(14)).save(root / f"art/blur/{f.name}", quality=90)
