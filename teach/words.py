import csv
import json
import lzma
import subprocess
import sys
from pathlib import Path

import numpy as np

rare, out, LAB = int(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
out.mkdir(parents=True, exist_ok=True)
with open(LAB / "imla/words/common.tsv", encoding="utf-8", newline="") as source:
    rows = [(row["word"], int(row["times"])) for row in csv.DictReader(source, delimiter="\t", quoting=csv.QUOTE_NONE)]
marked = set(subprocess.run(["hunspell", "-i", "utf-8", "-d", str(LAB / "imla/build/dictionary/ar"), "-l"], input="\n".join(w for w, _ in rows), capture_output=True, text=True).stdout.split())
with lzma.open(out / "words.xz", "wt", encoding="utf-8") as target:
    target.writelines(f"{word}\t{times}\t{int(word not in marked)}\n" for word, times in rows)
listed = {line.split("/")[0].strip() for line in open(LAB / "imla/build/dictionary/ar.dic", encoding="utf-8").read().split("\n")[1:]}
listed -= {word for word, _ in rows}
with lzma.open(out / "stems.xz", "wt", encoding="utf-8") as target:
    target.writelines(word + "\n" for word in sorted(listed) if len(word) > 1)
data = np.load(LAB / "scan-trial/repair/pairs.npz")
size = len(data["one"])
assert size == len(json.load(open(LAB / "scan-trial/repair/words.json", encoding="utf-8")))
keep = data["times"] >= rare
keys, times = data["keys"][keep], data["times"][keep]
starts = np.searchsorted(keys, np.arange(size + 1) * size)
np.savez_compressed(out / "pairs.npz", starts=starts.astype(np.uint32), seconds=(keys % size).astype(np.uint32), times=times.astype(np.uint32), one=data["one"].astype(np.uint32))
print(rare, len(keys), "pairs", [(p.name, round(p.stat().st_size / 1e6, 1)) for p in sorted(out.iterdir())], len(marked), "words not accepted")
