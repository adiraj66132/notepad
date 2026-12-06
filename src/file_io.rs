use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use encoding_rs::{UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1252};

use crate::document::{EncodingSpec, Eol};

/// Files larger than this get a warning before being opened.
pub const LARGE_FILE_LIMIT: u64 = 20 * 1024 * 1024;

/// How many bytes we sniff when checking for binary content.
const SNIFF_BYTES: usize = 8 * 1024;

pub struct LoadedFile {
    pub text: String,
    pub encoding: EncodingSpec,
    pub eol: Eol,
}

pub struct SaveOutcome {
    /// True if the target encoding could not represent some characters.
    pub lossy: bool,
}

pub fn load(path: &Path) -> Result<LoadedFile, String> {
    let bytes = fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let (decoded, encoding) = decode(&bytes);
    let eol = Eol::detect(&decoded);
    let text = Eol::normalize(&decoded);
    Ok(LoadedFile {
        text,
        encoding,
        eol,
    })
}

pub fn save(
    path: &Path,
    text: &str,
    encoding: EncodingSpec,
    eol: Eol,
) -> Result<SaveOutcome, String> {
    let text_with_eol = eol.apply(text);
    let (bytes, had_errors) = encode_text(&text_with_eol, encoding);

    write_atomic(path, &bytes).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(SaveOutcome { lossy: had_errors })
}

/// Encodes text for disk. `encoding_rs` has no UTF-16 encoders, so UTF-16 is
/// written directly from Rust's UTF-16 code units.
fn encode_text(text: &str, encoding: EncodingSpec) -> (Vec<u8>, bool) {
    match encoding.encoding.name() {
        "UTF-16LE" => {
            let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
            if encoding.bom {
                bytes.extend_from_slice(&[0xFF, 0xFE]);
            }
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            (bytes, false)
        }
        "UTF-16BE" => {
            let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
            if encoding.bom {
                bytes.extend_from_slice(&[0xFE, 0xFF]);
            }
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&unit.to_be_bytes());
            }
            (bytes, false)
        }
        _ => {
            let (encoded, _, had_errors) = encoding.encoding.encode(text);
            let mut bytes = Vec::with_capacity(encoded.len() + 3);
            if encoding.bom && encoding.encoding == UTF_8 {
                bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            bytes.extend_from_slice(&encoded);
            (bytes, had_errors)
        }
    }
}

/// Returns true if the first few kilobytes of the file look like binary data.
/// UTF-16 files (which contain NUL bytes) are recognized by their BOM and not
/// reported as binary.
pub fn is_probably_binary(path: &Path) -> Result<bool, String> {
    let mut file =
        fs::File::open(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let mut buf = vec![0u8; SNIFF_BYTES];
    let read = file
        .read(&mut buf)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    buf.truncate(read);

    if has_bom(&buf) {
        return Ok(false);
    }
    Ok(buf.contains(&0))
}

pub fn decode(bytes: &[u8]) -> (String, EncodingSpec) {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let (text, _, _) = UTF_8.decode(&bytes[3..]);
        return (
            text.into_owned(),
            EncodingSpec {
                encoding: UTF_8,
                bom: true,
            },
        );
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (text, _, _) = UTF_16LE.decode(&bytes[2..]);
        return (
            text.into_owned(),
            EncodingSpec {
                encoding: UTF_16LE,
                bom: true,
            },
        );
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (text, _, _) = UTF_16BE.decode(&bytes[2..]);
        return (
            text.into_owned(),
            EncodingSpec {
                encoding: UTF_16BE,
                bom: true,
            },
        );
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        return (
            text.to_owned(),
            EncodingSpec {
                encoding: UTF_8,
                bom: false,
            },
        );
    }

    // No BOM and not valid UTF-8: guess the legacy encoding (usually Windows-1252).
    let mut detector =
        chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let guessed = detector.guess(None, chardetng::Utf8Detection::Allow);
    let encoding = if guessed == UTF_16LE || guessed == UTF_16BE {
        WINDOWS_1252
    } else if guessed == UTF_8 {
        // The bytes are not valid UTF-8, so this guess cannot be right.
        WINDOWS_1252
    } else {
        guessed
    };
    let (text, _, _) = encoding.decode(bytes);
    (
        text.into_owned(),
        EncodingSpec {
            encoding,
            bom: false,
        },
    )
}

