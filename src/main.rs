use hayro::hayro_syntax::{LoadPdfError, Pdf};
use kashf::messages::{arabic, reason};
use kashf::paper::{self, Corner, Kind, Layer};
use kashf::reader::Reader;
use kashf::words;
use kashf::words::{Row, Word};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::OnceLock;
use std::time::{Instant, UNIX_EPOCH};

#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

const DOUBT: &str = "[؟]";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const HELP: &str = "usage: kashf [-o OUTPUT] [-p PAGES] [--plain] file

Makes a scanned Arabic PDF searchable

  file                  the scanned PDF
  -o, --output OUTPUT   name of the new PDF
  -p, --pages PAGES     such as 3 or 10-20 or 1,4-6
  --plain               leave out the mark [؟] after doubtful words
  --version             show the version
  -h, --help            show this message";

const ARABIC_HELP: &str = "الاستعمال: kashf [-o OUTPUT] [-p PAGES] [--plain] file

يجعل ملف PDF العربي المصور قابلا للبحث والنسخ

  file                  الملف المصور
  -o, --output OUTPUT   اسم الملف الجديد
  -p, --pages PAGES     مثل 3 أو 10-20 أو 1,4-6
  --plain               احذف العلامة [؟] بعد الكلمات المشكوك فيها
  --version             اعرض الإصدار
  -h, --help            اعرض هذه المساعدة";

fn help() -> &'static str {
    if arabic() {
        ARABIC_HELP
    } else {
        HELP
    }
}

fn say(text: impl AsRef<str>) {
    eprintln!("kashf: {}", text.as_ref());
}

fn stop(text: impl AsRef<str>) -> ! {
    say(text);
    exit(1)
}

fn unwritten(place: &Path, error: &std::io::Error) -> ! {
    let (place, why) = (place.display(), reason(error));
    stop(words!("تعذرت الكتابة في {place}: {why}", "cannot write in {place}: {why}"))
}

struct Given {
    file: PathBuf,
    output: Option<PathBuf>,
    pages: Option<Vec<(usize, usize)>>,
    plain: bool,
}

fn ranges(text: &str) -> Option<Vec<(usize, usize)>> {
    text.split(',')
        .map(|part| {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let (first, last) = (first.trim().parse().ok()?, last.trim().parse().ok()?);
            (first >= 1 && last >= first).then_some((first, last))
        })
        .collect()
}

fn given() -> Given {
    let (mut file, mut output, mut pages, mut plain, mut open) = (None, None, None, false, true);
    let mut all = std::env::args_os().skip(1);
    while let Some(word) = all.next() {
        let name = word.to_string_lossy().into_owned();
        let (name, inner) = match name.split_once('=') {
            Some((a, b)) if a.starts_with("--") => (a.to_string(), Some(b.to_string().into())),
            _ => (name, None),
        };
        let mut next = || inner.clone().or_else(|| all.next()).unwrap_or_else(|| stop(words!("ينقص ما بعد {name}", "{name} needs a value")));
        match name.as_str() {
            "--" if open => open = false,
            "-h" | "--help" if open => {
                println!("{}", help());
                exit(0)
            }
            "--version" if open => {
                println!("kashf {VERSION}");
                exit(0)
            }
            "--plain" if open => plain = true,
            "-o" | "--output" if open => output = Some(PathBuf::from(next())),
            "-p" | "--pages" if open => {
                let text = next();
                pages = Some(ranges(&text.to_string_lossy()).unwrap_or_else(|| stop(words!("اكتب الصفحات مثل 3 أو 10-20 أو 1,4-6", "pages look like 3 or 10-20 or 1,4-6"))));
            }
            _ if open && name.len() > 1 && name.starts_with('-') => stop(words!("لا يوجد خيار اسمه {name}، انظر kashf --help", "there is no option {name}, see kashf --help")),
            _ if file.is_none() => file = Some(PathBuf::from(word)),
            _ => stop(words!("ملف واحد في كل مرة، انظر kashf --help", "one file at a time, see kashf --help")),
        }
    }
    let Some(file) = file else {
        eprintln!("{}", help());
        exit(2)
    };
    Given { file, output, pages, plain }
}

fn store(path: &Path) -> PathBuf {
    let about = fs::metadata(path).ok();
    let time = about.as_ref().and_then(|a| a.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|t| t.as_nanos());
    let mut hasher = DefaultHasher::new();
    (fs::canonicalize(path).ok(), about.map(|a| a.len()), time, VERSION).hash(&mut hasher);
    let home = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache"))).unwrap_or_else(std::env::temp_dir);
    home.join("kashf").join(format!("{:016x}", hasher.finish()))
}

fn replace(place: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut part = place.as_os_str().to_owned();
    part.push(".part");
    fs::write(&part, data)?;
    fs::rename(&part, place)
}

struct Read {
    scale: f64,
    turn: u32,
    hidden: bool,
    rows: Vec<Row>,
}

