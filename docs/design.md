# Kashf (كشف), first version

One command that turns a scanned Arabic book into a PDF that can be searched and copied.

## The problem

Many Arabic books exist only as pictures of pages. Nothing in them can be searched, copied, or read aloud. The usual free reader, Tesseract, got 57% of words right on 41 of our first trial pages.

## What it does

    kashf book.pdf

It writes two files beside the book and never changes the original:

1. `book.kashf.pdf`: the same pages, looking the same, with hidden text behind every word.
2. `book.txt`: the text, page by page, with `[؟]` after each doubtful word, the same mark Naskh uses.

Options: `-p 10-20` for some pages, `-o` for another name, `--plain` for text without marks.

It shows the page it is on and the pages left. If it is stopped, running it again continues from the last finished page. Everything runs on the computer itself, and nothing is sent anywhere.

## How it works

1. Take each page as a picture. Skip a page that already has text, and say so.
2. Find the lines and read them with our trained model.
3. Repair words from the letter probabilities and the words around them.
4. Mark a word as doubtful when the reading or the repair is unsure.
5. Lay the hidden text over the original page, each word in its place.

## Choices

**A separate command, not a part of Naskh.** Naskh is small and exact, 99.5% on real text. This one is heavier and less certain. Naskh will only point to it when it meets a page that is a picture.

**One small program.** The first version was made in Python and needed 1.6 GB of libraries. It was then written again in Rust as one file of 21 MB that needs nothing beside it. On 15 unseen printed books the first got 94.0% of words and the second 93.5%, too few books to tell them apart. The Python version is kept as the reference and is not published.

**Small data.** The numbers of the two models take one byte each. The words are front coded, the pairs of words are stored as gaps with rounded counts, and one adaptive range coder packs everything. Going further, to 6 bits and half the pairs, saved 4.6 MB and cost 0.4 points on clean pages, so it was not done.

**No enlarging.** A page is drawn at the size of its own scan. Enlarging it lowered the score.

**A second look.** When more than 15% of the words of a page are doubtful, a cleaned picture is read too, and the reading with more sure words is kept. When 40% are still doubtful, the page is tried turned.

**Built on the oldest ground.** The program is linked statically with musl, so it does not depend on the age of the system. A separate memory manager brings back the speed that musl alone loses.

## What it will not do

1. Handwriting. It read 16% of one manuscript and 58% of another. When most of a page is doubtful, it says so instead of handing over nonsense.
2. Tables, poems in two columns, and footnotes are not promised. We test them and state what happens.
3. It does not promise text fit for quoting. The readme says to check the picture.

## Tests before publishing

1. The unseen books give the same score through the command as in the trial: 93.3% of words, or 87.2% counting hamza.
2. The doubt marks are useful: we report how many wrong words they catch, and how many right words they mark for nothing.
3. Pages look identical before and after, compared as pictures.
4. Searching and copying a word works in zathura, Firefox and Chromium, and in the right order.
5. A whole real book of at least 200 pages, stopped halfway and continued.
6. A page upside down, a double page, an empty page, a locked file, and a file that is not a PDF each end in a clear message or a correct result.
7. A clean install on Debian, Ubuntu, Fedora and Arch.

## Results

1. 15 unseen printed books: 93.5% of words without counting hamza, 87.2% with it. Tesseract 5.5 got 61.6% and 56.4% in the better of two page modes, on the same pages.
2. The mark falls on 11.6% of words and catches 65% of wrong ones. Among words without a mark, 97.4% are right.
3. A book of 280 pages from 1904 took 16 minutes on 8 cores. All pages look the same before and after. About one word in five is marked there.
4. The same file gave the same text on Debian, Ubuntu 22.04 and 24.04, Fedora, Arch, Alpine and Void, without a network and with 1.2 GB of memory.
5. Search and copying work in Firefox and zathura, and in the engine of Chromium.

Results on the 34 books used for tuning are higher than they would be on new books, so they are not quoted.

## Rules for publishing

No scan is published. The sources and their licenses are in `SOURCES.md`.
