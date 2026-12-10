//! Optional WASAPI capture of the microphone and system output for recordings.
//!
//! Each source runs on its own MTA thread and is saved as PCM WAV exactly as
//! delivered by the default endpoint. The RIFF header is updated when capture stops.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use comum::windows::core::GUID;
use comum::windows::Win32::Media::Audio::*;
use comum::windows::Win32::System::Com::*;

const FLOAT_SUBFORMAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const PCM_SUBFORMAT: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const MAX_RIFF_DATA: u64 = u32::MAX as u64 - 4096;

struct Source {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    worker: JoinHandle<Result<PathBuf, String>>,
}

/// Audio capture session. Endpoints are selected when the session starts:
/// the default console input for the microphone and the default console output
/// in loopback mode for system audio.
pub struct AudioRecording {
    sources: Vec<Source>,
}

impl AudioRecording {
    /// Starts the requested sources and waits for each WASAPI endpoint to become active.
    pub fn start(mic: bool, system: bool, folder: &Path, capture_epoch: Instant) -> Result<Self, String> {
        if !mic && !system {
            return Ok(Self { sources: Vec::new() });
        }
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("No se pudo crear la carpeta de audio: {e}"))?;

        let mut sources = Vec::new();
        for (enabled, kind, filename, flow) in [
            (mic, SourceKind::Microphone, "microfono.wav", eCapture),
            (system, SourceKind::System, "sistema.wav", eRender),
        ] {
            if !enabled {
                continue;
            }
            let path = folder.join(filename);
            let stop = Arc::new(AtomicBool::new(false));
            let paused = Arc::new(AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);
            let worker_paused = Arc::clone(&paused);
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            let worker = thread::Builder::new()
                .name(format!("wacos-audio-{}", kind.label()))
                .spawn(move || capture_source(kind, flow, path, worker_stop, worker_paused, capture_epoch, ready_tx));
            let worker = match worker {
                Ok(worker) => worker,
                Err(error) => {
                    stop_sources(sources);
                    return Err(format!("No se pudo iniciar el hilo de audio: {error}"));
                }
            };

            match ready_rx.recv() {
                Ok(Ok(())) => sources.push(Source { stop, paused, worker }),
                Ok(Err(message)) => {
                    stop.store(true, Ordering::Release);
                    let _ = worker.join();
                    stop_sources(sources);
                    return Err(message);
                }
                Err(_) => {
                    let _ = worker.join();
                    stop_sources(sources);
                    return Err(format!("Falló al iniciar la captura de {}.", kind.label()));
                }
            }
        }
        Ok(Self { sources })
    }

    /// Stops and joins all worker threads, returning closed WAV files ready for FFmpeg.
    pub fn stop(&mut self) -> Result<Vec<PathBuf>, String> {
        let sources = std::mem::take(&mut self.sources);
        let mut paths = Vec::with_capacity(sources.len());
        let mut errors = Vec::new();
        for source in &sources {
            source.stop.store(true, Ordering::Release);
        }
        for source in sources {
            match source.worker.join() {
                Ok(Ok(path)) => paths.push(path),
                Ok(Err(error)) => errors.push(error),
                Err(_) => errors.push("El hilo de captura de audio terminó inesperadamente.".to_owned()),
            }
        }
        if errors.is_empty() { Ok(paths) } else { Err(errors.join(" ")) }
    }

    /// Writes silence in place of captured samples while video capture is paused.
    pub fn set_paused(&self, paused: bool) {
        for source in &self.sources {
            source.paused.store(paused, Ordering::Release);
        }
    }
}

impl Drop for AudioRecording {
    fn drop(&mut self) {
        for source in &self.sources {
            source.stop.store(true, Ordering::Release);
        }
        for source in self.sources.drain(..) {
            let _ = source.worker.join();
        }
    }
}

fn stop_sources(sources: Vec<Source>) {
    for source in &sources {
        source.stop.store(true, Ordering::Release);
    }
    for source in sources {
        let _ = source.worker.join();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceKind { Microphone, System }

impl SourceKind {
    fn label(self) -> &'static str {
        match self { Self::Microphone => "micrófono", Self::System => "audio del sistema" }
    }
}

fn capture_source(
    kind: SourceKind,
    flow: EDataFlow,
    path: PathBuf,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    capture_epoch: Instant,
    ready: mpsc::SyncSender<Result<(), String>>,
) -> Result<PathBuf, String> {
    let com_result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() };
    if let Err(error) = com_result {
        let message = format!("No se pudo inicializar COM para {}: {error}", kind.label());
        let _ = ready.send(Err(message.clone()));
        return Err(message);
    }
    let outcome = unsafe { capture_wasapi(kind, flow, &path, &stop, &paused, capture_epoch, ready) };
    unsafe { CoUninitialize() };
    outcome.map(|()| path)
}

