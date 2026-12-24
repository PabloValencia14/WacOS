use super::*;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};

static ROUTES: Mutex<Vec<(String, Arc<AtomicBool>)>> = Mutex::new(Vec::new());
pub(super) static SELECT: AtomicBool = AtomicBool::new(false);

pub(super) fn active(id: &str) -> bool {
    ROUTES.lock().unwrap().iter().any(|(key, flag)| key == id && flag.load(Ordering::Acquire))
}

pub(super) fn stop_all() { for (_, flag) in ROUTES.lock().unwrap().drain(..) { flag.store(false, Ordering::Release); } }
pub(super) fn toggle(id: String) {
    let mut routes = ROUTES.lock().unwrap();
    routes.retain(|(_, flag)| flag.load(Ordering::Acquire));
    if let Some((_, flag)) = routes.iter().find(|(key, _)| key == &id) {
        flag.store(false, Ordering::Release);
        return;
    }
    let flag = Arc::new(AtomicBool::new(true));
    routes.push((id.clone(), flag.clone()));
    drop(routes);
    std::thread::spawn(move || unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = if initialized { mirror(&id, &flag) } else { Err(E_FAIL.into()) };

        if flag.swap(false, Ordering::AcqRel) && result.is_err() {
            crate::atualizacao::avisar("Audio", &quick_share::label("Audio sharing stopped", "Se ha interrumpido la salida compartida", "Saída compartilhada interrompida"));
        }
        if initialized { CoUninitialize(); }
    });
}

unsafe fn source_id(device: &IMMDevice) -> Result<String> {
    let id = device.GetId()?;
    let name = from_w(id.as_wide());
    CoTaskMemFree(Some(id.0.cast()));
    Ok(name)
}

unsafe fn mirror(id: &str, flag: &AtomicBool) -> Result<()> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let source = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let original = source_id(&source)?;
    if original.eq_ignore_ascii_case(id) { return Ok(()); }
    let sink = en.GetDevice(&HSTRING::from(id))?;
    let input: IAudioClient = source.Activate(CLSCTX_ALL, None)?;
    let output: IAudioClient = sink.Activate(CLSCTX_ALL, None)?;
    let fmt = input.GetMixFormat()?;
    let stride = (*fmt).nBlockAlign as usize;
    let init = input.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 1_000_000, 0, fmt, None)
        .and_then(|_| output.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 1_000_000, 0, fmt, None));
    CoTaskMemFree(Some(fmt.cast()));
    init?;
    let cap: IAudioCaptureClient = input.GetService()?;
    let render: IAudioRenderClient = output.GetService()?;
    let capacity = output.GetBufferSize()?;
    input.Start()?;
    output.Start()?;
    let mut check = Instant::now();
    while flag.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(6));
        if check.elapsed() >= Duration::from_millis(350) {
            if source_id(&en.GetDefaultAudioEndpoint(eRender, eConsole)?)? != original { break; }
            if sink.GetState()? != DEVICE_STATE_ACTIVE { return Err(E_FAIL.into()); }
            check = Instant::now();
        }
        while flag.load(Ordering::Acquire) && cap.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let write = (|| -> Result<()> {
                if frames == 0 || frames > capacity.saturating_sub(output.GetCurrentPadding()?) { return Ok(()); }
                let dst = render.GetBuffer(frames)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32;
                if silent == 0 && !data.is_null() {
                    std::ptr::copy_nonoverlapping(data, dst, frames as usize * stride);
                }
                render.ReleaseBuffer(frames, silent)
            })();
            cap.ReleaseBuffer(frames)?;
            write?;
        }
    }
    let _ = input.Stop();
    let _ = output.Stop();
    Ok(())
}
