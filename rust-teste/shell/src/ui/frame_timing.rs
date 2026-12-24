use std::mem::size_of;
use std::time::{Duration, Instant};

use comum::windows::core::{PCWSTR, Result};
use comum::windows::Win32::Foundation::HWND;
use comum::windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use comum::windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};
use comum::windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW, ENUM_CURRENT_SETTINGS, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};

const RECHECK_INTERVAL: Duration = Duration::from_secs(1);
const MIN_BLOCKING_WAIT: Duration = Duration::from_micros(250);
const TIMER_FALLBACK: Duration = Duration::from_millis(16);

fn desktop_outputs(factory: &IDXGIFactory1) -> impl Iterator<Item = (HMONITOR, IDXGIOutput)> + '_ {
    (0..)
        .map_while(|index| unsafe { factory.EnumAdapters1(index).ok() })
        .flat_map(|adapter| {
            (0..)
                .map_while(move |index| unsafe { adapter.EnumOutputs(index).ok() })
                .filter_map(|output| {
                    let desc = unsafe { output.GetDesc().ok()? };
                    (desc.AttachedToDesktop.as_bool() && !desc.Monitor.0.is_null())
                        .then_some((desc.Monitor, output))
                })
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DisplayMode {
    device: [u16; 32],
    extent: (u32, u32),
    bits_per_pixel: u32,
    flags: u32,
    orientation: u32,
    hz: u32,
}

fn display_mode(monitor: HMONITOR) -> Option<DisplayMode> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool()
            || !EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool()
        {
            return None;
        }
        Some(DisplayMode {
            device: info.szDevice,
            extent: (mode.dmPelsWidth, mode.dmPelsHeight),
            bits_per_pixel: mode.dmBitsPerPel,
            flags: mode.Anonymous2.dmDisplayFlags,
            orientation: mode.Anonymous1.Anonymous2.dmDisplayOrientation.0,
            hz: mode.dmDisplayFrequency,
        })
    }
}

fn compositor_hz() -> f64 {
    let mut timing = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing) }.is_ok()
        && timing.rateRefresh.uiDenominator != 0
    {
        return timing.rateRefresh.uiNumerator as f64 / timing.rateRefresh.uiDenominator as f64;
    }
    60.0
}

fn timed_wait(wait: impl FnOnce() -> Result<()>) -> Option<Duration> {
    let start = Instant::now();
    wait().ok()?;
    Some(start.elapsed())
}

fn wait_for_tick(mut attempt: impl FnMut() -> Option<Duration>) -> bool {
    // The first wait can start just before a real blank. A second immediate return
    // indicates an output or compositor that is no longer pacing the thread.
    for _ in 0..2 {
        let Some(elapsed) = attempt() else { return false };
        if elapsed >= MIN_BLOCKING_WAIT {
            return true;
        }
    }
    false
}

fn wait_for_output(output: &IDXGIOutput) -> bool {
    wait_for_tick(|| timed_wait(|| unsafe { output.WaitForVBlank() }))
}

pub(super) fn light_mode_stride(hz: f64) -> u32 {
    if hz > 75.0 {
        (hz / 60.0).round() as u32
    } else {
        1
    }
}

// Use an integral number of refreshes instead of a coarse millisecond gate.
// In particular, never stack a battery cap on top of the light-mode divisor.
pub(super) fn frame_stride(hz: f64, light: bool, battery_limit: bool) -> u32 {
    if battery_limit {
        (hz / 30.0).round().max(1.0) as u32
    } else if light {
        light_mode_stride(hz)
    } else {
        1
    }
}

/// Owned by one frame-clock thread. Retains the selected output across frames
/// and animation runs, with no display queries while parked.
pub(crate) struct VBlankClock {
    monitor: HMONITOR,
    mode: Option<DisplayMode>,
    factory: Option<IDXGIFactory1>,
    output: Option<IDXGIOutput>,
    recheck_at: Instant,
    fallback_hz: f64,
}

impl VBlankClock {
    pub(crate) fn new() -> Self {
        Self {
            monitor: HMONITOR::default(),
            mode: None,
            factory: None,
            output: None,
            recheck_at: Instant::now(),
            fallback_hz: 60.0,
        }
    }

    pub(super) fn recheck_on_next_frame(&mut self) {
        self.recheck_at = Instant::now();
    }