fn has_bom(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xEF, 0xBB, 0xBF])
        || bytes.starts_with(&[0xFF, 0xFE])
        || bytes.starts_with(&[0xFE, 0xFF])
}

/// Writes to a temporary file in the same directory, then renames it over the
/// target, so an interrupted save cannot truncate the original file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let file_name = path.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid file name")
    })?;

    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(".tmp~");
    let tmp_path = path.with_file_name(tmp_name);

    {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

/// Ensures a path has an extension. Used by Save As.
pub fn with_default_extension(path: PathBuf, extension: &str) -> PathBuf {
    if path.extension().is_none() && !extension.is_empty() {
        path.with_extension(extension)
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("notepad-test-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn utf8_round_trip_preserves_crlf() {
        let dir = temp_dir();
        let path = dir.join("a.txt");
        let original = "line one\r\nline two\r\n";
        fs::write(&path, original).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.text, "line one\nline two\n");
        assert_eq!(loaded.eol, Eol::Crlf);
        assert_eq!(loaded.encoding.encoding, UTF_8);
        assert!(!loaded.encoding.bom);

        let mut doc = Document::new();
        doc.set_loaded(path.clone(), loaded.text, loaded.encoding, loaded.eol);
        save(&path, &doc.text, doc.encoding, doc.eol).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn utf8_bom_is_kept() {
        let dir = temp_dir();
        let path = dir.join("bom.txt");
        let bytes = [&[0xEF, 0xBB, 0xBF][..], b"hello"].concat();
        fs::write(&path, &bytes).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.text, "hello");
        assert!(loaded.encoding.bom);
        save(&path, &loaded.text, loaded.encoding, loaded.eol).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn utf16_le_is_kept() {
        let dir = temp_dir();
        let path = dir.join("wide.txt");
        let text = "wide ✓ text\r\nsecond";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&path, &bytes).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.text, "wide ✓ text\nsecond");
        assert_eq!(loaded.eol, Eol::Crlf);
        assert_eq!(loaded.encoding.encoding, UTF_16LE);

        save(&path, &loaded.text, loaded.encoding, loaded.eol).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_encoding_is_detected_and_kept() {
        let dir = temp_dir();
        let path = dir.join("legacy.txt");
        // "café" in Windows-1252: 0xE9 is invalid UTF-8.
        fs::write(&path, [b'c', b'a', b'f', 0xE9]).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.text, "café");
        assert!(!loaded.encoding.bom);
        assert_eq!(loaded.encoding.encoding, WINDOWS_1252);

        save(&path, &loaded.text, loaded.encoding, loaded.eol).unwrap();
        assert_eq!(fs::read(&path).unwrap(), [b'c', b'a', b'f', 0xE9]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_save_replaces_existing_file() {
        let dir = temp_dir();
        let path = dir.join("replace.txt");
        fs::write(&path, "old").unwrap();
        save(&path, "new", EncodingSpec::utf8(), Eol::Lf).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn binary_sniffing() {
        let dir = temp_dir();
        let binary = dir.join("bin.dat");
        fs::write(&binary, [0u8, 1, 2, 3]).unwrap();
        assert!(is_probably_binary(&binary).unwrap());

        let utf16 = dir.join("u16.txt");
        fs::write(&utf16, [0xFF, 0xFE, b'h', 0, b'i', 0]).unwrap();
        assert!(!is_probably_binary(&utf16).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_extension_is_added() {
        assert_eq!(
            with_default_extension(PathBuf::from("C:/x/note"), "txt"),
            PathBuf::from("C:/x/note.txt")
        );
        assert_eq!(
            with_default_extension(PathBuf::from("C:/x/note.md"), "txt"),
            PathBuf::from("C:/x/note.md")
        );
    }
}