unsafe fn capture_wasapi(
    kind: SourceKind,
    flow: EDataFlow,
    path: &Path,
    stop: &AtomicBool,
    paused: &AtomicBool,
    capture_epoch: Instant,
    ready: mpsc::SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let result = (|| -> Result<(), String> {
        let enumerator = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| format!("No se pudo acceder a WASAPI para {}: {e}", kind.label()))?;
        let device = enumerator.GetDefaultAudioEndpoint(flow, eConsole)
            .map_err(|e| format!("No hay un dispositivo predeterminado disponible para {}: {e}", kind.label()))?;
        let client = device.Activate::<IAudioClient>(CLSCTX_ALL, None)
            .map_err(|e| format!("No se pudo abrir {} (revisa permisos de micrófono o dispositivo): {e}", kind.label()))?;
        let mix_format = client.GetMixFormat()
            .map_err(|e| format!("No se pudo consultar el formato de {}: {e}", kind.label()))?;
        let fmt = std::ptr::read_unaligned(mix_format);
        let extensible = fmt.wFormatTag == 0xfffe;
        let subformat = if extensible {
            std::ptr::read_unaligned(std::ptr::addr_of!((*(mix_format as *const WAVEFORMATEXTENSIBLE)).SubFormat))
        } else if fmt.wFormatTag == 1 { PCM_SUBFORMAT } else if fmt.wFormatTag == 3 { FLOAT_SUBFORMAT } else { GUID::zeroed() };
        if subformat != PCM_SUBFORMAT && subformat != FLOAT_SUBFORMAT {
            let format_tag = fmt.wFormatTag;
            CoTaskMemFree(Some(mix_format as *const _));
            return Err(format!("El formato de {} no es PCM/float compatible con WAV (tag 0x{:04x}).", kind.label(), format_tag));
        }
        let channels = fmt.nChannels as usize;
        let block_align = fmt.nBlockAlign as usize;
        if channels == 0 || block_align == 0 || fmt.nSamplesPerSec == 0 || fmt.wBitsPerSample == 0 {
            CoTaskMemFree(Some(mix_format as *const _));
            return Err(format!("WASAPI devolvió un formato inválido para {}.", kind.label()));
        }
        let stream_flags = if kind == SourceKind::System { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
        if let Err(error) = client.Initialize(AUDCLNT_SHAREMODE_SHARED, stream_flags, 1_000_000, 0, mix_format, None) {
            CoTaskMemFree(Some(mix_format as *const _));
            return Err(format!("No se pudo iniciar WASAPI para {}: {error}", kind.label()));
        }
        let capture = match client.GetService::<IAudioCaptureClient>() {
            Ok(value) => value,
            Err(error) => {
                let _ = client.Stop();
                CoTaskMemFree(Some(mix_format as *const _));
                return Err(format!("No se pudo obtener el flujo de {}: {error}", kind.label()));
            }
        };
        let mut file = match create_wav(path, mix_format, fmt, block_align) {
            Ok(value) => value,
            Err(error) => {
                let _ = client.Stop();
                CoTaskMemFree(Some(mix_format as *const _));
                return Err(error);
            }
        };
        if let Err(error) = client.Start() {
            let _ = client.Stop();
            CoTaskMemFree(Some(mix_format as *const _));
            return Err(format!("No se pudo activar {}: {error}", kind.label()));
        }
        // WAV has no capture timestamp. Prefix silence from the shared FFmpeg
        // launch epoch to this endpoint's start so its samples keep that offset.
        let preroll_frames = (capture_epoch.elapsed().as_nanos() * fmt.nSamplesPerSec as u128) / 1_000_000_000;
        let preroll_bytes = preroll_frames.saturating_mul(block_align as u128);
        if preroll_bytes > MAX_RIFF_DATA as u128 {
            let _ = client.Stop();
            CoTaskMemFree(Some(mix_format as *const _));
            return Err("La inicialización de audio superó el límite de tamaño WAV (4 GB).".to_owned());
        }
        let preroll_bytes = preroll_bytes as u64;
        if let Err(error) = write_silence(&mut file, preroll_bytes) {
            let _ = client.Stop();
            CoTaskMemFree(Some(mix_format as *const _));
            return Err(format!("No se pudo alinear el inicio del WAV de {}: {error}", kind.label()));
        }
        let _ = ready.send(Ok(()));
        let mut bytes_written = preroll_bytes;
        let mut buffer_error = None;
        while !stop.load(Ordering::Acquire) {
            match capture.GetNextPacketSize() {
                Ok(0) => thread::sleep(Duration::from_millis(6)),
                Ok(_) => loop {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut::<u8>(), 0u32, 0u32);
                    if let Err(error) = capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) {
                        buffer_error = Some(format!("Se perdió el dispositivo de {} durante la captura: {error}", kind.label()));
                        break;
                    }
                    let byte_count = frames as usize * block_align;
                    if bytes_written + byte_count as u64 > MAX_RIFF_DATA {
                        let _ = capture.ReleaseBuffer(frames);
                        buffer_error = Some("La captura de audio superó el límite de tamaño WAV (4 GB).".to_owned());
                        break;
                    }
                    let is_paused = paused.load(Ordering::Acquire);
                    let write_result = if is_paused
                        || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0
                        || data.is_null()
                    {
                        write_silence(&mut file, byte_count as u64)
                    } else {
                        let samples = std::slice::from_raw_parts(data, byte_count);
                        file.write_all(samples)
                    };
                    let release_result = capture.ReleaseBuffer(frames);
                    if let Err(error) = write_result {
                        buffer_error = Some(format!("No se pudo escribir el WAV de {}: {error}", kind.label()));
                        break;
                    }
                    if let Err(error) = release_result {
                        buffer_error = Some(format!("No se pudo liberar el búfer de {}: {error}", kind.label()));
                        break;
                    }
                    bytes_written += byte_count as u64;
                    if stop.load(Ordering::Acquire) { break; }
                    match capture.GetNextPacketSize() {
                        Ok(0) => break,
                        Ok(_) => continue,
                        Err(error) => {
                            buffer_error = Some(format!("Se perdió el dispositivo de {} durante la captura: {error}", kind.label()));
                            break;
                        }
                    }
                },
                Err(error) => {
                    buffer_error = Some(format!("Se perdió el dispositivo de {} durante la captura: {error}", kind.label()));
                    break;
                }
            }
            if buffer_error.is_some() { break; }
        }
        let stop_result = client.Stop();
        CoTaskMemFree(Some(mix_format as *const _));
        finalize_wav(&mut file, bytes_written)
            .map_err(|e| format!("No se pudo finalizar el WAV de {}: {e}", kind.label()))?;
        if let Some(error) = buffer_error { return Err(error); }
        stop_result.map_err(|e| format!("No se pudo cerrar WASAPI para {}: {e}", kind.label()))?;
        Ok(())
    })();
    if let Err(error) = &result { let _ = ready.send(Err(error.clone())); }
    result
}

