# Sources

The program is under the GPL 3 or later. The files in `data` come from the following works, and are inside the program too.

1. `data/reader.bin`, the model that reads a line. It started from "Printed Arabic Base Model Trained on the OpenITI Corpus" by Benjamin Kiessling, https://doi.org/10.5281/zenodo.7050296, which is CC0. It was then trained further on pages of Arabic Wikisource, https://ar.wikisource.org, transcribed and checked by its contributors, whose text is under the Creative Commons Attribution ShareAlike 4.0 license. The model is offered under that same license. No scan is included here.

2. `data/finder.bin`, the model that finds lines. It is the default line model of Kraken, https://github.com/mittagessen/kraken, under the Apache License 2.0. Its numbers were rounded to 8 bits, and nothing else was changed. `src/lines.rs` and `src/cut.rs` follow the method of Kraken and were written again in Rust.

3. `data/language.bin`, words and pairs of words with their counts, from Arabic Wikipedia, dump of 2026-12-01, written by its contributors, https://ar.wikipedia.org, under the Creative Commons Attribution ShareAlike 4.0 license. The counts were filtered and rounded. The list of accepted words comes from [Imla](https://github.com/bilarabiya/imla), which is made from Ayaspell, copyright 2006-2008 Mohamed Kebdani, 2006-2020 Taha Zerrouki, under the GPL 2 or later, the LGPL 2.1 or later, or the MPL 1.1 or later. It is used here under the GPL.

4. `data/blank.ttf`, a font with one empty shape, made by `teach/font.py`.

The texts of the licenses are in `LICENSE` and `LICENSES`. The libraries inside the program and their licenses are in `NOTICES.txt`, made by `notices.py`.
