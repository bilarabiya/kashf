import os
import shutil
import signal
import subprocess
import time
from pathlib import Path

import pikepdf
import pypdfium2
import pytest
from PIL import Image, ImageDraw, ImageFilter, ImageFont

os.environ["LC_ALL"] = "C"
KASHF = Path(os.environ.get("KASHF", Path(__file__).resolve().parent.parent / "target/release/kashf"))
FONT = next(p for p in ("/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoNaskhArabic-Regular.ttf") if Path(p).exists())
FIRST = ["كان القمر منيرا في تلك الليلة", "وخرج الرجل من بيته يريد المدينة", "فلما وصل الى السوق وجد الناس", "يجتمعون حول شيخ كبير يحدثهم", "عن اخبار البلاد البعيدة وعن", "الملوك الذين حكموا فيها زمنا", "ثم سكت الشيخ ونظر الى السماء", "وقال هذا ما اعرفه من الخبر", "فانصرف الناس الى بيوتهم"]
SECOND = ["وفي الصباح عاد الرجل الى اهله", "وحدثهم بما سمع من الكلام", "فعجبوا من ذلك وسالوه عن الشيخ", "فقال لا اعرف له اسما ولا بلدا", "ولكنه رجل صادق فيما يقول", "وقد رايت الناس يحبونه كثيرا", "ثم جلسوا يشربون القهوة معا", "حتى طلعت الشمس على الدار", "وذهب كل واحد الى عمله"]


def draw(lines):
    page = Image.new("RGB", (1000, 1400), "white")
    pen, font = ImageDraw.Draw(page), ImageFont.truetype(FONT, 40, layout_engine=ImageFont.Layout.RAQM)
    for n, line in enumerate(lines):
        pen.text((900, 160 + 120 * n), line, font=font, fill="black", anchor="rs", direction="rtl")
    return page.filter(ImageFilter.GaussianBlur(1.5))


def run(path, *more, **env):
    return subprocess.run([KASHF, path, *more], capture_output=True, text=True, env={**os.environ, "XDG_CACHE_HOME": str(path.parent / "cache"), **env})


def text(path, page=0):
    return " ".join(pypdfium2.PdfDocument(path)[page].get_textpage().get_text_range().split())


def share(found, lines):
    want = " ".join(lines).split()
    found = found.replace("أ", "ا").replace("إ", "ا").replace("ى", "ي").split()
    return sum(word.replace("ى", "ي") in found for word in want) / len(want)


def same_look(a, b):
    a, b = pypdfium2.PdfDocument(a), pypdfium2.PdfDocument(b)
    return len(a) == len(b) and all(x.render(scale=1.5).to_numpy().tobytes() == y.render(scale=1.5).to_numpy().tobytes() for x, y in zip(a, b))


def check(folder, done, least=0.85, lines=FIRST):
    assert done.returncode == 0, done.stderr
    assert share(text(folder / "a.kashf.pdf"), lines) >= least
    assert same_look(folder / "a.pdf", folder / "a.kashf.pdf")
    with pikepdf.open(folder / "a.kashf.pdf") as pdf:
        assert not pdf.check_pdf_syntax()


def edit(folder, work, **save):
    with pikepdf.open(folder / "a.pdf", allow_overwriting_input=True) as pdf:
        work(pdf)
        pdf.save(folder / "a.pdf", **save)


def typed(pdf, mode, times):
    page = pdf.pages[0]
    page.obj.Resources["/Font"] = pikepdf.Dictionary(F=pdf.make_indirect(pikepdf.Dictionary(Type=pikepdf.Name.Font, Subtype=pikepdf.Name.Type1, BaseFont=pikepdf.Name.Helvetica)))
    page.contents_add(pdf.make_stream(f"BT {mode} Tr /F 9 Tf 12 TL 50 200 Td {'(old words that were read badly before) Tj T* ' * times} ET".encode()))


@pytest.fixture
def folder(tmp_path):
    draw(FIRST).save(tmp_path / "a.pdf", resolution=150)
    return tmp_path


