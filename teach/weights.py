import logging
import struct
import sys
import warnings
from importlib.resources import files
from pathlib import Path

warnings.filterwarnings("ignore")
logging.disable(50)
from kraken.tasks import RecognitionTaskModel, SegmentationTaskModel

ROOT = Path(__file__).resolve().parent.parent
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
reader = RecognitionTaskModel.load_model(ROOT / "kashf/data/reader.safetensors").net
finder = SegmentationTaskModel.load_model(files("kraken") / "blla.mlmodel").seg_models[0]
for name, model in ("reader", reader), ("finder", finder):
    state = model.nn.state_dict()
    with open(out / f"{name}.bin", "wb") as target:
        target.write(b"KSHF" + struct.pack("<I", len(state)))
        for key, value in state.items():
            data = value.detach().cpu().float().numpy()
            target.write(struct.pack("<BB", len(key), data.ndim) + key.encode() + struct.pack(f"<{data.ndim}I", *data.shape))
            target.write(data.astype("<f4").tobytes())
letters = [""] * 230
for text, codes in reader.codec.c2l.items():
    letters[codes[0]] = text
(out / "letters.txt").write_text("\n".join(letters), encoding="utf-8")
print([(p.name, p.stat().st_size) for p in out.iterdir()])
