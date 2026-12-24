import lzma
import struct
import sys
from pathlib import Path

import numpy as np

tables, weights, out, bits = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), int(sys.argv[4])
out.mkdir(parents=True, exist_ok=True)
for name in "words", "stems":
    (out / f"{name}.txt").write_bytes(lzma.open(tables / f"{name}.xz").read())
data = np.load(tables / "pairs.npz")
for name in "one", "starts", "seconds", "times":
    data[name].astype("<u4").tofile(out / name)
for name in "reader", "finder":
    data, at = (weights / f"{name}.bin").read_bytes(), 8
    heads, bodies = [], []
    for _ in range(struct.unpack("<I", data[4:8])[0]):
        size, dims = data[at], data[at + 1]
        label = data[at + 2:at + 2 + size]
        shape = struct.unpack(f"<{dims}I", data[at + 2 + size:at + 2 + size + 4 * dims])
        at += 2 + size + 4 * dims
        count = int(np.prod(shape))
        x = np.frombuffer(data, "<f4", count, at).reshape(shape)
        at += 4 * count
        body = label
        if dims > 1:
            flat, most = x.reshape(shape[0], -1), 2 ** (bits - 1) - 1
            best, scale = np.full((shape[0], 1), np.inf), np.zeros((shape[0], 1))
            for share in np.linspace(0.4 if bits < 8 else 0.9, 1, 13):
                step = np.abs(flat).max(1, keepdims=True) * share / most + 1e-12
                miss = ((np.clip(np.round(flat / step), -most, most) * step - flat) ** 2).sum(1, keepdims=True)
                scale, best = np.where(miss < best, step, scale), np.minimum(miss, best)
            body += scale.astype("<f4").tobytes() + np.clip(np.round(flat / scale), -most, most).astype("i1").tobytes()
        else:
            body += x.tobytes()
        heads.append(struct.pack(f"<{dims + 2}I", size, dims, *shape))
        bodies.append(body)
    (out / f"{name}.levels").write_bytes(struct.pack("<I", len(heads)) + b"".join(heads) + b"".join(bodies))
