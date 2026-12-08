use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::json;
use tiny_http::{Request, Response};

use crate::{fail, header, headers, ok_json, query, App, Reply};

/// Reduce a client-supplied name to a plain file name that is safe on Windows too.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let cleaned = cleaned.trim_matches(&['.', ' '][..]);
    if cleaned.is_empty() {
        return "file".into();
    }
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem[3..].bytes().all(|b| b.is_ascii_digit()));
    if reserved {
        format!("_{cleaned}")
    } else {
        cleaned.to_string()
    }
}

/// First unused path: name.ext, name (1).ext, ...
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = match p.extension().and_then(|s| s.to_str()) {
        Some(e) => format!(".{e}"),
        None => String::new(),
    };
    (0..)
        .map(|i| {
            if i == 0 {
                dir.join(name)
            } else {
                dir.join(format!("{stem} ({i}){ext}"))
            }
        })
        .find(|c| !c.exists())
        .unwrap()
}

pub fn list(app: &App) -> Reply {
    let files: Vec<_> = match fs::read_dir(&app.outbox) {
        Ok(entries) => entries
            .flatten()
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                if !meta.is_file() {
                    return None;
                }
                Some(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "size": meta.len()
                }))
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    ok_json(json!(files))
}

pub fn download(app: &App, url: &str) -> Reply {
    let Some(name) = query(url, "name") else {
        return fail(400, "missing name");
    };
    // only exact names that exist directly inside the send folder
    if name.is_empty() || name.contains(['/', '\\']) || name == ".." {
        return fail(400, "bad name");
    }
    let path = app.outbox.join(&name);
    let Ok(file) = File::open(&path) else {
        return fail(404, "not found");
    };
    let Ok(meta) = file.metadata() else {
        return fail(404, "not found");
    };
    if !meta.is_file() {
        return fail(404, "not found");
    }
    let encoded = utf8_percent_encode(&name, NON_ALPHANUMERIC);
    let disposition = format!("attachment; filename*=UTF-8''{encoded}");
    let mut response_headers = headers("application/octet-stream");
    response_headers.push(header("Content-Disposition", &disposition));
    Response::new(
        200.into(),
        response_headers,
        Box::new(file) as Box<dyn Read + Send>,
        Some(meta.len() as usize),
        None,
    )
}

/// Streams the request body straight to disk, so a 4 GB video costs no extra RAM.
pub fn upload(app: &App, req: &mut Request, url: &str) -> Reply {
    let Some(expected) = req.body_length() else {
        return fail(411, "length required");
    };
    let name = safe_name(&query(url, "name").unwrap_or_default());

    let mut n = 0;
    let (part, mut file) = loop {
        let part = app
            .inbox
            .join(format!(".upload-{}-{n}.part", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(f) => break (part, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(_) => return fail(500, "cannot write to received folder"),
        }
    };
    let copied = std::io::copy(req.as_reader(), &mut file);
    drop(file);
    if !matches!(copied, Ok(c) if c == expected as u64) {
        let _ = fs::remove_file(&part);
        return fail(400, "transfer interrupted");
    }
    let dest = free_path(&app.inbox, &name);
    if fs::rename(&part, &dest).is_err() {
        let _ = fs::remove_file(&part);
        return fail(500, "could not save file");
    }
    ok_json(json!({ "saved": dest.file_name().map(|f| f.to_string_lossy().into_owned()) }))
}

#[cfg(test)]
mod tests {
    use super::{free_path, safe_name};
    use std::fs;

    #[test]
    fn names_cannot_escape_the_folder() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("..\\..\\boot.ini"), "boot.ini");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("a:b?.mp4"), "a_b_.mp4");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("COM7.log"), "_COM7.log");
        assert_eq!(safe_name("फोटो.jpg"), "फोटो.jpg");
    }

    #[test]
    fn free_path_numbers_collisions() {
        let dir = std::env::temp_dir().join(format!("forwardclash-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("video.mp4"), b"x").unwrap();
        fs::write(dir.join("video (1).mp4"), b"x").unwrap();
        assert_eq!(
            free_path(&dir, "video.mp4").file_name().unwrap(),
            "video (2).mp4"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
