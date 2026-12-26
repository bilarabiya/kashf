use std::env;
use std::io::{Error, ErrorKind};
use std::sync::OnceLock;

pub fn arabic() -> bool {
    static HELD: OnceLock<bool> = OnceLock::new();
    *HELD.get_or_init(|| {
        let set = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|name| env::var(name).ok()).find(|value| !value.is_empty());
        set.is_some_and(|value| value.split(['_', '.', '@']).next() == Some("ar"))
    })
}

#[macro_export]
macro_rules! words {
    ($arabic:literal, $english:literal) => {
        if $crate::messages::arabic() {
            format!($arabic)
        } else {
            format!($english)
        }
    };
}

pub fn reason(error: &Error) -> String {
    let known = match error.kind() {
        ErrorKind::NotFound => "لا يوجد ملف أو مجلد بهذا الاسم",
        ErrorKind::PermissionDenied => "لا إذن لك بذلك",
        ErrorKind::IsADirectory => "هذا مجلد لا ملف",
        ErrorKind::NotADirectory => "في المسار ملف مكان مجلد",
        ErrorKind::StorageFull => "امتلأ القرص",
        ErrorKind::ReadOnlyFilesystem => "القرص للقراءة فقط",
        _ => "",
    };
    if arabic() && !known.is_empty() {
        return known.into();
    }
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or(&text).to_string()
}
