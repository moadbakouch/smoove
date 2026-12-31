//! Background file conversion worker: Windows WIC image encoding (PNG/JPG/BMP/TIFF/GIF),
//! pure-Rust text/data conversions, and optional local `ffmpeg` audio/video conversions.
use smooth_core::convert::{convert_text_data, unique_output_path, FileCategory, TargetFormat};
use std::path::{Path, PathBuf};
use windows::core::GUID;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// Locate `ffmpeg.exe` on PATH or inside `%LOCALAPPDATA%\Smoove\tools\ffmpeg\`.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let local = crate::util::data_dir().join("tools").join("ffmpeg").join("ffmpeg.exe");
    if local.is_file() {
        return Some(local);
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let cand = dir.join("ffmpeg.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Convert `src` to `target` without overwriting existing files, returning the created output path.
pub fn convert_file(src: &Path, target: TargetFormat) -> Result<PathBuf, String> {
    if !src.is_file() {
        return Err("Source file does not exist".into());
    }
    let dst = unique_output_path(src, target, |p| p.exists());
    match smooth_core::convert::category_of(src) {
        FileCategory::Data | FileCategory::Text if !target.needs_ffmpeg() && target != TargetFormat::Zip => {
            let raw = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
            let out = convert_text_data(&raw, ext, target)?;
            std::fs::write(&dst, out).map_err(|e| e.to_string())?;
            Ok(dst)
        }
        FileCategory::Image if matches!(target, TargetFormat::Png | TargetFormat::Jpg | TargetFormat::Bmp | TargetFormat::Tiff | TargetFormat::Gif) => {
            encode_wic_image(src, &dst, target)?;
            Ok(dst)
        }
        _ if target == TargetFormat::Zip => crate::shell_menu::zip_files(&[src.to_string_lossy().to_string()]).ok_or_else(|| "Could not create ZIP archive".into()),
        _ => {
            let Some(ffmpeg) = find_ffmpeg() else {
                return Err("Audio/video conversion requires ffmpeg (install ffmpeg on PATH or in Smoove tools folder)".into());
            };
            let mut cmd = std::process::Command::new(ffmpeg);
            cmd.args(["-y", "-i"]).arg(src).arg(&dst);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            let status = cmd.status().map_err(|e| e.to_string())?;
            if status.success() {
                Ok(dst)
            } else {
                Err(format!("ffmpeg exited with status {status}"))
            }
        }
    }
}

fn encode_wic_image(src: &Path, dst: &Path, target: TargetFormat) -> Result<(), String> {
    let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
    let pix = crate::image::decode(&bytes, 0).map_err(|e| e.to_string())?;
    let clsid: GUID = match target {
        TargetFormat::Png => GUID_ContainerFormatPng,
        TargetFormat::Jpg => GUID_ContainerFormatJpeg,
        TargetFormat::Bmp => GUID_ContainerFormatBmp,
        TargetFormat::Tiff => GUID_ContainerFormatTiff,
        TargetFormat::Gif => GUID_ContainerFormatGif,
        _ => return Err("Unsupported WIC target".into()),
    };
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let stream = factory.CreateStream().map_err(|e| e.to_string())?;
        let dst_w: Vec<u16> = dst.to_string_lossy().encode_utf16().chain([0]).collect();
        stream.InitializeFromFilename(windows::core::PCWSTR(dst_w.as_ptr()), 0x4000_0000 /* GENERIC_WRITE */).map_err(|e| e.to_string())?;
        let encoder = factory.CreateEncoder(&clsid, std::ptr::null()).map_err(|e| e.to_string())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).map_err(|e| e.to_string())?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut()).map_err(|e| e.to_string())?;
        let frame = frame.ok_or("WIC frame creation failed")?;
        frame.Initialize(None).map_err(|e| e.to_string())?;
        frame.SetSize(pix.w, pix.h).map_err(|e| e.to_string())?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt).map_err(|e| e.to_string())?;
        frame.WritePixels(pix.h, pix.w * 4, &pix.bgra).map_err(|e| e.to_string())?;
        frame.Commit().map_err(|e| e.to_string())?;
        encoder.Commit().map_err(|e| e.to_string())?;
    }
    Ok(())
}
