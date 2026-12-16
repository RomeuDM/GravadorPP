use std::path::{Path, PathBuf};
use std::process::Command;
use sysinfo::System;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use crate::models::HardwareProfile;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn detect_hardware() -> HardwareProfile {
    let mut sys = System::new();
    sys.refresh_cpu_all();
    sys.refresh_memory();

    let cpu_name = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "x86_64 Processor".to_string());

    let physical_cores = sys.physical_core_count().unwrap_or(4);
    let logical_processors = sys.cpus().len().max(1);
    let total_ram_mb = sys.total_memory() / (1024 * 1024);

    let gpus = detect_gpus_wmi();
    let has_intel_graphics = gpus
        .iter()
        .any(|g| g.to_ascii_lowercase().contains("intel"));

    let has_vulkan = Path::new(r"C:\Windows\System32\vulkan-1.dll").exists();

    let ffmpeg_path = find_executable("ffmpeg.exe");
    let has_ffmpeg = !ffmpeg_path.is_empty();

    let mut has_qsv = false;
    let mut has_nvenc = false;
    let mut has_amf = false;
    let mut has_ddagrab = false;

    if has_ffmpeg {
        let encoders = run_probe(&ffmpeg_path, &["-hide_banner", "-encoders"]);
        has_qsv = encoders.contains("h264_qsv");
        has_nvenc = encoders.contains("h264_nvenc");
        has_amf = encoders.contains("h264_amf");

        let filters = run_probe(&ffmpeg_path, &["-hide_banner", "-filters"]);
        has_ddagrab = filters.contains("ddagrab");
    }

    let recommended_video_encoder = if has_qsv && (has_intel_graphics || !has_nvenc) {
        "h264_qsv"
    } else if has_nvenc {
        "h264_nvenc"
    } else if has_amf {
        "h264_amf"
    } else {
        "libx264"
    }
    .to_string();

    let recommended_screen_capture = if has_ddagrab { "ddagrab" } else { "gdigrab" }.to_string();
    let recommended_whisper_gpu = false;
    let recommended_threads = (logical_processors / 2).clamp(2, 8);
    let whisper_backend = "ONNX Runtime / Sherpa-ONNX (CPU Local)".to_string();

    HardwareProfile {
        cpu_name,
        physical_cores,
        logical_processors,
        total_ram_mb,
        gpus,
        has_intel_graphics,
        has_vulkan,
        ffmpeg_path,
        has_ffmpeg,
        has_qsv,
        has_nvenc,
        has_amf,
        has_ddagrab,
        has_embedded_whisper: true,
        whisper_backend,
        recommended_video_encoder,
        recommended_screen_capture,
        recommended_whisper_gpu,
        recommended_threads,
    }
}

pub fn load_cached_or_fast_hardware(cache_path: &Path) -> (HardwareProfile, bool) {
    if let Ok(raw) = std::fs::read_to_string(cache_path) {
        if let Ok(cached) = serde_json::from_str::<HardwareProfile>(&raw) {
            if cached.ffmpeg_path.is_empty() || Path::new(&cached.ffmpeg_path).exists() {
                return (cached, true);
            }
        }
    }

    let logical_processors = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let physical_cores = (logical_processors / 2).max(2);
    let ffmpeg_path = find_executable("ffmpeg.exe");
    let has_ffmpeg = !ffmpeg_path.is_empty();
    let has_vulkan = Path::new(r"C:\Windows\System32\vulkan-1.dll").exists();
    let recommended_threads = (logical_processors / 2).clamp(2, 8);

    let fast = HardwareProfile {
        cpu_name: "Detectando hardware local...".to_string(),
        physical_cores,
        logical_processors,
        total_ram_mb: 0,
        gpus: Vec::new(),
        has_intel_graphics: false,
        has_vulkan,
        ffmpeg_path,
        has_ffmpeg,
        has_qsv: false,
        has_nvenc: false,
        has_amf: false,
        has_ddagrab: false,
        has_embedded_whisper: true,
        whisper_backend: "ONNX Runtime / Sherpa-ONNX (CPU Local)".to_string(),
        recommended_video_encoder: "libx264".to_string(),
        recommended_screen_capture: "gdigrab".to_string(),
        recommended_whisper_gpu: false,
        recommended_threads,
    };
    (fast, false)
}

pub fn save_hardware_cache(cache_path: &Path, hw: &HardwareProfile) {
    if let Some(parent) = cache_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(hw) {
        let _ = std::fs::write(cache_path, json);
    }
}

fn detect_gpus_wmi() -> Vec<String> {
    let ps_exe = if Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe").exists() {
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
    } else {
        "powershell"
    };
    let mut cmd = Command::new(ps_exe);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name",
    ]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(out) = cmd.output() {
        let txt = String::from_utf8_lossy(&out.stdout);
        return txt
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
    }
    Vec::new()
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn find_executable(exe_name: &str) -> String {
    let local_bin = exe_dir().join("bin").join(exe_name);
    if local_bin.exists() {
        return local_bin.to_string_lossy().to_string();
    }
    let local = exe_dir().join(exe_name);
    if local.exists() {
        return local.to_string_lossy().to_string();
    }

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(';') {
            let candidate = Path::new(dir.trim()).join(exe_name);
            if candidate.exists() {
                return candidate.to_string_lossy().to_string();
            }
        }
    }

    if exe_name.eq_ignore_ascii_case("ffmpeg.exe") {
        if let Some(local_app) = dirs::data_local_dir() {
            let winget_dir = local_app.join("Microsoft").join("WinGet").join("Packages");
            if let Some(found) = find_file_recursive(&winget_dir, "ffmpeg.exe", 4) {
                return found.to_string_lossy().to_string();
            }
        }
    }
    String::new()
}

fn find_file_recursive(dir: &Path, target: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 || !dir.exists() {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if name.eq_ignore_ascii_case(target) {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            if let Some(found) = find_file_recursive(&p, target, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

fn run_probe(exe: &str, args: &[&str]) -> String {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(out) = cmd.output() {
        let mut s = String::from_utf8_lossy(&out.stdout).to_string();
        s.push('\n');
        s.push_str(&String::from_utf8_lossy(&out.stderr));
        return s;
    }
    String::new()
}
