//! Download path, subtitle-language and yt-dlp parsing helpers.

pub(super) fn subtitle_language_from_url(url: &str) -> Option<&'static str> {
    let lower = url.to_lowercase();
    if lower.contains(".en.")
        || lower.contains("_en.")
        || lower.contains("/en/")
        || lower.contains("english")
    {
        Some("en")
    } else if lower.contains(".es.")
        || lower.contains("_es.")
        || lower.contains("/es/")
        || lower.contains("spanish")
    {
        Some("es")
    } else if lower.contains(".hi.")
        || lower.contains("_hi.")
        || lower.contains("/hi/")
        || lower.contains("hindi")
    {
        Some("hi")
    } else if lower.contains(".fr.")
        || lower.contains("_fr.")
        || lower.contains("/fr/")
        || lower.contains("french")
    {
        Some("fr")
    } else if lower.contains(".de.")
        || lower.contains("_de.")
        || lower.contains("/de/")
        || lower.contains("german")
    {
        Some("de")
    } else if lower.contains(".ar.")
        || lower.contains("_ar.")
        || lower.contains("/ar/")
        || lower.contains("arabic")
    {
        Some("ar")
    } else if lower.contains(".pt.")
        || lower.contains("_pt.")
        || lower.contains("/pt/")
        || lower.contains("portuguese")
    {
        Some("pt")
    } else if lower.contains(".ru.")
        || lower.contains("_ru.")
        || lower.contains("/ru/")
        || lower.contains("russian")
    {
        Some("ru")
    } else if lower.contains(".ja.")
        || lower.contains("_ja.")
        || lower.contains("/ja/")
        || lower.contains("japanese")
    {
        Some("ja")
    } else if lower.contains(".ko.")
        || lower.contains("_ko.")
        || lower.contains("/ko/")
        || lower.contains("korean")
    {
        Some("ko")
    } else if lower.contains(".zh.")
        || lower.contains("_zh.")
        || lower.contains("/zh/")
        || lower.contains("chinese")
    {
        Some("zh")
    } else if lower.contains(".it.")
        || lower.contains("_it.")
        || lower.contains("/it/")
        || lower.contains("italian")
    {
        Some("it")
    } else if lower.contains(".bn.")
        || lower.contains("_bn.")
        || lower.contains("/bn/")
        || lower.contains("bengali")
    {
        Some("bn")
    } else {
        None
    }
}

pub(super) fn is_media_already_downloaded(target_dir: &std::path::Path, base_name: &str) -> bool {
    let extensions = ["mp4", "mkv", "webm", "ts"];
    for ext in extensions {
        let final_file = target_dir.join(format!("{base_name}.{ext}"));
        if final_file.exists() {
            let part_json = target_dir.join(format!("{base_name}.{ext}.part.json"));
            let part_file = target_dir.join(format!("{base_name}.{ext}.part"));
            let part_0 = target_dir.join(format!("{base_name}.{ext}.part.0"));
            if !part_json.exists() && !part_file.exists() && !part_0.exists() {
                if let Ok(metadata) = std::fs::metadata(&final_file) {
                    if metadata.len() > 1024 * 1024 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub(super) fn normalize_unc(p: std::path::PathBuf) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return std::path::PathBuf::from(stripped);
        }
    }
    p
}

pub(super) async fn prepare_target_dir(
    base_dir: &std::path::Path,
    target_dir: &std::path::Path,
) -> Result<(), String> {
    tokio::fs::create_dir_all(target_dir)
        .await
        .map_err(|error| format!("Cannot create download directory: {error}"))?;

    let resolved_base = match tokio::fs::canonicalize(base_dir).await {
        Ok(p) => normalize_unc(p),
        Err(_) => normalize_unc(base_dir.to_path_buf()),
    };
    let resolved_dest = match tokio::fs::canonicalize(target_dir).await {
        Ok(p) => normalize_unc(p),
        Err(error) => return Err(format!("Invalid download destination path: {error}")),
    };
    if !resolved_dest.starts_with(&resolved_base) {
        return Err(
            "Download blocked: destination path is outside download directory.".to_string(),
        );
    }
    Ok(())
}
pub fn clean_ytdlp_error(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("ERROR:").trim();
    let stripped = if let Some(rest) = trimmed.strip_prefix('[')
        && let Some((_, after_bracket)) = rest.split_once(']')
    {
        let after = after_bracket.trim();
        if let Some((_, msg)) = after.split_once(": ") {
            msg.trim()
        } else {
            after
        }
    } else {
        trimmed
    };
    let lower = stripped.to_ascii_lowercase();
    if lower.contains("http error 403") || lower.contains("403: forbidden") {
        return "Server refused download (HTTP 403).".to_string();
    }
    if lower.contains("http error 404") || lower.contains("404: not found") {
        return "Stream file not found (HTTP 404).".to_string();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "Connection timed out.".to_string();
    }
    if lower.contains("ffmpeg") || lower.contains("ffprobe") {
        return "Missing ffmpeg for DASH stream muxing.".to_string();
    }
    stripped.chars().take(64).collect()
}

pub fn parse_ytdlp_progress(line: &str) -> Option<(f64, String)> {
    if !line.contains("[download]") || line.contains("Destination:") {
        return None;
    }
    let trimmed = line.split("[download]").nth(1)?.trim();
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }

    let pct_str = words.iter().find(|w| w.ends_with('%'))?;
    let pct: f64 = pct_str.trim_end_matches('%').parse().ok()?;

    if trimmed.contains(" in ") {
        let size = words
            .iter()
            .position(|&w| w == "of")
            .and_then(|idx| words.get(idx + 1))
            .copied()
            .unwrap_or("");
        let duration = words
            .iter()
            .position(|&w| w == "in")
            .and_then(|idx| words.get(idx + 1))
            .copied()
            .unwrap_or("");
        if !size.is_empty() && !duration.is_empty() {
            return Some((pct, format!("{size} in {duration}")));
        }
    }

    let mut size_parts = Vec::new();
    let mut speed = "";
    let mut eta = "";

    if let Some(of_idx) = words.iter().position(|&w| w == "of") {
        let at_idx = words
            .iter()
            .skip(of_idx + 1)
            .position(|&w| w == "at")
            .map(|rel| of_idx + 1 + rel)
            .unwrap_or(words.len());
        for &w in &words[of_idx + 1..at_idx] {
            let clean = w.trim_matches('~').trim();
            if !clean.is_empty() {
                size_parts.push(clean);
            }
        }
    }

    if let Some(at_idx) = words.iter().position(|&w| w == "at") {
        if let Some(&s) = words.get(at_idx + 1) {
            speed = s;
        }
    }

    if let Some(eta_idx) = words.iter().position(|&w| w == "ETA") {
        if let Some(&e) = words.get(eta_idx + 1) {
            let clean_eta = e.trim_end_matches(['(', ')', ',']);
            if !clean_eta.eq_ignore_ascii_case("unknown") {
                eta = clean_eta;
            }
        }
    }

    let size = size_parts.join(" ");
    let mut parts = Vec::new();
    if !size.is_empty() {
        parts.push(size);
    }
    if !speed.is_empty() {
        parts.push(speed.to_string());
    }
    if !eta.is_empty() {
        parts.push(format!("ETA {eta}"));
    }

    let status = if parts.is_empty() {
        trimmed.to_string()
    } else {
        parts.join(" | ")
    };

    Some((pct, status))
}
