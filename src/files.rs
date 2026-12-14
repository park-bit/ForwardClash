use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::json;
use tiny_http::{Request, Response};

use crate::{fail, header, header_val, headers, ok_json, platform, query, read_json, App, Reply};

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

/// Sanitizes an optional relative subpath (`dir/sub/file.txt`) into safe path segments.
pub fn safe_rel_path(rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for seg in rel.split(['/', '\\']).take(10) {
        let s = seg.trim();
        if s.is_empty() || s == "." || s == ".." {
            continue;
        }
        out.push(safe_name(s));
    }
    if out.as_os_str().is_empty() {
        out.push("file");
    }
    out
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

fn list_dir_files(root: &Path, rel: &Path, depth: usize, out: &mut Vec<serde_json::Value>) {
    if depth > 4 || out.len() >= 400 {
        return;
    }
    let Ok(entries) = fs::read_dir(root.join(rel)) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let child_rel = if rel.as_os_str().is_empty() {
            PathBuf::from(&name)
        } else {
            rel.join(&name)
        };
        if meta.is_dir() {
            list_dir_files(root, &child_rel, depth + 1, out);
        } else if meta.is_file() {
            let rel_str = child_rel.to_string_lossy().replace('\\', "/");
            out.push(json!({
                "name": rel_str,
                "size": meta.len(),
            }));
        }
    }
}

pub fn list(app: &App) -> Reply {
    let mut files = Vec::new();
    list_dir_files(&app.outbox, Path::new(""), 0, &mut files);
    ok_json(json!(files))
}

pub fn list_all(app: &App) -> Reply {
    let mut outbox = Vec::new();
    let mut inbox = Vec::new();
    list_dir_files(&app.outbox, Path::new(""), 0, &mut outbox);
    list_dir_files(&app.inbox, Path::new(""), 0, &mut inbox);
    ok_json(json!({
        "outbox": outbox,
        "inbox": inbox,
        "outboxDir": app.outbox.to_string_lossy(),
        "inboxDir": app.inbox.to_string_lossy(),
        "localSend": app.localsend.list(),
    }))
}

pub fn download(app: &App, url: &str) -> Reply {
    let Some(name) = query(url, "name") else {
        return fail(400, "missing name");
    };
    let box_kind = query(url, "box").unwrap_or_default();
    let base_dir = if box_kind == "inbox" {
        &app.inbox
    } else {
        &app.outbox
    };
    let rel = safe_rel_path(&name);
    let path = base_dir.join(&rel);
    stream_file_download(&path, &rel.to_string_lossy())
}

fn stream_file_download(path: &Path, display_name: &str) -> Reply {
    let Ok(file) = File::open(path) else {
        return fail(404, "not found");
    };
    let Ok(meta) = file.metadata() else {
        return fail(404, "not found");
    };
    if !meta.is_file() {
        return fail(404, "not found");
    }
    let clean_name = display_name.rsplit(['/', '\\']).next().unwrap_or("file");
    let encoded = utf8_percent_encode(clean_name, NON_ALPHANUMERIC);
    let disposition = format!("attachment; filename*=UTF-8''{encoded}");
    let content_type = if clean_name.to_ascii_lowercase().ends_with(".m4a") {
        "audio/mp4"
    } else if clean_name.to_ascii_lowercase().ends_with(".wav") {
        "audio/wav"
    } else if clean_name.to_ascii_lowercase().ends_with(".png") {
        "image/png"
    } else if clean_name.to_ascii_lowercase().ends_with(".jpg")
        || clean_name.to_ascii_lowercase().ends_with(".jpeg")
    {
        "image/jpeg"
    } else {
        "application/octet-stream"
    };
    let mut response_headers = headers(content_type);
    response_headers.push(header("Content-Disposition", &disposition));
    Response::new(
        200.into(),
        response_headers,
        Box::new(file) as Box<dyn Read + Send>,
        Some(meta.len() as usize),
        None,
    )
}

static ACTIVE_PARTS: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

