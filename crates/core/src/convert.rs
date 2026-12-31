//! Full File Conversion format registry, safe output path allocation, and pure-Rust converters
//! (JSON/TOML/CSV/TSV, Markdown/HTML/TXT, Base64, LF/CRLF).
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileCategory {
    Image,
    Pdf,
    Data,
    Text,
    Audio,
    Video,
    Archive,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetFormat {
    Png,
    Jpg,
    Bmp,
    Tiff,
    Gif,
    Ico,
    Webp,
    Json,
    Toml,
    Csv,
    Html,
    Txt,
    Md,
    Zip,
    Mp4,
    Mkv,
    Webm,
    Mp3,
    Wav,
    Flac,
    Ogg,
}

impl TargetFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Gif => "gif",
            Self::Ico => "ico",
            Self::Webp => "webp",
            Self::Json => "json",
            Self::Toml => "toml",
            Self::Csv => "csv",
            Self::Html => "html",
            Self::Txt => "txt",
            Self::Md => "md",
            Self::Zip => "zip",
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
        }
    }

    pub fn needs_ffmpeg(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mkv | Self::Webm | Self::Mp3 | Self::Wav | Self::Flac | Self::Ogg | Self::Webp)
    }
}

pub fn category_of(path: &Path) -> FileCategory {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "gif" | "ico" | "webp" | "heic" => FileCategory::Image,
        "pdf" => FileCategory::Pdf,
        "json" | "toml" | "csv" | "tsv" => FileCategory::Data,
        "md" | "markdown" | "html" | "htm" | "txt" => FileCategory::Text,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "opus" | "aac" => FileCategory::Audio,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "wmv" => FileCategory::Video,
        "zip" | "tar" | "gz" | "7z" => FileCategory::Archive,
        _ => FileCategory::Unknown,
    }
}

/// Supported target formats for a given source file path (excludes identical extension).
pub fn targets_for(path: &Path) -> Vec<TargetFormat> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let list: &[TargetFormat] = match category_of(path) {
        FileCategory::Image => &[TargetFormat::Png, TargetFormat::Jpg, TargetFormat::Webp, TargetFormat::Bmp, TargetFormat::Ico, TargetFormat::Tiff, TargetFormat::Gif],
        FileCategory::Pdf => &[TargetFormat::Png, TargetFormat::Jpg],
        FileCategory::Data => &[TargetFormat::Json, TargetFormat::Toml, TargetFormat::Csv],
        FileCategory::Text => &[TargetFormat::Html, TargetFormat::Txt, TargetFormat::Md],
        FileCategory::Audio => &[TargetFormat::Mp3, TargetFormat::Wav, TargetFormat::Flac, TargetFormat::Ogg],
        FileCategory::Video => &[TargetFormat::Mp4, TargetFormat::Webm, TargetFormat::Mkv, TargetFormat::Gif, TargetFormat::Mp3, TargetFormat::Wav],
        FileCategory::Archive => &[TargetFormat::Zip],
        FileCategory::Unknown => &[TargetFormat::Zip],
    };
    list.iter().copied().filter(|t| t.ext() != ext && !(ext == "jpeg" && *t == TargetFormat::Jpg)).collect()
}

/// Allocate a non-destructive output path (`photo.png`, then `photo (2).png`, etc.).
pub fn unique_output_path(src: &Path, target: TargetFormat, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let ext = target.ext();
    let first = parent.join(format!("{stem}.{ext}"));
    if !exists(&first) {
        return first;
    }
    for n in 2..=999 {
        let candidate = parent.join(format!("{stem} ({n}).{ext}"));
        if !exists(&candidate) {
            return candidate;
        }
    }
    parent.join(format!("{stem}_converted.{ext}"))
}

/// Pure-Rust text/data conversion (`JSON <-> TOML`, `CSV -> JSON`, `MD -> HTML`, `HTML -> TXT`).
pub fn convert_text_data(input: &str, src_ext: &str, target: TargetFormat) -> Result<String, String> {
    let src = src_ext.to_ascii_lowercase();
    match (src.as_str(), target) {
        ("json", TargetFormat::Toml) => {
            let v: toml::Value = serde_json::from_str(input).map_err(|e| e.to_string())?;
            toml::to_string_pretty(&v).map_err(|e| e.to_string())
        }
        ("toml", TargetFormat::Json) => {
            let v: serde_json::Value = toml::from_str(input).map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
        }
        ("csv" | "tsv", TargetFormat::Json) => {
            let sep = if src == "tsv" { '\t' } else { ',' };
            let mut lines = input.lines().filter(|l| !l.trim().is_empty());
            let headers: Vec<&str> = lines.next().ok_or("Empty CSV")?.split(sep).map(str::trim).collect();
            let mut rows = Vec::new();
            for line in lines {
                let mut obj = serde_json::Map::new();
                for (h, val) in headers.iter().zip(line.split(sep)) {
                    obj.insert((*h).to_string(), serde_json::Value::String(val.trim().to_string()));
                }
                rows.push(serde_json::Value::Object(obj));
            }
            serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())
        }
        ("md" | "markdown", TargetFormat::Html) => {
            let mut out = String::from("<!DOCTYPE html>\n<html><body>\n");
            for line in input.lines() {
                let t = line.trim();
                if let Some(h) = t.strip_prefix("### ") {
                    out.push_str(&format!("<h3>{h}</h3>\n"));
                } else if let Some(h) = t.strip_prefix("## ") {
                    out.push_str(&format!("<h2>{h}</h2>\n"));
                } else if let Some(h) = t.strip_prefix("# ") {
                    out.push_str(&format!("<h1>{h}</h1>\n"));
                } else if !t.is_empty() {
                    out.push_str(&format!("<p>{t}</p>\n"));
                }
            }
            out.push_str("</body></html>\n");
            Ok(out)
        }
        ("html" | "htm", TargetFormat::Txt) => Ok(crate::clip_smart::strip_html_tags(input)),
        (_, TargetFormat::Txt) => Ok(input.replace("\r\n", "\n")),
        _ => Err(format!("Unsupported text conversion: .{src} -> .{}", target.ext())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_output_never_overwrites() {
        let src = Path::new(r"C:\Photos\cat.jpg");
        let p = unique_output_path(src, TargetFormat::Png, |p| p.ends_with("cat.png"));
        assert!(p.ends_with("cat (2).png"));
    }

    #[test]
    fn converts_json_toml_csv_and_markdown_cleanly() {
        let toml_out = convert_text_data(r#"{"name":"Smoove","ver":1}"#, "json", TargetFormat::Toml).unwrap();
        assert!(toml_out.contains("name = \"Smoove\""));
        let json_out = convert_text_data(&toml_out, "toml", TargetFormat::Json).unwrap();
        assert!(json_out.contains("\"Smoove\""));
        let csv_json = convert_text_data("a,b\n1,2\n3,4", "csv", TargetFormat::Json).unwrap();
        assert!(csv_json.contains("\"a\": \"1\""));
        let html = convert_text_data("# Hello\nWorld", "md", TargetFormat::Html).unwrap();
        assert!(html.contains("<h1>Hello</h1>") && html.contains("<p>World</p>"));
    }
}
