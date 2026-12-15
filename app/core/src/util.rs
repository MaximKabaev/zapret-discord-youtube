use std::path::Path;

/// Read a text file: handles UTF-8 (with/without BOM) and UTF-16 LE (PowerShell 5 default).
pub fn read_text(p: &Path) -> Option<String> {
    let b = std::fs::read(p).ok()?;
    Some(decode(&b))
}

pub fn decode(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFF && b[1] == 0xFE {
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    String::from_utf8_lossy(b).into_owned()
}

/// Write via temp file + rename so a crash never leaves a half-written list.
pub fn write_text(p: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = p.with_extension("app-tmp");
    std::fs::write(&tmp, text.as_bytes())?;
    std::fs::rename(&tmp, p)
}

pub fn now_iso() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Non-empty, non-comment lines, trimmed.
pub fn data_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
}