fn kept(page: &Option<Read>) -> String {
    let Some(page) = page else { return "typed\n".into() };
    let mut out = format!("{} {} {}\n", page.scale, page.turn, page.hidden as u8);
    for row in &page.rows {
        let line: Vec<String> = row.baseline.iter().map(|p| format!("{:.2},{:.2}", p.0, p.1)).collect();
        let _ = writeln!(out, "{:.2} {}", row.height, line.join(" "));
        for word in &row.words {
            let _ = writeln!(out, "\t{:.2} {:.2} {} {}", word.start, word.end, word.doubt as u8, word.text);
        }
    }
    out + "end\n"
}

fn known(text: &str) -> Option<Option<Read>> {
    if text == "typed\n" {
        return Some(None);
    }
    let mut lines = text.strip_suffix("end\n")?.lines();
    let mut head = lines.next()?.split(' ');
    let mut page = Read { scale: head.next()?.parse().ok()?, turn: head.next()?.parse().ok()?, hidden: head.next()? == "1", rows: Vec::new() };
    for line in lines {
        if let Some(word) = line.strip_prefix('\t') {
            let mut part = word.splitn(4, ' ');
            let word = Word { start: part.next()?.parse().ok()?, end: part.next()?.parse().ok()?, doubt: part.next()? == "1", text: part.next()?.into() };
            page.rows.last_mut()?.words.push(word);
        } else {
            let mut part = line.split(' ');
            let height = part.next()?.parse().ok()?;
            let baseline = part.map(|p| p.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))).collect::<Option<Vec<_>>>()?;
            page.rows.push(Row { words: Vec::new(), baseline, height });
        }
    }
    Some(Some(page))
}

#[cfg(unix)]
fn listen() {
    extern "C" fn end(_: i32) {
        let text = if arabic() {
            "\nkashf: توقفت، أعد الأمر نفسه لأكمل من هنا\n"
        } else {
            "\nkashf: stopped, run the same command again to continue\n"
        };
        unsafe {
            write(2, text.as_ptr().cast(), text.len());
            _exit(130);
        }
    }
    extern "C" {
        fn signal(number: i32, work: extern "C" fn(i32)) -> usize;
        fn write(to: i32, text: *const std::ffi::c_void, size: usize) -> isize;
        fn _exit(code: i32) -> !;
    }
    arabic();
    unsafe {
        signal(2, end);
    }
}

#[cfg(not(unix))]
fn listen() {}

fn cores() -> usize {
    let all = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut real = HashSet::new();
    for n in 0..all {
        match fs::read_to_string(format!("/sys/devices/system/cpu/cpu{n}/topology/thread_siblings_list")) {
            Ok(own) => real.insert(own),
            Err(_) => return all,
        };
    }
    real.len()
}

fn roomy() -> bool {
    let Ok(about) = fs::read_to_string("/proc/meminfo") else { return true };
    let free = about.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.trim().strip_suffix(" kB")?.parse::<u64>().ok());
    free.is_none_or(|free| free > 3_000_000)
}

