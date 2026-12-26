"""Collects the licence texts of everything in the program file into assets/licences.txt.

    python tools/make_licences.py

Run it after changing dependencies. It only reads what cargo has already downloaded.
"""
import json, re, subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc", "--locked"],
    cwd=root, capture_output=True, check=True).stdout)
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# What is linked in: not what only tests and build scripts use.
used, todo = set(), list(meta["workspace_members"])
while todo:
    n = todo.pop()
    if n not in used:
        used.add(n)
        todo += [d["pkg"] for d in nodes[n]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

texts, standard = {}, []   # text without its spacing -> (text, users)


def add(text, user):
    users = texts.setdefault(re.sub(r"\W+", "", text).lower(), (text.strip(), []))[1]
    if user not in users:
        users.append(user)


own = set(meta["workspace_members"])
for p in sorted((p for p in meta["packages"] if p["id"] in used - own), key=lambda p: p["name"]):
    folder, licence = Path(p["manifest_path"]).parent, p["license"] or "see its file"
    name = f'{p["name"]} {p["version"]} ({licence}) {p["repository"] or ""}'.strip()
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|copyright|unlicense)", f.name)]
    if p["license_file"] and (folder / p["license_file"]).resolve() not in [f.resolve() for f in files]:
        files.append(folder / p["license_file"])
    # Where there is a choice, one text is enough, and MIT is the shortest.
    if " AND " not in licence and re.search(r"\bMIT\b", licence):
        files = [f for f in files if re.search(r"(?i)mit", f.name)] or files
    if files:
        for f in files:
            add(f.read_text(encoding="utf8", errors="replace"), name)
    elif re.search(r"\bMIT\b", licence):
        who = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in p["authors"]) or f'the {p["name"]} authors'
        add(f"MIT License\n\nCopyright (c) {who}\n\n{MIT}", name)
    else:
        standard.append((licence, name))

# The rest name a standard licence without its text, which another package has.
whole = {"Apache-2.0": "apachelicenseversion20", "MPL-2.0": "mozillapubliclicenseversion20", "BSD-3-Clause": "redistributionanduseinsourceandbinaryforms",
         "Unicode-3.0": "unicodelicensev3", "Zlib": "thissoftwareisprovidedasiswithoutanyexpressorimpliedwarranty", "ISC": "permissiontousecopymodify"}
left = []
for licence, name in standard:
    kind = next((k for k in whole if k in licence), None)
    key = next((k for k in texts if kind and whole[kind] in k[:400]), None)
    if key:
        texts[key][1].append(name)
    else:
        left.append(name)
for f in sorted((root / "assets/fonts").glob("*.txt")) + sorted((root / "vendor").glob("*/LICENSE*")):
    add(f.read_text(encoding="utf8", errors="replace"), f"{f.parent.name}/{f.stem}")

# The dictionary `crates/engine/build.rs` makes is not a package of its own.
add((root / "crates/engine/IPADIC-NOTICE.txt").read_text(encoding="utf8"), "IPADIC, the Japanese dictionary (NAIST-2003)")

line = "=" * 80
out = ["Cherry is built on the work of others. These are their licences.", ""]
for text, users in sorted(texts.values(), key=lambda t: t[1][0].lower()):
    out += [line, *users, line, "", text.replace("\r\n", "\n"), ""]
(root / "assets/licences.txt").write_text("\n".join(out), encoding="utf8", newline="\n")
print(len(used - own), "packages,", len(texts), "texts,", (root / "assets/licences.txt").stat().st_size >> 10, "KB; without a text:", left or "none")
