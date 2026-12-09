//! Opt-in webcam mirror. Frames are local, ephemeral, and never written to disk.
use comum::windows::core::*;
use comum::windows::Devices::Enumeration::{DeviceClass, DeviceInformation};
use comum::windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, BitmapSize, SoftwareBitmap};
use comum::windows::Media::Capture::{MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference, MediaCaptureSharingMode, StreamingCaptureMode};
use comum::windows::Media::Capture::Frames::{MediaFrameReaderStartStatus, MediaFrameSourceKind};
use comum::windows::Storage::Streams::{Buffer, DataReader};
use comum::windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::Duration;

#[derive(Debug)]
pub struct Frame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static SEQ: AtomicU64 = AtomicU64::new(0);
static STATUS: AtomicU8 = AtomicU8::new(0); // off, starting, running, unavailable
static FRAME: Mutex<Option<Arc<Frame>>> = Mutex::new(None);
static CAPTURE_LOCK: Mutex<()> = Mutex::new(());
// Plain strings can cross threads; WinRT capture objects stay on the worker.
static CAMERAS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static SELECTED: Mutex<Option<String>> = Mutex::new(None);

pub fn camera_choice() -> Option<(String, usize)> {
    let cameras = CAMERAS.lock().unwrap();
    let selected = SELECTED.lock().unwrap();
    let name = cameras.iter().find(|(id, _)| Some(id) == selected.as_ref())?.1.clone();
    Some((name, cameras.len()))
}

pub fn next_camera() {
    if !active() { return; }
    {
        let cameras = CAMERAS.lock().unwrap();
        if cameras.len() < 2 { return; }
        let mut selected = SELECTED.lock().unwrap();
        let index = cameras.iter().position(|(id, _)| Some(id) == selected.as_ref()).unwrap_or(0);
        *selected = Some(cameras[(index + 1) % cameras.len()].0.clone());
    }
    stop();
    start();
}

pub fn active() -> bool { ACTIVE.load(Ordering::Acquire) }
pub fn status() -> u8 { STATUS.load(Ordering::Acquire) }
pub fn snapshot() -> Option<Arc<Frame>> { FRAME.lock().unwrap().clone() }
fn current(generation: u64) -> bool {
    active() && GENERATION.load(Ordering::Acquire) == generation
}

pub fn stop() {
    ACTIVE.store(false, Ordering::Release);
    GENERATION.fetch_add(1, Ordering::AcqRel);
    *FRAME.lock().unwrap() = None;
    STATUS.store(0, Ordering::Release);
}

pub fn start() {
    if ACTIVE.swap(true, Ordering::AcqRel) { return; }
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    *FRAME.lock().unwrap() = None;
    STATUS.store(1, Ordering::Release);
    std::thread::spawn(move || {
        let _lock = CAPTURE_LOCK.lock().unwrap();
        if !current(generation) { return; }
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        let ok = initialized && capture(generation).is_ok();
        if initialized { unsafe { RoUninitialize(); } }
        if current(generation) && !ok {
            STATUS.store(3, Ordering::Release);
            *FRAME.lock().unwrap() = None;
        }
    });
}

fn capture(generation: u64) -> Result<()> {
    let capture = MediaCapture::new()?;
    let result = (|| -> Result<()> {
        let settings = MediaCaptureInitializationSettings::new()?;
        // Enumerate only after the user explicitly enables the mirror.
        if let Ok(devices) = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture).and_then(|op| op.get()) {
            let cameras: Vec<(String, String)> = devices.into_iter().filter_map(|d| {
                if !d.IsEnabled().ok()? { return None; }
                Some((d.Id().ok()?.to_string(), d.Name().ok()?.to_string()))
            }).collect();
            if !current(generation) { return Ok(()); }
            let mut list = CAMERAS.lock().unwrap();
            let mut selected = SELECTED.lock().unwrap();
            if !cameras.iter().any(|(id, _)| Some(id) == selected.as_ref()) {
                *selected = cameras.first().map(|(id, _)| id.clone());
            }
            *list = cameras;
            if let Some(id) = selected.as_ref() {
                settings.SetVideoDeviceId(&HSTRING::from(id.as_str()))?;
            }
        } else {
            CAMERAS.lock().unwrap().clear();
        }
        settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
        settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
        settings.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly)?;
        capture.InitializeWithSettingsAsync(&settings)?.get()?;
        if !current(generation) { return Ok(()); }
        let mut source = None;
        for pair in capture.FrameSources()? {
            let item = pair.Value()?;
            if item.Info()?.SourceKind()? == MediaFrameSourceKind::Color {
                source = Some(item);
                break;
            }
        }
        let source = source.ok_or_else(|| Error::from_hresult(HRESULT(0x80004005u32 as i32)))?;
        let reader = capture.CreateFrameReaderWithSubtypeAndSizeAsync(
            &source, &HSTRING::from("BGRA8"), BitmapSize { Width: 320, Height: 240 })
            .and_then(|op| op.get())
            .or_else(|_| capture.CreateFrameReaderAsync(&source).and_then(|op| op.get()))?;
        if reader.StartAsync()?.get()? != MediaFrameReaderStartStatus::Success {
            let _ = reader.Close();
            return Err(Error::from_hresult(HRESULT(0x80004005u32 as i32)));
        }
        if current(generation) { STATUS.store(2, Ordering::Release); }
        while current(generation) {
            if let Ok(reference) = reader.TryAcquireLatestFrame() {
                let frame = reference.VideoMediaFrame()
                    .and_then(|video| video.SoftwareBitmap())
                    .and_then(|bitmap| {
                        let converted = SoftwareBitmap::ConvertWithAlpha(&bitmap, BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore);
                        let _ = bitmap.Close();
                        converted
                    });
                if let Ok(bitmap) = frame {
                    let result = (|| -> Result<Frame> {
                        let width = bitmap.PixelWidth()?.max(0) as u32;
                        let height = bitmap.PixelHeight()?.max(0) as u32;
                        if width == 0 || height == 0 || width > 1920 || height > 1080 {
                            return Err(Error::from_hresult(HRESULT(0x80004005u32 as i32)));
                        }
                        let count = width * height * 4;
                        let buf = Buffer::Create(count)?;
                        buf.SetLength(count)?;
                        bitmap.CopyToBuffer(&buf)?;
                        let mut pixels = vec![0u8; count as usize];
                        DataReader::FromBuffer(&buf)?.ReadBytes(&mut pixels)?;
                        for pixel in pixels.chunks_exact_mut(4) { pixel[3] = 255; }
                        Ok(Frame { seq: SEQ.fetch_add(1, Ordering::Relaxed) + 1, width, height, pixels })
                    })();
                    let _ = bitmap.Close();
                    if let Ok(frame) = result {
                        let mut slot = FRAME.lock().unwrap();
                        if current(generation) { *slot = Some(Arc::new(frame)); }
                    }
                }
                let _ = reference.Close();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = reader.StopAsync().and_then(|op| op.get());
        let _ = reader.Close();
        Ok(())
    })();
    let _ = capture.Close();
    result
}
