use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use wasapi::{
    get_default_device, initialize_mta, Device, DeviceCollection, Direction, SampleType, ShareMode,
    WaveFormat,
};

use crate::models::{AppSettings, AudioDeviceItem};

const TARGET_SR: u32 = 48_000;
const TARGET_CH: u16 = 2;

#[derive(Debug, Clone)]
pub struct RealtimeSpeechChunk {
    pub recording_id: String,
    pub speaker: Option<String>,
    pub offset_seconds: f64,
    pub samples_16k: Vec<f32>,
}

pub struct AudioRecorder {
    is_recording: Arc<AtomicBool>,
    is_paused: Arc<AtomicBool>,
    realtime_enabled: Arc<AtomicBool>,
    mic_gain_bits: Arc<AtomicU32>,
    sys_gain_bits: Arc<AtomicU32>,
    elapsed_seconds: Arc<Mutex<f64>>,
    pump_handle: Option<JoinHandle<()>>,
    capture_handles: Vec<JoinHandle<()>>,
}

impl AudioRecorder {
    pub fn new() -> Self {
        Self {
            is_recording: Arc::new(AtomicBool::new(false)),
            is_paused: Arc::new(AtomicBool::new(false)),
            realtime_enabled: Arc::new(AtomicBool::new(false)),
            mic_gain_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            sys_gain_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            elapsed_seconds: Arc::new(Mutex::new(0.0)),
            pump_handle: None,
            capture_handles: Vec::new(),
        }
    }

    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::Relaxed)
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused.load(Ordering::Relaxed)
    }

    pub fn elapsed_seconds(&self) -> f64 {
        *self.elapsed_seconds.lock()
    }

    pub fn set_paused(&self, paused: bool) {
        self.is_paused.store(paused, Ordering::Relaxed);
    }

    pub fn set_realtime_enabled(&self, enabled: bool) {
        self.realtime_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_gains(&self, mic_gain: f32, system_gain: f32) {
        self.mic_gain_bits
            .store(mic_gain.clamp(0.0, 3.0).to_bits(), Ordering::Relaxed);
        self.sys_gain_bits
            .store(system_gain.clamp(0.0, 3.0).to_bits(), Ordering::Relaxed);
    }

    pub fn list_devices() -> Vec<AudioDeviceItem> {
        let _ = initialize_mta();
        let mut out = Vec::new();

        let def_cap_id = get_default_device(&Direction::Capture)
            .and_then(|d| d.get_id())
            .ok();
        let def_ren_id = get_default_device(&Direction::Render)
            .and_then(|d| d.get_id())
            .ok();

        if let Ok(col) = DeviceCollection::new(&Direction::Capture) {
            if let Ok(count) = col.get_nbr_devices() {
                for i in 0..count {
                    if let Ok(dev) = col.get_device_at_index(i) {
                        let id = dev.get_id().unwrap_or_default();
                        let name = dev.get_friendlyname().unwrap_or_else(|_| "Microfone".into());
                        out.push(AudioDeviceItem {
                            is_default: def_cap_id.as_deref() == Some(id.as_str()),
                            id,
                            name,
                            flow: "capture".into(),
                        });
                    }
                }
            }
        }

        if let Ok(col) = DeviceCollection::new(&Direction::Render) {
            if let Ok(count) = col.get_nbr_devices() {
                for i in 0..count {
                    if let Ok(dev) = col.get_device_at_index(i) {
                        let id = dev.get_id().unwrap_or_default();
                        let name = dev.get_friendlyname().unwrap_or_else(|_| "Saída de Áudio".into());
                        out.push(AudioDeviceItem {
                            is_default: def_ren_id.as_deref() == Some(id.as_str()),
                            id,
                            name,
                            flow: "render".into(),
                        });
                    }
                }
            }
        }

        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start<FLevel, FChunk>(
        &mut self,
        recording_id: String,
        need_mic: bool,
        need_sys: bool,
        out_wav_path: &Path,
        mic_track_path: Option<&Path>,
        sys_track_path: Option<&Path>,
        settings: &AppSettings,
        on_level: FLevel,
        on_speech_chunk: FChunk,
    ) -> anyhow::Result<()>
    where
        FLevel: Fn(f32) + Send + Sync + 'static,
        FChunk: Fn(RealtimeSpeechChunk) + Send + Sync + 'static,
    {
        if self.is_recording() {
            anyhow::bail!("Já existe uma gravação em andamento.");
        }

        let _ = initialize_mta();

        let mic_dev = if need_mic {
            match &settings.mic_device_id {
                Some(id) if !id.is_empty() => find_device_by_id(id, &Direction::Capture)
                    .ok()
                    .or_else(|| get_default_device(&Direction::Capture).ok()),
                _ => get_default_device(&Direction::Capture).ok(),
            }
        } else {
            None
        };

        let sys_dev = if need_sys {
            match &settings.loopback_device_id {
                Some(id) if !id.is_empty() => find_device_by_id(id, &Direction::Render)
                    .ok()
                    .or_else(|| get_default_device(&Direction::Render).ok()),
                _ => get_default_device(&Direction::Render).ok(),
            }
        } else {
            None
        };

        if mic_dev.is_none() && sys_dev.is_none() {
            anyhow::bail!("Nenhum dispositivo de áudio disponível para o modo selecionado.");
        }

        if let Some(p) = out_wav_path.parent() {
            std::fs::create_dir_all(p)?;
        }

        let spec_stereo = hound::WavSpec {
            channels: TARGET_CH,
            sample_rate: TARGET_SR,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let main_writer = hound::WavWriter::create(out_wav_path, spec_stereo)?;

        let spec_16k_mono = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mic_writer = match (mic_track_path, mic_dev.is_some()) {
            (Some(p), true) => Some(hound::WavWriter::create(p, spec_16k_mono)?),
            _ => None,
        };
        let sys_writer = match (sys_track_path, sys_dev.is_some()) {
            (Some(p), true) => Some(hound::WavWriter::create(p, spec_16k_mono)?),
            _ => None,
        };

        self.is_recording.store(true, Ordering::SeqCst);
        self.is_paused.store(false, Ordering::SeqCst);
        self.realtime_enabled
            .store(settings.realtime_transcription_enabled, Ordering::SeqCst);
        *self.elapsed_seconds.lock() = 0.0;

        let mic_queue: Option<Arc<Mutex<VecDeque<f32>>>> = mic_dev.as_ref().map(|_| Arc::new(Mutex::new(VecDeque::with_capacity(48_000))));
        let sys_queue: Option<Arc<Mutex<VecDeque<f32>>>> = sys_dev.as_ref().map(|_| Arc::new(Mutex::new(VecDeque::with_capacity(48_000))));

        self.capture_handles.clear();

        if let (Some(dev), Some(q)) = (mic_dev, mic_queue.clone()) {
            let dev_id = dev.get_id()?;
            let stop_flag = self.is_recording.clone();
            let pause_flag = self.is_paused.clone();
            let h = std::thread::spawn(move || {
                capture_thread_loop(&dev_id, false, q, stop_flag, pause_flag);
            });
            self.capture_handles.push(h);
        }

        if let (Some(dev), Some(q)) = (sys_dev, sys_queue.clone()) {
            let dev_id = dev.get_id()?;
            let stop_flag = self.is_recording.clone();
            let pause_flag = self.is_paused.clone();
            let h = std::thread::spawn(move || {
                capture_thread_loop(&dev_id, true, q, stop_flag, pause_flag);
            });
            self.capture_handles.push(h);
        }

        let stop_flag = self.is_recording.clone();
        let pause_flag = self.is_paused.clone();
        let rt_flag = self.realtime_enabled.clone();
        let elapsed_arc = self.elapsed_seconds.clone();
        self.set_gains(settings.mic_gain, settings.system_gain);
        let mic_gain_atom = self.mic_gain_bits.clone();
        let sys_gain_atom = self.sys_gain_bits.clone();
        let dual_mode = mic_queue.is_some() && sys_queue.is_some();

        let handle = std::thread::spawn(move || {
            pump_loop(
                recording_id,
                main_writer,
                mic_writer,
                sys_writer,
                mic_queue,
                sys_queue,
                mic_gain_atom,
                sys_gain_atom,
                dual_mode,
                stop_flag,
                pause_flag,
                rt_flag,
                elapsed_arc,
                on_level,
                on_speech_chunk,
            );
        });
        self.pump_handle = Some(handle);
        Ok(())
    }

    pub fn stop(&mut self) -> f64 {
        self.is_recording.store(false, Ordering::SeqCst);
        if let Some(h) = self.pump_handle.take() {
            let _ = h.join();
        }
        for h in self.capture_handles.drain(..) {
            let _ = h.join();
        }
        *self.elapsed_seconds.lock()
    }
}

impl Drop for AudioRecorder {
    fn drop(&mut self) {
        if self.is_recording() {
            self.stop();
        }
    }
}

fn find_device_by_id(id: &str, dir: &Direction) -> anyhow::Result<Device> {
    let col = DeviceCollection::new(dir)?;
    let count = col.get_nbr_devices()?;
    for i in 0..count {
        if let Ok(dev) = col.get_device_at_index(i) {
            if dev.get_id().ok().as_deref() == Some(id) {
                return Ok(dev);
            }
        }
    }
    anyhow::bail!("Dispositivo não encontrado: {id}")
}

fn capture_thread_loop(
    device_id: &str,
    is_loopback: bool,
    queue: Arc<Mutex<VecDeque<f32>>>,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
) {
    let _ = initialize_mta();
    let dir = if is_loopback {
        Direction::Render
    } else {
        Direction::Capture
    };
    let Ok(dev) = find_device_by_id(device_id, &dir) else {
        return;
    };
    let Ok(mut client) = dev.get_iaudioclient() else {
        return;
    };
    let Ok((default_period, _)) = client.get_periods() else {
        return;
    };

    // Solicita 48kHz Stereo F32 com autoconvert do WASAPI
    let desired = WaveFormat::new(
        32,
        32,
        &SampleType::Float,
        TARGET_SR as usize,
        TARGET_CH as usize,
        None,
    );
    let period = default_period.max(200_000);
    if client
        .initialize_client(&desired, period, &Direction::Capture, &ShareMode::Shared, true)
        .is_err()
    {
        return;
    }

    let Ok(h_event) = client.set_get_eventhandle() else {
        return;
    };
    let Ok(capture) = client.get_audiocaptureclient() else {
        return;
    };
    if client.start_stream().is_err() {
        return;
    }

    let mut byte_buf: VecDeque<u8> = VecDeque::with_capacity(65536);
    while stop_flag.load(Ordering::Relaxed) {
        let _ = h_event.wait_for_event(40);
        while let Ok(Some(info)) = capture.get_next_nbr_frames() {
            if info == 0 {
                break;
            }
            if capture.read_from_device_to_deque(&mut byte_buf).is_err() {
                break;
            }
        }

        if byte_buf.len() >= 4 {
            let usable = (byte_buf.len() / 8) * 8; // múltiplos de 2 canais f32 = 8 bytes
            if usable > 0 {
                let mut raw = Vec::with_capacity(usable);
                for _ in 0..usable {
                    if let Some(b) = byte_buf.pop_front() {
                        raw.push(b);
                    }
                }
                if !pause_flag.load(Ordering::Relaxed) {
                    let mut q = queue.lock();
                    for chunk in raw.chunks_exact(4) {
                        let s = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                        q.push_back(if s.is_finite() { s } else { 0.0 });
                    }
                    // Limita latência máxima a ~350ms
                    let max_samples = (TARGET_SR as usize * TARGET_CH as usize * 350) / 1000;
                    while q.len() > max_samples {
                        q.pop_front();
                    }
                }
            }
        }
    }

    let _ = client.stop_stream();
}

struct VadTrack {
    speaker: Option<String>,
    accum: f64,
    counter: usize,
    buf: Vec<f32>,
    in_speech: bool,
    speech_samples: usize,
    silence_samples: usize,
    segment_start_sec: f64,
}

impl VadTrack {
    fn new(speaker: Option<String>) -> Self {
        Self {
            speaker,
            accum: 0.0,
            counter: 0,
            buf: Vec::with_capacity(16_000 * 7),
            in_speech: false,
            speech_samples: 0,
            silence_samples: 0,
            segment_start_sec: 0.0,
        }
    }

    fn push_stereo_frame(
        &mut self,
        l: f32,
        r: f32,
        elapsed_sec: f64,
        recording_id: &str,
        on_chunk: &dyn Fn(RealtimeSpeechChunk),
    ) {
        let mono = (l + r) * 0.5;
        self.accum += mono as f64;
        self.counter += 1;

        if self.counter < 3 {
            return;
        }
        let avg = (self.accum / 3.0) as f32;
        self.accum = 0.0;
        self.counter = 0;

        self.buf.push(avg.clamp(-1.0, 1.0));

        if avg.abs() > 0.010 {
            if !self.in_speech {
                self.in_speech = true;
                self.segment_start_sec = (elapsed_sec - (self.buf.len() as f64 / 16_000.0)).max(0.0);
            }
            self.speech_samples += 1;
            self.silence_samples = 0;
        } else if self.in_speech {
            self.silence_samples += 1;
        }

        let should_emit = (self.in_speech && self.silence_samples >= 11_200 && self.speech_samples >= 11_200)
            || self.buf.len() >= 16_000 * 5;

        if should_emit {
            self.emit(recording_id, on_chunk);
        } else if !self.in_speech && self.buf.len() > 8_000 {
            let drain = self.buf.len() - 8_000;
            self.buf.drain(0..drain);
        }
    }

    fn flush(&mut self, recording_id: &str, on_chunk: &dyn Fn(RealtimeSpeechChunk)) {
        if self.in_speech && self.speech_samples >= 6_400 {
            self.emit(recording_id, on_chunk);
        }
        self.buf.clear();
        self.in_speech = false;
        self.speech_samples = 0;
        self.silence_samples = 0;
    }

    fn emit(&mut self, recording_id: &str, on_chunk: &dyn Fn(RealtimeSpeechChunk)) {
        if self.buf.len() >= 6_400 {
            on_chunk(RealtimeSpeechChunk {
                recording_id: recording_id.to_string(),
                speaker: self.speaker.clone(),
                offset_seconds: self.segment_start_sec,
                samples_16k: self.buf.clone(),
            });
        }
        self.buf.clear();
        self.in_speech = false;
        self.speech_samples = 0;
        self.silence_samples = 0;
    }
}

#[allow(clippy::too_many_arguments)]
fn pump_loop<FLevel, FChunk>(
    recording_id: String,
    mut main_writer: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    mut mic_writer: Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>,
    mut sys_writer: Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>,
    mic_queue: Option<Arc<Mutex<VecDeque<f32>>>>,
    sys_queue: Option<Arc<Mutex<VecDeque<f32>>>>,
    mic_gain_atom: Arc<AtomicU32>,
    sys_gain_atom: Arc<AtomicU32>,
    dual_mode: bool,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    rt_flag: Arc<AtomicBool>,
    elapsed_arc: Arc<Mutex<f64>>,
    on_level: FLevel,
    on_speech_chunk: FChunk,
) where
    FLevel: Fn(f32),
    FChunk: Fn(RealtimeSpeechChunk),
{
    let start_t = Instant::now();
    let mut last_mark = start_t;
    let mut last_ui_emit = start_t;
    let mut total_frames: u64 = 0;

    let mut mic_vad = VadTrack::new(if dual_mode { Some("Você".into()) } else { None });
    let mut sys_vad = VadTrack::new(if dual_mode { Some("Sistema".into()) } else { None });
    let mut mic_ds_cnt = 0usize;
    let mut mic_ds_acc = 0.0f64;
    let mut sys_ds_cnt = 0usize;
    let mut sys_ds_acc = 0.0f64;

    while stop_flag.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
        let now = Instant::now();
        let delta = now.duration_since(last_mark).as_secs_f64();
        last_mark = now;

        if pause_flag.load(Ordering::Relaxed) {
            continue;
        }

        let clamped = delta.clamp(0.001, 0.2);
        let frames = ((TARGET_SR as f64) * clamped).max(1.0) as usize;
        let samples_needed = frames * (TARGET_CH as usize);

        let mic_samples = drain_or_pad(&mic_queue, samples_needed);
        let sys_samples = drain_or_pad(&sys_queue, samples_needed);

        let mic_gain = f32::from_bits(mic_gain_atom.load(Ordering::Relaxed));
        let sys_gain = f32::from_bits(sys_gain_atom.load(Ordering::Relaxed));
        let mut peak = 0.0f32;
        for f in 0..frames {
            let i0 = f * 2;
            let i1 = i0 + 1;

            let ml = mic_samples.as_ref().map(|v| v[i0] * mic_gain).unwrap_or(0.0);
            let mr = mic_samples.as_ref().map(|v| v[i1] * mic_gain).unwrap_or(0.0);
            let sl = sys_samples.as_ref().map(|v| v[i0] * sys_gain).unwrap_or(0.0);
            let sr = sys_samples.as_ref().map(|v| v[i1] * sys_gain).unwrap_or(0.0);

            let mix_l = (ml + sl).clamp(-1.0, 1.0);
            let mix_r = (mr + sr).clamp(-1.0, 1.0);

            peak = peak.max(mix_l.abs()).max(mix_r.abs());

            let _ = main_writer.write_sample((mix_l * 32767.0) as i16);
            let _ = main_writer.write_sample((mix_r * 32767.0) as i16);

            let elapsed = (total_frames + f as u64) as f64 / TARGET_SR as f64;

            // Grava faixa separada 16kHz mono para separação perfeita Você vs Sistema
            if let Some(mw) = mic_writer.as_mut() {
                mic_ds_acc += ((ml + mr) * 0.5) as f64;
                mic_ds_cnt += 1;
                if mic_ds_cnt == 3 {
                    let s16 = ((mic_ds_acc / 3.0).clamp(-1.0, 1.0) * 32767.0) as i16;
                    let _ = mw.write_sample(s16);
                    mic_ds_acc = 0.0;
                    mic_ds_cnt = 0;
                }
            }
            if let Some(sw) = sys_writer.as_mut() {
                sys_ds_acc += ((sl + sr) * 0.5) as f64;
                sys_ds_cnt += 1;
                if sys_ds_cnt == 3 {
                    let s16 = ((sys_ds_acc / 3.0).clamp(-1.0, 1.0) * 32767.0) as i16;
                    let _ = sw.write_sample(s16);
                    sys_ds_acc = 0.0;
                    sys_ds_cnt = 0;
                }
            }

            if rt_flag.load(Ordering::Relaxed) {
                if mic_queue.is_some() {
                    mic_vad.push_stereo_frame(ml, mr, elapsed, &recording_id, &on_speech_chunk);
                }
                if sys_queue.is_some() {
                    sys_vad.push_stereo_frame(sl, sr, elapsed, &recording_id, &on_speech_chunk);
                }
            }
        }

        total_frames += frames as u64;
        *elapsed_arc.lock() = total_frames as f64 / TARGET_SR as f64;

        if now.duration_since(last_ui_emit) >= Duration::from_millis(55) {
            last_ui_emit = now;
            on_level(peak);
        }
    }

    if rt_flag.load(Ordering::Relaxed) {
        if mic_queue.is_some() {
            mic_vad.flush(&recording_id, &on_speech_chunk);
        }
        if sys_queue.is_some() {
            sys_vad.flush(&recording_id, &on_speech_chunk);
        }
    }

    let _ = main_writer.finalize();
    if let Some(mw) = mic_writer {
        let _ = mw.finalize();
    }
    if let Some(sw) = sys_writer {
        let _ = sw.finalize();
    }
    on_level(0.0);
}

fn drain_or_pad(q_opt: &Option<Arc<Mutex<VecDeque<f32>>>>, count: usize) -> Option<Vec<f32>> {
    let q_arc = q_opt.as_ref()?;
    let mut q = q_arc.lock();
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(q.pop_front().unwrap_or(0.0));
    }
    Some(out)
}