def test_a_scan_becomes_searchable_and_looks_the_same(folder):
    before = (folder / "a.pdf").read_bytes()
    check(folder, run(folder / "a.pdf"), 0.9)
    assert (folder / "a.pdf").read_bytes() == before
    assert (folder / "a.kashf.pdf").read_bytes().startswith(before)
    assert (folder / "a.txt").read_text().startswith("[صفحة 1]\n")
    assert not any((folder / "cache/kashf").iterdir())


def test_old_processors_read_the_same(folder):
    run(folder / "a.pdf")
    shutil.move(folder / "a.txt", folder / "b.txt")
    (folder / "a.kashf.pdf").unlink()
    run(folder / "a.pdf", KASHF_PLAIN="1")
    assert (folder / "a.txt").read_text() == (folder / "b.txt").read_text()


@pytest.mark.parametrize("by", [90, 180, 270])
def test_turned_picture(tmp_path, by):
    draw(FIRST).rotate(by, expand=True).save(tmp_path / "a.pdf", resolution=150)
    check(tmp_path, run(tmp_path / "a.pdf"))


@pytest.mark.parametrize("by", [90, 180, 270])
def test_page_shown_turned(tmp_path, by):
    draw(FIRST).rotate(by, expand=True).save(tmp_path / "a.pdf", resolution=150)
    edit(tmp_path, lambda pdf: pdf.pages[0].rotate(by, relative=False))
    check(tmp_path, run(tmp_path / "a.pdf"))


def test_double_page_starts_from_the_right(tmp_path):
    both = Image.new("RGB", (2000, 1400), "white")
    both.paste(draw(FIRST), (1000, 0))
    both.paste(draw(SECOND), (0, 0))
    both.save(tmp_path / "a.pdf", resolution=150)
    check(tmp_path, run(tmp_path / "a.pdf"), lines=FIRST + SECOND)
    said = (tmp_path / "a.txt").read_text().split()
    right, left = (set(" ".join(lines).split()) for lines in (FIRST, SECOND))
    places = [[n for n, word in enumerate(said) if word in only] for only in (right - left, left - right)]
    assert min(map(len, places)) > 20 and max(places[0]) < min(places[1])