struct ActivePart(PathBuf);

impl ActivePart {
    fn claim(path: &Path) -> Option<Self> {
        let mut active = ACTIVE_PARTS.lock().unwrap_or_else(|e| e.into_inner());
        active
            .insert(path.to_owned())
            .then(|| Self(path.to_owned()))
    }
}

impl Drop for ActivePart {
    fn drop(&mut self) {
        ACTIVE_PARTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

fn append_chunk(
    file: &mut File,
    offset: u64,
    expected: u64,
    body: &mut impl Read,
) -> Result<(), (u16, &'static str)> {
    let end = file
        .seek(SeekFrom::End(0))
        .map_err(|_| (500, "cannot read transfer position"))?;
    if end != offset {
        return Err((409, "offset differs from saved length"));
    }
    if !matches!(std::io::copy(body, file), Ok(n) if n == expected) {
        file.set_len(offset)
            .map_err(|_| (500, "cannot restore transfer position"))?;
        return Err((400, "transfer interrupted"));
    }
    Ok(())
}

/// Streams the request body straight to disk, supporting optional resume offset and subfolders.
pub fn upload(app: &App, req: &mut Request, url: &str) -> Reply {
    let Some(expected) = req.body_length() else {
        return fail(411, "length required");
    };
    let source = header_val(req, "X-Device-Name").unwrap_or_else(|| "Phone".into());
    let raw_name = query(url, "name").unwrap_or_default();
    let rel_dir = query(url, "dir").unwrap_or_default();
    let offset = match query(url, "offset").map(|s| s.parse::<u64>()).transpose() {
        Ok(value) => value.unwrap_or(0),
        Err(_) => return fail(400, "invalid resume offset"),
    };
    let upload_id = query(url, "id").unwrap_or_default();
    let is_final = match query(url, "final").map(|s| s.parse::<bool>()).transpose() {
        Ok(value) => value.unwrap_or(true),
        Err(_) => return fail(400, "invalid final flag"),
    };
    if upload_id.is_empty() && (offset > 0 || !is_final) {
        return fail(400, "missing resume session id");
    }

    let name = safe_name(&raw_name);
    let root_dir = if query(url, "box").as_deref() == Some("outbox") {
        &app.outbox
    } else {
        &app.inbox
    };
    let target_dir = if rel_dir.is_empty() {
        root_dir.clone()
    } else {
        root_dir.join(safe_rel_path(&rel_dir))
    };
    let _ = fs::create_dir_all(&target_dir);

    let _session;
    let (part, mut file) = if !upload_id.is_empty() {
        let part = target_dir.join(format!(".upload-{}.part", safe_name(&upload_id)));
        _session = match ActivePart::claim(&part) {
            Some(claim) => claim,
            None => return fail(409, "upload in progress"),
        };
        match OpenOptions::new()
            .write(true)
            .create(offset == 0)
            .truncate(offset == 0)
            .open(&part)
        {
            Ok(f) => (part, f),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return fail(404, "resume session not found")
            }
            Err(_) => return fail(500, "cannot write to received folder"),
        }
    } else {
        let mut n = 0;
        loop {
            let part = target_dir.join(format!(".incoming-{}-{n}.part", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&part) {
                Ok(f) => break (part, f),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(_) => return fail(500, "cannot write to received folder"),
            }
        }
    };

    let copied = append_chunk(&mut file, offset, expected as u64, &mut req.as_reader());
    drop(file);
    if let Err((code, message)) = copied {
        if upload_id.is_empty() {
            let _ = fs::remove_file(&part);
        }
        return fail(code, message);
    }

    if !is_final {
        let len = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        return ok_json(json!({ "partial": true, "written": len }));
    }

    let dest = free_path(&target_dir, &name);
    let prefs = app.state.prefs();
    let backup = if query(url, "backup").as_deref() == Some("1")
        && !prefs.photo_backup_dir.is_empty()
    {
        let month = Path::new(&prefs.photo_backup_dir).join(month_bucket(crate::state::now_unix()));
        match copy_backup(&part, &month, &name) {
            Ok(saved) => Some(saved),
            Err(_) => {
                if upload_id.is_empty() {
                    let _ = fs::remove_file(&part);
                }
                return fail(500, "could not save to photo backup folder");
            }
        }
    } else {
        None
    };
    if fs::rename(&part, &dest).is_err() {
        if let Some(path) = backup {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_file(&part);
        return fail(500, "could not save file");
    }

    let saved_name = dest
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.clone());
    let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    app.state.add_timeline(
        "file",
        &source,
        &saved_name,
        &format!("Saved to inbox ({size} B)"),
        &dest.to_string_lossy(),
    );

    if prefs.copy_received_files && size <= 25 * 1024 * 1024 {
        let _ = platform::write_file_drops(std::slice::from_ref(&dest));
    }

    ok_json(json!({ "saved": saved_name, "size": size }))
}

fn copy_backup(source: &Path, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut input = File::open(source)?;
    loop {
        let path = free_path(dir, name);
        let mut output = match File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        if let Err(e) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
            drop(output);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        return Ok(path);
    }
}

/// Receives uploaded Continuity Camera / Scanner photos into Pictures + inbox, copying PNG to PC clipboard if desired.
pub fn upload_camera(app: &App, req: &mut Request, url: &str) -> Reply {
    let source = header_val(req, "X-Device-Name").unwrap_or_else(|| "Phone".into());
    let mode = query(url, "mode").unwrap_or_else(|| "photo".into());
    let copy_clip = query(url, "clip").as_deref() != Some("0");
    let raw_name = query(url, "name").unwrap_or_else(|| format!("{mode}.jpg"));
    let name = safe_name(&raw_name);
    let dir = app.inbox.join("Camera");
    let _ = fs::create_dir_all(&dir);
    let dest = free_path(&dir, &name);

    let mut bytes = Vec::new();
    if req
        .as_reader()
        .take(32 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.is_empty()
    {
        return fail(400, "empty capture");
    }
    if fs::write(&dest, &bytes).is_err() {
        return fail(500, "cannot save capture");
    }
    let saved = dest
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or(name);
    let rel = format!("Camera/{saved}");
    app.state
        .record_camera_capture(&saved, &source, &mode, &rel);
    app.state.add_timeline(
        "photo",
        &source,
        &saved,
        &format!("Continuity Camera ({mode})"),
        &dest.to_string_lossy(),
    );
    if copy_clip {
        let _ = platform::write_file_drops(std::slice::from_ref(&dest));
    }
    ok_json(json!({ "saved": rel, "mode": mode }))
}

/// Receives voice notes from phone recorder into inbox/VoiceNotes.
pub fn upload_voice(app: &App, req: &mut Request, url: &str) -> Reply {
    let source = header_val(req, "X-Device-Name").unwrap_or_else(|| "Phone".into());
    let duration_ms = query(url, "durationMs")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let raw_name = query(url, "name").unwrap_or_else(|| "voice-note.m4a".into());
    let name = safe_name(&raw_name);
    let dir = app.inbox.join("VoiceNotes");
    let _ = fs::create_dir_all(&dir);
    let dest = free_path(&dir, &name);

    let mut file = match File::create(&dest) {
        Ok(f) => f,
        Err(_) => return fail(500, "cannot save voice note"),
    };
    if std::io::copy(req.as_reader(), &mut file).is_err() {
        let _ = fs::remove_file(&dest);
        return fail(400, "voice upload failed");
    }
    let saved = dest
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or(name);
    let rel = format!("VoiceNotes/{saved}");
    app.state
        .record_voice_note(&saved, &source, duration_ms, &rel);
    app.state.add_timeline(
        "voice",
        &source,
        &saved,
        &format!("Voice recording ({}s)", duration_ms / 1000),
        &dest.to_string_lossy(),
    );
    ok_json(json!({ "saved": rel, "durationMs": duration_ms }))
}

pub fn stage_paths_to_outbox(app: &App, paths: &[PathBuf]) -> usize {
    let mut staged = 0usize;
    let _ = fs::create_dir_all(&app.outbox);
    for p in paths {
        staged += copy_into_outbox(p, &app.outbox, 0);
    }
    if staged > 0 {
        app.state.add_timeline(
            "file",
            "PC",
            &format!("Staged {staged} file(s) for phone"),
            &app.outbox.to_string_lossy(),
            "",
        );
    }
    staged
}

fn copy_into_outbox(src: &Path, dst_dir: &Path, depth: usize) -> usize {
    if depth > 6 {
        return 0;
    }
    let Ok(meta) = fs::metadata(src) else {
        return 0;
    };
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .map(safe_name)
        .unwrap_or_else(|| "item".into());
    if meta.is_file() {
        let dest = free_path(dst_dir, &name);
        if fs::copy(src, &dest).is_ok() {
            return 1;
        }
        return 0;
    }
    if meta.is_dir() {
        let sub = dst_dir.join(&name);
        if fs::create_dir_all(&sub).is_err() {
            return 0;
        }
        let mut count = 0;
        if let Ok(entries) = fs::read_dir(src) {
            for e in entries.flatten().take(500) {
                count += copy_into_outbox(&e.path(), &sub, depth + 1);
            }
        }
        return count;
    }
    0
}

pub fn stage_outbox(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(arr) = body["paths"].as_array() else {
        return fail(400, "missing paths array");
    };
    let paths: Vec<PathBuf> = arr
        .iter()
        .filter_map(|v| v.as_str())
        .map(PathBuf::from)
        .collect();
    let staged = stage_paths_to_outbox(app, &paths);
    ok_json(json!({ "staged": staged }))
}

pub fn delete_file(app: &App, req: &mut Request) -> Reply {
    let Some(body) = read_json(req) else {
        return fail(400, "expected JSON");
    };
    let Some(name) = body["name"].as_str() else {
        return fail(400, "missing name");
    };
    let box_kind = body["box"].as_str().unwrap_or("outbox");
    let root = if box_kind == "inbox" {
        &app.inbox
    } else {
        &app.outbox
    };
    let target = root.join(safe_rel_path(name));
    if fs::remove_file(&target).is_ok() {
        ok_json(json!({ "ok": true }))
    } else {
        fail(404, "file not found")
    }
}

pub fn browse_pc(app: &App, url: &str) -> Reply {
    if !app.state.prefs().allow_pc_files {
        return fail(
            403,
            "PC folder browsing is off. Enable 'Allow phone to browse PC files' in Settings.",
        );
    }
    let home = dirs::home_dir().unwrap_or_else(|| app.data_dir.clone());
    let req_path = query(url, "path").unwrap_or_default();
    let target = if req_path.trim().is_empty() {
        dirs::download_dir().unwrap_or_else(|| home.clone())
    } else {
        PathBuf::from(&req_path)
    };
    let Ok(canon_home) = fs::canonicalize(&home) else {
        return fail(500, "home directory unavailable");
    };
    let Ok(canon_target) = fs::canonicalize(&target) else {
        return fail(404, "folder not found");
    };
    if !canon_target.starts_with(&canon_home) {
        return fail(403, "access restricted to user home directory");
    }

    let mut entries = Vec::new();
    let Ok(read) = fs::read_dir(&canon_target) else {
        return fail(403, "cannot read directory");
    };
    for entry in read.flatten().take(400) {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        entries.push(json!({
            "name": name,
            "path": entry.path().to_string_lossy(),
            "isDir": meta.is_dir(),
            "size": if meta.is_file() { meta.len() } else { 0 },
        }));
    }
    entries.sort_by(|a, b| {
        let da = a["isDir"].as_bool().unwrap_or(false);
        let db = b["isDir"].as_bool().unwrap_or(false);
        let na = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        let nb = b["name"].as_str().unwrap_or("").to_ascii_lowercase();
        db.cmp(&da).then(na.cmp(&nb))
    });

    let parent = canon_target
        .parent()
        .filter(|p| p.starts_with(&canon_home))
        .map(|p| p.to_string_lossy().into_owned());
    ok_json(json!({
        "path": canon_target.to_string_lossy(),
        "parent": parent,
        "roots": [
            { "label": "Downloads", "path": dirs::download_dir().unwrap_or_else(|| canon_home.clone()).to_string_lossy() },
            { "label": "Documents", "path": dirs::document_dir().unwrap_or_else(|| canon_home.clone()).to_string_lossy() },
            { "label": "Desktop", "path": dirs::desktop_dir().unwrap_or_else(|| canon_home.clone()).to_string_lossy() },
            { "label": "Pictures", "path": dirs::picture_dir().unwrap_or_else(|| canon_home.clone()).to_string_lossy() },
        ],
        "entries": entries,
    }))
}

pub fn download_pc_file(app: &App, url: &str) -> Reply {
    if !app.state.prefs().allow_pc_files {
        return fail(403, "PC folder browsing is off");
    }
    let Some(req_path) = query(url, "path") else {
        return fail(400, "missing path");
    };
    let home = dirs::home_dir().unwrap_or_else(|| app.data_dir.clone());
    let Ok(canon_home) = fs::canonicalize(&home) else {
        return fail(500, "home directory unavailable");
    };
    let Ok(canon_target) = fs::canonicalize(PathBuf::from(&req_path)) else {
        return fail(404, "file not found");
    };
    if !canon_target.starts_with(&canon_home) {
        return fail(403, "access restricted to user home directory");
    }
    let display = canon_target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    stream_file_download(&canon_target, display)
}

fn month_bucket(unix_secs: u64) -> String {
    // Civil date approximation accurate across 1970-2099 without adding chrono.
    let days = (unix_secs / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}")
}

#[cfg(test)]
mod tests {
    use super::{append_chunk, copy_backup, free_path, month_bucket, safe_name, safe_rel_path};
    use std::fs;
    use std::path::Path;

    #[test]
    fn dated_backup_preserves_original_and_duplicate_names() {
        let root = std::env::temp_dir().join(format!("fc-backup-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("upload.part");
        fs::write(&source, b"first").unwrap();
        let month = root.join("2026-12");
        let first = copy_backup(&source, &month, "photo.jpg").unwrap();
        fs::write(&source, b"second").unwrap();
        let second = copy_backup(&source, &month, "photo.jpg").unwrap();
        assert_eq!(fs::read(first).unwrap(), b"first");
        assert_eq!(fs::read(second).unwrap(), b"second");
        assert!(copy_backup(&source, &source, "photo.jpg").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_chunk_can_resume_from_last_acknowledged_byte() {
        let path = std::env::temp_dir().join(format!("fc-resume-{}.part", std::process::id()));
        let mut file = fs::File::create(&path).unwrap();
        append_chunk(&mut file, 0, 3, &mut &b"abc"[..]).unwrap();
        for offset in [2, 4] {
            assert_eq!(
                append_chunk(&mut file, offset, 1, &mut &b"x"[..])
                    .unwrap_err()
                    .0,
                409
            );
        }
        assert_eq!(
            append_chunk(&mut file, 3, 3, &mut &b"d"[..]).unwrap_err().0,
            400
        );
        append_chunk(&mut file, 3, 3, &mut &b"def"[..]).unwrap();
        drop(file);
        assert_eq!(fs::read(&path).unwrap(), b"abcdef");
        fs::remove_file(path).unwrap();
    }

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
    fn rel_path_blocks_traversal() {
        let p = safe_rel_path("../../Photos/Camera/img.jpg");
        assert_eq!(p, Path::new("Photos").join("Camera").join("img.jpg"));
    }

    #[test]
    fn month_bucket_formats_yyyy_mm() {
        // 2026-12-12 UTC ~= 1797033600
        let ym = month_bucket(1_797_033_600);
        assert_eq!(ym.len(), 7);
        assert!(ym.starts_with("202"));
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
