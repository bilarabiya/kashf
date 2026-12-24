import json
import subprocess
from pathlib import Path

TARGET = "x86_64-unknown-linux-musl"


def cargo(*words):
    return subprocess.run(["cargo", *words], capture_output=True, text=True, check=True).stdout


used = set()
for line in cargo("tree", "--locked", "-e", "normal", "--target", TARGET, "--prefix", "none", "--format", "{p}").splitlines():
    name, version = line.split()[:2]
    used.add((name, version.lstrip("v")))
texts, missing = {}, []
for package in sorted(json.loads(cargo("metadata", "--locked", "--format-version", "1"))["packages"], key=lambda p: (p["name"], p["version"])):
    if (package["name"], package["version"]) not in used or package["name"] == "kashf":
        continue
    folder = Path(package["manifest_path"]).parent
    files = sorted(p for p in folder.rglob("*") if p.is_file() and any(w in p.name.lower() for w in ("license", "licence", "copying", "copyright", "notice")) and p.suffix.lower() not in (".rs", ".py", ".toml"))
    title = f"{package['name']} {package['version']} ({package['license']}) {package['repository'] or ''}".strip()
    if not files:
        missing.append(title)
    for file in files:
        texts.setdefault(file.read_text(encoding="utf-8", errors="replace").strip(), []).append(f"{title}: {file.relative_to(folder)}")
with open("NOTICES.txt", "w", encoding="utf-8") as out:
    out.write("Kashf is built with the following free software.\n")
    if missing:
        out.write("\nThese state their license without including its text:\n" + "".join(f"{m}\n" for m in missing))
    for text, names in sorted(texts.items(), key=lambda t: t[1][0]):
        out.write("\n" + "=" * 78 + "\n" + "\n".join(names) + "\n" + "=" * 78 + "\n\n" + text + "\n")
print(len(used) - 1, "packages,", len(texts), "texts, without a text:", missing)