def test_dark_grainy_paper(tmp_path):
    grain = Image.effect_noise((1000, 1400), 60).convert("RGB")
    dark = Image.blend(draw(FIRST).point(lambda v: 60 + v * 100 // 255), grain, 0.35)
    dark.save(tmp_path / "a.pdf", resolution=150)
    check(tmp_path, run(tmp_path / "a.pdf"), 0.7)


def test_cropped_page_and_packed_file(folder):
    def work(pdf):
        page = pdf.pages[0]
        box = [float(v) for v in page.mediabox]
        page.mediabox = [box[0] + 20, box[1] + 30, box[2] - 10, box[3] - 15]
    edit(folder, work, object_stream_mode=pikepdf.ObjectStreamMode.generate)
    check(folder, run(folder / "a.pdf"))


def test_old_hidden_layer_is_replaced(folder):
    edit(folder, lambda pdf: typed(pdf, 3, 1))
    check(folder, run(folder / "a.pdf"))
    assert "old words" not in text(folder / "a.kashf.pdf")


def test_page_with_real_text_stays(folder):
    edit(folder, lambda pdf: typed(pdf, 0, 9))
    done = run(folder / "a.pdf")
    assert done.returncode == 1 and "already have text" in done.stderr and not (folder / "a.kashf.pdf").exists()


def test_small_stamp_does_not_hide_a_scan(folder):
    edit(folder, lambda pdf: typed(pdf, 0, 1))
    check(folder, run(folder / "a.pdf"))
    assert "old words" in text(folder / "a.kashf.pdf")


def test_locked_files(folder):
    shutil.copy(folder / "a.pdf", folder / "plain.pdf")
    edit(folder, lambda pdf: None, encryption=pikepdf.Encryption(owner="x", user="y"))
    done = run(folder / "a.pdf")
    assert done.returncode == 1 and "locked with a password" in done.stderr
    shutil.copy(folder / "plain.pdf", folder / "a.pdf")
    edit(folder, lambda pdf: None, encryption=pikepdf.Encryption(owner="x", user=""))
    done = run(folder / "a.pdf")
    assert done.returncode == 0 and share(text(folder / "a.kashf.pdf"), FIRST) > 0.85, done.stderr


@pytest.mark.parametrize("content, said", [(None, "there is no file"), (b"", "not a whole PDF"), (b"hello", "not a whole PDF"), (b"%PDF-1.7\n%%EOF", "not a whole PDF")])
def test_wrong_files_end_clearly(tmp_path, content, said):
    if content is not None:
        (tmp_path / "a.pdf").write_bytes(content)
    done = run(tmp_path / "a.pdf")
    assert done.returncode == 1 and said in done.stderr and "panicked" not in done.stderr


def test_a_cut_file_ends_clearly(folder):
    whole = (folder / "a.pdf").read_bytes()
    (folder / "a.pdf").write_bytes(whole[: len(whole) * 3 // 4])
    done = run(folder / "a.pdf")
    assert done.returncode in (0, 1) and "panicked" not in done.stderr
    assert done.returncode == 1 or same_look(folder / "a.pdf", folder / "a.kashf.pdf")


def test_empty_page(tmp_path):
    Image.new("RGB", (1000, 1400), "white").save(tmp_path / "a.pdf", resolution=150)
    done = run(tmp_path / "a.pdf")
    assert done.returncode == 0 and "panicked" not in done.stderr


def test_nothing_is_overwritten(folder):
    (folder / "a.txt").write_text("mine")
    done = run(folder / "a.pdf")
    assert "already there" in done.stderr and (folder / "a.txt").read_text() == "mine"
    assert "original is never changed" in run(folder / "a.pdf", "-o", folder / "a.pdf").stderr


def test_choices(folder):
    draw(FIRST).save(folder / "a.pdf", save_all=True, append_images=[draw(SECOND)], resolution=150)
    assert run(folder / "a.pdf", "-p", "2", "--plain", "-o", folder / "b.pdf").returncode == 0
    said = (folder / "b.txt").read_text()
    assert said.startswith("[صفحة 2]") and "[؟]" not in said and share(said, SECOND) > 0.85
    assert not text(folder / "b.pdf", 0) and text(folder / "b.pdf", 1)
    for wrong in "0", "5-2", "x":
        assert "pages look like" in run(folder / "a.pdf", "-p", wrong).stderr
    assert "no such pages" in run(folder / "a.pdf", "-p", "9").stderr
    assert "no option" in run(folder / "a.pdf", "--fast").stderr


def test_stopped_work_continues(tmp_path):
    pages = [draw(FIRST), draw(SECOND)] * 5
    pages[0].save(tmp_path / "a.pdf", save_all=True, append_images=pages[1:], resolution=150)
    env = {**os.environ, "XDG_CACHE_HOME": str(tmp_path / "cache")}
    going = subprocess.Popen([KASHF, tmp_path / "a.pdf"], stderr=subprocess.PIPE, text=True, env=env)
    while not going.stderr.readline().startswith("kashf: page"):
        time.sleep(0.01)
    going.send_signal(signal.SIGINT)
    assert "again to continue" in going.stderr.read() and going.wait() == 130
    assert not (tmp_path / "a.kashf.pdf").exists()
    saved = len(list((tmp_path / "cache/kashf").glob("*/*")))
    done = run(tmp_path / "a.pdf")
    assert saved >= 1 and done.returncode == 0
    assert all(share(text(tmp_path / "a.kashf.pdf", n), [FIRST, SECOND][n % 2]) > 0.85 for n in range(10))


def test_messages_follow_the_language_of_the_system(folder):
    arabic = {"LC_ALL": "ar_EG.UTF-8"}
    assert "لا يوجد ملف اسمه" in run(folder / "b.pdf", **arabic).stderr
    assert "لا يوجد خيار اسمه --fast" in run(folder / "a.pdf", "--fast", **arabic).stderr
    done = run(folder / "a.pdf", **arabic)
    assert done.returncode == 0 and "كتبت" in done.stderr and "wrote" not in done.stderr
    assert "موجود من قبل" in run(folder / "a.pdf", **arabic).stderr


def test_version_names_the_program():
    done = subprocess.run([KASHF, "--version"], capture_output=True, text=True)
    assert done.returncode == 0 and done.stdout.startswith("kashf 0.")
