use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

use crate::models::{AppSettings, HardwareProfile, MonitorInfo};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub struct ScreenRecorder {
    child: Option<Child>,
    raw_video_path: PathBuf,
    hw: HardwareProfile,
}

impl ScreenRecorder {
    pub fn new(hw: HardwareProfile) -> Self {
        Self {
            child: None,
            raw_video_path: PathBuf::new(),
            hw,
        }
    }

    pub fn update_hw(&mut self, hw: HardwareProfile) {
        self.hw = hw;
    }

    pub fn start(
        &mut self,
        raw_video_path: PathBuf,
        settings: &AppSettings,
        monitor: Option<&MonitorInfo>,
    ) -> anyhow::Result<()> {
        if !self.hw.has_ffmpeg {
            anyhow::bail!("FFmpeg não encontrado para captura de tela.");
        }
        if self.child.is_some() {
            anyhow::bail!("Captura de tela já está em execução.");
        }
        if let Some(p) = raw_video_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        self.raw_video_path = raw_video_path.clone();

        let fps = settings.screen_fps.clamp(10, 60);
        let mut capture = if settings.preferred_screen_capture == "auto" {
            self.hw.recommended_screen_capture.clone()
        } else {
            settings.preferred_screen_capture.clone()
        };
        if capture == "ddagrab" && !self.hw.has_ddagrab {
            capture = "gdigrab".into();
        }
        let encoder = if settings.preferred_video_encoder == "auto" {
            self.hw.recommended_video_encoder.clone()
        } else {
            settings.preferred_video_encoder.clone()
        };

        let mut proc = spawn_ffmpeg(&self.hw.ffmpeg_path, &capture, &encoder, fps, monitor, &raw_video_path)?;
        std::thread::sleep(Duration::from_millis(550));

        if let Ok(Some(status)) = proc.try_wait() {
            if !status.success() {
                proc = spawn_ffmpeg(&self.hw.ffmpeg_path, "gdigrab", &encoder, fps, monitor, &raw_video_path)?;
                std::thread::sleep(Duration::from_millis(450));
                if let Ok(Some(st2)) = proc.try_wait() {
                    if !st2.success() && encoder != "libx264" {
                        proc = spawn_ffmpeg(&self.hw.ffmpeg_path, "gdigrab", "libx264", fps, monitor, &raw_video_path)?;
                    }
                }
            }
        }
        self.child = Some(proc);
        Ok(())
    }

    pub fn stop_and_mux(&mut self, audio_wav: Option<&Path>, final_out: &Path) -> anyhow::Result<()> {
        if let Some(mut child) = self.child.take() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(b"q\n");
                let _ = stdin.flush();
            }
            for _ in 0..60 {
                if let Ok(Some(_)) = child.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if let Ok(None) = child.try_wait() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        if !self.raw_video_path.exists() {
            anyhow::bail!("Falha ao gravar vídeo da tela.");
        }

        if let Some(wav) = audio_wav {
            if wav.exists() {
                let mut cmd = Command::new(&self.hw.ffmpeg_path);
                cmd.args([
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-i",
                    &self.raw_video_path.to_string_lossy(),
                    "-i",
                    &wav.to_string_lossy(),
                    "-c:v",
                    "copy",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "128k",
                    "-shortest",
                    "-movflags",
                    "+faststart",
                    &final_out.to_string_lossy(),
                ]);
                #[cfg(target_os = "windows")]
                cmd.creation_flags(CREATE_NO_WINDOW);

                let status = cmd.status()?;
                if status.success() && final_out.exists() {
                    let _ = std::fs::remove_file(&self.raw_video_path);
                    return Ok(());
                }
            }
        }

        std::fs::rename(&self.raw_video_path, final_out)?;
        Ok(())
    }
}

impl Drop for ScreenRecorder {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn spawn_ffmpeg(
    ffmpeg_path: &str,
    capture: &str,
    encoder: &str,
    fps: u32,
    monitor: Option<&MonitorInfo>,
    out_path: &Path,
) -> anyhow::Result<Child> {
    let mut args: Vec<String> = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
    ];

    if capture == "ddagrab" {
        let out_idx = monitor.map(|m| m.index).unwrap_or(0);
        args.extend([
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            format!("ddagrab=output_idx={out_idx}:framerate={fps}:draw_mouse=1"),
            "-vf".into(),
            "hwdownload,format=bgra,format=nv12".into(),
        ]);
    } else {
        args.extend([
            "-f".into(),
            "gdigrab".into(),
            "-framerate".into(),
            fps.to_string(),
            "-draw_mouse".into(),
            "1".into(),
        ]);
        if let Some(m) = monitor {
            if m.width > 0 && m.height > 0 {
                args.extend([
                    "-offset_x".into(),
                    m.x.to_string(),
                    "-offset_y".into(),
                    m.y.to_string(),
                    "-video_size".into(),
                    format!("{}x{}", m.width, m.height),
                ]);
            }
        }
        args.extend([
            "-i".into(),
            "desktop".into(),
            "-vf".into(),
            "pad=ceil(iw/2)*2:ceil(ih/2)*2,format=nv12".into(),
        ]);
    }

    match encoder {
        "h264_qsv" => args.extend([
            "-c:v".into(),
            "h264_qsv".into(),
            "-global_quality".into(),
            "25".into(),
            "-preset".into(),
            "veryfast".into(),
        ]),
        "h264_nvenc" => args.extend([
            "-c:v".into(),
            "h264_nvenc".into(),
            "-cq".into(),
            "24".into(),
            "-preset".into(),
            "p4".into(),
        ]),
        "h264_amf" => args.extend([
            "-c:v".into(),
            "h264_amf".into(),
            "-quality".into(),
            "speed".into(),
            "-rc".into(),
            "cqp".into(),
            "-qp_i".into(),
            "24".into(),
            "-qp_p".into(),
            "24".into(),
        ]),
        _ => args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "ultrafast".into(),
            "-crf".into(),
            "24".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ]),
    }

    args.extend([
        "-movflags".into(),
        "+frag_keyframe+empty_moov".into(),
        out_path.to_string_lossy().to_string(),
    ]);

    let mut cmd = Command::new(ffmpeg_path);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    Ok(cmd.spawn()?)
}
