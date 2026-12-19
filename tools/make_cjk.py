"""Builds whole fonts for Chinese, Japanese and Korean from the packages Cherry uses.

On the web they come as about a hundred slices each; GPUI takes one file per font.
Every font keeps only what the ones before it lack, in Cherry's order:
Onest, M PLUS 2 (Japanese), Pretendard (Korean), Noto Sans SC (the rest of Chinese).
Pretendard's licence reserves its name for the original, so the trimmed one is called Sakura Hangul.

    python tools/make_cjk.py <path to cherry>

Needs fontTools and Node (which unpacks the slices, so no Brotli module is needed).
"""
import subprocess, sys, types
from pathlib import Path

unpack = "const z=require('zlib'),b=[];process.stdin.on('data',d=>b.push(d)).on('end',()=>process.stdout.write(z.brotliDecompressSync(Buffer.concat(b))))"
brotli = types.ModuleType("brotli")
brotli.decompress = lambda data: subprocess.run(["node", "-e", unpack], input=data, stdout=subprocess.PIPE, check=True).stdout
sys.modules.setdefault("brotli", brotli)

from fontTools import subset
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables._c_m_a_p import cmap_format_12

root = Path(__file__).resolve().parent.parent
fonts = root / "assets/fonts"
modules = Path(sys.argv[1]) / "node_modules"
KEEP = ["head", "hhea", "OS/2", "fvar", "avar", "name", "STAT", "prep", "gasp"]


def join(package):
    """One font out of the weight slices of a @fontsource-variable package."""
    out, order, cmap = None, [".notdef"], {}
    glyphs, variations, metrics = {}, {}, {}
    for path in sorted((modules / "@fontsource-variable" / package / "files").glob("*wght-normal.woff2")):
        f = TTFont(path)
        if out is None:
            out = f
            glyphs[".notdef"] = f["glyf"][".notdef"]
            variations[".notdef"] = f["gvar"].variations.get(".notdef", [])
            metrics[".notdef"] = f["hmtx"][".notdef"]
        best, slot = f.getBestCmap(), path.name.split("-wght")[0]

        def take(source, name):
            if name in glyphs:
                return
            g = f["glyf"][source]
            g.expand(f["glyf"])
            order.append(name)
            glyphs[name], metrics[name] = g, f["hmtx"][source]
            variations[name] = f["gvar"].variations.get(source, [])
            for part in g.components if g.isComposite() else []:
                inner = part.glyphName
                part.glyphName = f"{slot}.{inner}"
                take(inner, part.glyphName)

        for c in best:
            if c not in cmap and c not in taken:
                cmap[c] = f"u{c:05X}"
                take(best[c], cmap[c])
    for tag in list(out.keys()):
        if tag not in KEEP + ["GlyphOrder", "glyf", "gvar", "hmtx", "loca", "maxp", "cmap", "post"]:
            del out[tag]
    out.setGlyphOrder(order)
    glyf, gvar, hmtx, post = newTable("glyf"), out["gvar"], newTable("hmtx"), newTable("post")
    glyf.glyphs, glyf.glyphOrder = glyphs, order
    gvar.variations = variations
    hmtx.metrics = metrics
    post.formatType, post.italicAngle, post.underlinePosition, post.underlineThickness = 3.0, 0, -100, 50
    post.isFixedPitch = post.minMemType42 = post.maxMemType42 = post.minMemType1 = post.maxMemType1 = 0
    out["glyf"], out["hmtx"], out["post"] = glyf, hmtx, post
    table = cmap_format_12(12)
    table.platformID, table.platEncID, table.language, table.format, table.reserved, table.length, table.nGroups = 3, 10, 0, 12, 0, 0, 0
    table.cmap = cmap
    out["cmap"].tables = [table]
    return out


def rename(font, family):
    """The web files call themselves after their thinnest weight, which hides the family from Windows."""
    names = font["name"]
    for n in [n for n in names.names if n.nameID in (3, 16, 17, 18, 21, 22, 25)]:
        names.names.remove(n)
    for number, text in ((1, family), (2, "Regular"), (4, family), (6, family.replace(" ", "") + "-Regular")):
        names.setName(text, number, 3, 1, 0x409)
    for n in names.names:
        if n.nameID > 255:
            n.string = n.toUnicode().replace("PretendardVariable", "SakuraHangul")
    font["OS/2"].usWeightClass = 400


def trim(font, taken):
    """Leaves out the characters earlier fonts have, and layout rules, which these don't need."""
    wanted = set(font.getBestCmap()) - taken
    o = subset.Options()
    o.layout_features, o.hinting, o.notdef_outline, o.name_IDs, o.drop_tables = [], False, True, ["*"], o.drop_tables + ["GSUB", "GPOS", "GDEF", "BASE", "vhea", "vmtx", "VVAR", "DSIG"]
    s = subset.Subsetter(o)
    s.populate(unicodes=wanted)
    s.subset(font)
    return wanted


taken = set(TTFont(fonts / "Onest.ttf").getBestCmap())
for name, family, font in (
    ("MPLUS2", "M PLUS 2", lambda: join("m-plus-2")),
    ("SakuraHangul", "Sakura Hangul", lambda: TTFont(modules / "pretendard/dist/public/variable/PretendardVariable.ttf")),
    ("NotoSansSC", "Noto Sans SC", lambda: join("noto-sans-sc")),
):
    f = font()
    added = trim(f, taken)
    taken |= added
    f.flavor = None
    rename(f, family)
    path = fonts / f"{name}.ttf"
    f.save(path)
    weights = [int(i.coordinates["wght"]) for i in f["fvar"].instances]
    print(f"{name}: {len(added)} characters, {path.stat().st_size / 1e6:.1f} MB, family {f['name'].getBestFamilyName()!r}, weights {weights}")