    fn refresh(&mut self, monitor: HMONITOR, now: Instant) {
        let moved = self.monitor != monitor;
        let mode = display_mode(monitor);
        let mode_changed = !moved && self.mode != mode;
        let factory_stale = self
            .factory
            .as_ref()
            .is_none_or(|factory| unsafe { !factory.IsCurrent().as_bool() });
        if factory_stale || mode_changed || self.output.is_none() {
            self.factory = unsafe { CreateDXGIFactory1().ok() };
            self.output = None;
        }
        if moved || self.output.is_none() {
            self.output = self.factory.as_ref().and_then(|factory| {
                desktop_outputs(factory)
                    .find(|(candidate, _)| *candidate == monitor)
                    .map(|(_, output)| output)
            });
        }
        self.monitor = monitor;
        self.mode = mode;
        self.recheck_at = now + RECHECK_INTERVAL;
        if self.output.is_none() {
            self.fallback_hz = compositor_hz();
        }
    }

    pub(crate) fn wait(&mut self, monitor: HMONITOR) -> f64 {
        let now = Instant::now();
        if self.monitor != monitor || now >= self.recheck_at {
            self.refresh(monitor, now);
        }
        if let Some(output) = self.output.as_ref() {
            if wait_for_output(output) {
                return self
                    .mode
                    .filter(|mode| mode.hz > 1)
                    .map_or(60.0, |mode| f64::from(mode.hz));
            }
            self.output = None;
            self.recheck_at = Instant::now() + RECHECK_INTERVAL;
            self.fallback_hz = compositor_hz();
        }
        if wait_for_tick(|| timed_wait(|| unsafe { DwmFlush() })) {
            return self.fallback_hz;
        }
        std::thread::sleep(TIMER_FALLBACK);
        60.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_mode_uses_the_refresh_rate_of_the_source() {
        for (hz, stride) in [(60.0, 1), (75.0, 1), (120.0, 2), (144.0, 2), (165.0, 3), (240.0, 4)] {
            assert_eq!(light_mode_stride(hz), stride);
        }
    }

    #[test]
    fn battery_cadence_uses_whole_refreshes() {
        for (hz, stride) in [(60.0, 2), (77.0, 3), (84.0, 3), (120.0, 4), (165.0, 6)] {
            assert_eq!(frame_stride(hz, false, false), 1);
            assert_eq!(frame_stride(hz, true, false), light_mode_stride(hz));
            assert_eq!(frame_stride(hz, false, true), stride);
            assert_eq!(frame_stride(hz, true, true), stride);
        }
    }

    #[test]
    fn a_single_immediate_return_can_precede_a_real_tick() {
        let mut waits = [Some(Duration::ZERO), Some(Duration::from_millis(4))].into_iter();
        assert!(wait_for_tick(|| waits.next().unwrap()));
    }

    #[test]
    fn a_failed_or_repeatedly_immediate_wait_requires_fallback() {
        assert!(!wait_for_tick(|| None));
        assert!(!wait_for_tick(|| Some(Duration::ZERO)));
    }

    #[test]
    #[ignore = "requires an interactive Windows display session"]
    fn measure_connected_output_vblanks() {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().expect("create DXGI factory") };
        let outputs: Vec<_> = desktop_outputs(&factory).collect();
        assert!(!outputs.is_empty(), "DXGI found no outputs attached to the desktop");
        const SAMPLES: u32 = 90;
        let mut failed = false;
        for (monitor, output) in outputs {
            let desc = unsafe { output.GetDesc().expect("read output description") };
            let name = String::from_utf16_lossy(&desc.DeviceName);
            let name = name.trim_end_matches('\0');
            let nominal = display_mode(monitor).map_or(0, |mode| mode.hz);
            if !wait_for_output(&output) {
                eprintln!("{name} ({nominal} Hz): DXGI did not wait for the first vblank");
                failed = true;
                continue;
            }
            let start = Instant::now();
            let samples = (0..SAMPLES).take_while(|_| wait_for_output(&output)).count();
            let hz = samples as f64 / start.elapsed().as_secs_f64();
            println!("{name} ({nominal} Hz): {samples}/{SAMPLES} waits, measured {hz:.2} Hz");
            failed |= samples != SAMPLES as usize;
        }
        assert!(!failed, "one or more outputs failed the DXGI vblank diagnostic");
    }
}