fn write_silence(file: &mut File, mut byte_count: u64) -> std::io::Result<()> {
    const ZERO_CHUNK: [u8; 64 * 1024] = [0; 64 * 1024];
    while byte_count > 0 {
        let chunk = byte_count.min(ZERO_CHUNK.len() as u64) as usize;
        file.write_all(&ZERO_CHUNK[..chunk])?;
        byte_count -= chunk as u64;
    }
    Ok(())
}

fn create_wav(path: &Path, mix_format: *mut WAVEFORMATEX, fmt: WAVEFORMATEX, block_align: usize) -> Result<File, String> {
    let format_size = std::mem::size_of::<WAVEFORMATEX>() + fmt.cbSize as usize;
    if format_size > 4096 {
        return Err("WASAPI devolvió una extensión de formato WAV demasiado grande.".to_owned());
    }
    let format_bytes = unsafe { std::slice::from_raw_parts(mix_format as *const u8, format_size) };
    let padded_format_size = format_size + (format_size & 1);
    let riff_size = 4usize + 8 + padded_format_size + 8;
    let mut file = OpenOptions::new().create(true).truncate(true).write(true).read(true)
        .open(path).map_err(|e| format!("No se pudo crear {}: {e}", path.display()))?;
    file.write_all(b"RIFF").and_then(|_| file.write_all(&(riff_size as u32).to_le_bytes()))
        .and_then(|_| file.write_all(b"WAVEfmt "))
        .and_then(|_| file.write_all(&(format_size as u32).to_le_bytes()))
        .and_then(|_| file.write_all(format_bytes))
        .map_err(|e| format!("No se pudo escribir la cabecera WAV: {e}"))?;
    if format_size & 1 != 0 { file.write_all(&[0]).map_err(|e| e.to_string())?; }
    file.write_all(b"data\0\0\0\0").map_err(|e| e.to_string())?;
    let _ = block_align;
    Ok(file)
}

fn finalize_wav(file: &mut File, data_size: u64) -> std::io::Result<()> {
    let size = data_size as u32;
    let riff_size = file.metadata()?.len().saturating_sub(8) as u32;
    // RIFF size is total file length minus eight; the data payload follows the fmt chunk.
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&riff_size.to_le_bytes())?;
    let header = file.metadata()?.len() - data_size;
    file.seek(SeekFrom::Start(header - 4))?;
    file.write_all(&size.to_le_bytes())?;
    file.flush()?;
    Ok(())
}