fn main() {
    let given = given();
    if std::env::var_os("RAYON_NUM_THREADS").is_none() {
        let _ = rayon::ThreadPoolBuilder::new().num_threads(cores()).build_global();
    }
    let source = &given.file;
    let named = source.display();
    let target = given.output.clone().unwrap_or_else(|| source.with_extension("kashf.pdf"));
    if !target.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        stop(words!("يجب أن ينتهي اسم الملف الجديد بـ ‎.pdf", "the new file must end in .pdf"));
    }
    let text = if given.output.is_some() { target.with_extension("txt") } else { source.with_extension("txt") };
    if !source.is_file() {
        stop(words!("لا يوجد ملف اسمه {named}", "there is no file {named}"));
    }
    if fs::canonicalize(&target).is_ok_and(|t| fs::canonicalize(source).is_ok_and(|s| s == t)) {
        stop(words!("اختر اسما آخر، فالأصل لا يتغير أبدا", "choose another name, the original is never changed"));
    }
    for place in [&target, &text] {
        if place.exists() {
            {
                let place = place.display();
                stop(words!("الملف {place} موجود من قبل، انقله أو اختر اسما آخر مع -o", "{place} is already there, move it or choose another name with -o"))
            };
        }
    }
    let bytes = fs::read(source).unwrap_or_else(|e| {
        let why = reason(&e);
        stop(words!("تعذرت قراءة {named}: {why}", "cannot read {named}: {why}"))
    });
    let pdf = match Pdf::new(bytes.clone()) {
        Ok(pdf) => pdf,
        Err(LoadPdfError::Decryption(_)) => stop(words!("الملف {named} مقفل بكلمة سر", "{named} is locked with a password")),
        Err(_) => stop(words!("الملف {named} ليس ملف PDF سليما", "{named} is not a whole PDF file")),
    };
    let pages = pdf.pages();
    let count = pages.len();
    let chosen: Vec<usize> = (0..count).filter(|n| given.pages.as_ref().is_none_or(|all| all.iter().any(|r| (r.0..=r.1).contains(&(n + 1))))).collect();
    if count == 0 {
        stop(words!("الملف {named} ليس ملف PDF سليما", "{named} is not a whole PDF file"));
    }
    if chosen.is_empty() {
        stop(words!("لا توجد هذه الصفحات، فعدد صفحات {named} هو {count}", "no such pages, {named} has {count}"));
    }
    let folder = store(source);
    fs::create_dir_all(&folder).unwrap_or_else(|e| unwritten(&folder, &e));
    listen();
    let (mut layers, mut typed, mut fresh, mut began) = (BTreeMap::new(), 0, 0, Instant::now());
    let reader = OnceLock::new();
    let work = |number: usize| -> (Option<Read>, bool) {
        let (page, place) = (&pages[number], folder.join(number.to_string()));
        if let Some(old) = fs::read_to_string(&place).ok().and_then(|t| known(&t)) {
            return (old, false);
        }
        let made = match paper::look(page) {
            Kind::Typed => None,
            Kind::Scanned { hidden, fine } => {
                let (picture, scale) = paper::picture(page, fine);
                let (rows, turn) = reader.get_or_init(Reader::new).page(&picture);
                Some(Read { scale, turn, hidden, rows })
            }
        };
        replace(&place, kept(&made).as_bytes()).unwrap_or_else(|e| unwritten(&folder, &e));
        let new = made.is_some();
        (made, new)
    };
    let together = if roomy() { (rayon::current_num_threads() / 4).clamp(1, 4) } else { 1 };
    let mut done = 0;
    for group in chosen.chunks(together) {
        let read: Vec<(Option<Read>, bool)> = group.par_iter().map(|&number| work(number)).collect();
        done += group.len();
        let new = read.iter().filter(|r| r.1).count();
        for (&number, (read, _)) in group.iter().zip(read) {
            match read {
                Some(read) => {
                    layers.insert(number, Layer { corner: Corner::new(&pages[number], read.scale, read.turn), rows: read.rows, hidden: read.hidden });
                }
                None => typed += 1,
            }
        }
        if new > 0 {
            fresh += new;
            let left = chosen.len() - done;
            let wait = began.elapsed().as_secs_f64() / fresh as f64 * left as f64;
            let (page, minutes) = (group[group.len() - 1] + 1, (wait / 60.0).round());
            let time = if wait > 90.0 && fresh > 8 { words!("، الوقت الباقي بالدقائق نحو {minutes}", ", about {minutes} minutes") } else { String::new() };
            say(words!("الصفحة {page}، والباقي {left}{time}", "page {page}, {left} left{time}"));
        } else if fresh == 0 {
            began = Instant::now();
        }
    }
    if typed > 0 {
        say(words!("صفحات فيها نص من قبل وتبقى كما هي: {typed}", "pages that already have text and stay as they are: {typed}"));
    }
    if layers.is_empty() {
        let _ = fs::remove_dir_all(&folder);
        stop(words!("لا شيء أقرؤه، فلم أصنع ملفا جديدا", "nothing to read, no new file was made"));
    }
    let made = paper::write(bytes, &layers).unwrap_or_else(|e| stop(words!("تعذرت إضافة النص إلى {named}: {e}", "cannot add the text to {named}: {e}")));
    let written: Vec<String> = layers
        .iter()
        .map(|(number, layer)| {
            let lines: Vec<String> = layer.rows.iter().map(|row| row.words.iter().map(|w| format!("{}{}", w.text, if w.doubt && !given.plain { DOUBT } else { "" })).collect::<Vec<_>>().join(" ")).collect();
            format!("[صفحة {}]\n{}", number + 1, lines.join("\n"))
        })
        .collect();
    for (place, data) in [(&target, &made[..]), (&text, (written.join("\n\n") + "\n").as_bytes())] {
        replace(place, data).unwrap_or_else(|e| unwritten(place, &e));
    }
    let (first, second) = (target.display(), text.display());
    say(words!("كتبت {first} و {second}", "wrote {first} and {second}"));
    let share = |rows: &[Row]| rows.iter().flat_map(|r| &r.words).fold((0, 0), |s, w| (s.0 + 1, s.1 + w.doubt as usize));
    let (words, doubts) = layers.values().map(|l| share(&l.rows)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    if words > 0 {
        let marked = if given.plain { String::new() } else { words!("، وبعد كل منها {DOUBT} في ملف النص", ", each marked {DOUBT} in the text file") };
        say(words!("الكلمات {words}، والمشكوك فيها {doubts}{marked}", "{words} words, {doubts} doubtful{marked}"));
    }
    let poor: Vec<String> = layers.iter().filter(|(_, l)| matches!(share(&l.rows), (w, d) if w > 15 && d as f64 > 0.4 * w as f64)).map(|(n, _)| (n + 1).to_string()).collect();
    if !poor.is_empty() {
        let poor = poor.join(", ");
        say(words!("صفحات أكثرها مشكوك فيه، ولعلها بخط اليد أو صورتها ضعيفة: {poor}", "mostly doubtful, perhaps handwriting or a poor picture: {poor}"));
    }
    let _ = fs::remove_dir_all(&folder);
}
