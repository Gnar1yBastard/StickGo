//! Russian text for numbers, sizes and times.

use std::path::Path;

/// `plural(2, "файл", "файла", "файлов")` is "файла".
pub fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match (n % 10, n % 100) {
        (_, 11..=14) => many,
        (1, _) => one,
        (2..=4, _) => few,
        _ => many,
    }
}

pub fn count(n: usize, one: &str, few: &str, many: &str) -> String {
    format!("{n} {}", plural(n, one, few, many))
}

fn decimal(value: f64, places: usize) -> String {
    format!("{value:.places$}").replace('.', ",")
}

/// "×4,2"; two decimals close to 1 so a slight speed-up never reads as "×1,0".
pub fn speed(factor: f64) -> String {
    let places = if factor < 1.05 { 2 } else { 1 };
    let shown = if factor < 1.01 { 1.01 } else { factor };
    format!("×{}", decimal(shown, places))
}

/// Limits are counted in units of 1024, so sizes are too.
pub fn bytes(n: u64) -> String {
    let kib = n as f64 / 1024.0;
    if kib < 1.0 {
        format!("{n} Б")
    } else if kib < 1024.0 {
        format!("{} КБ", kib.ceil())
    } else {
        format!("{} МБ", decimal(kib / 1024.0, 1))
    }
}

pub fn duration(seconds: f64) -> String {
    if seconds < 59.95 {
        format!("{} с", decimal(seconds, 1))
    } else {
        let total = seconds.round() as u64;
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// The path with the home folder written as `~`.
pub fn short_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Cuts the middle out, keeping more of the end, where the folder name is.
pub fn middle_ellipsis(text: &str, max_chars: usize) -> String {
    let length = text.chars().count();
    if length <= max_chars || max_chars < 5 {
        return text.to_string();
    }
    let head = (max_chars - 1) / 3;
    let tail = max_chars - 1 - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(length - tail).collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_plurals() {
        let file = |n| count(n, "файл", "файла", "файлов");
        assert_eq!(file(1), "1 файл");
        assert_eq!(file(3), "3 файла");
        assert_eq!(file(5), "5 файлов");
        assert_eq!(file(11), "11 файлов");
        assert_eq!(file(12), "12 файлов");
        assert_eq!(file(21), "21 файл");
        assert_eq!(file(1012), "1012 файлов");
    }

    #[test]
    fn numbers() {
        assert_eq!(speed(4.2), "×4,2");
        assert_eq!(speed(1.02), "×1,02");
        assert_eq!(speed(1.001), "×1,01");
        assert_eq!(bytes(900), "900 Б");
        assert_eq!(bytes(256 * 1024), "256 КБ");
        assert_eq!(bytes(3 * 1024 * 1024 / 2), "1,5 МБ");
        assert_eq!(duration(2.44), "2,4 с");
        assert_eq!(duration(83.0), "1:23");
    }

    #[test]
    fn paths() {
        let home = Path::new("/Users/a");
        assert_eq!(short_path(Path::new("/Users/a/x/y"), Some(home)), "~/x/y");
        assert_eq!(short_path(home, Some(home)), "~");
        assert_eq!(short_path(Path::new("/tmp/y"), Some(home)), "/tmp/y");
        assert_eq!(middle_ellipsis("abcdefghij", 7), "ab…ghij");
        assert_eq!(middle_ellipsis("abc", 7), "abc");
    }
}
