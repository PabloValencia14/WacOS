//! Manter acordado (como o Amphetamine e o Theine do Mac): o PC não dorme nem apaga a tela enquanto a sessão estiver
//! ligada. Vale por um tempo ou até desligar, e acaba sozinha com a bateria em 20% fora da tomada.
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use comum::windows::Win32::Foundation::HWND;
use comum::windows::Win32::System::Power::*;
use comum::windows::Win32::System::SystemInformation::GetTickCount64;
use comum::windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::log;

/// 0 = desligada; SEM_FIM = até desligar; senão, o GetTickCount64 em que acaba
static ATE: AtomicU64 = AtomicU64::new(0);
static TIMER: AtomicUsize = AtomicUsize::new(0);
const SEM_FIM: u64 = u64::MAX;
const BATERIA_MIN: u8 = 20;
/// o ciclo do botão do notch, em minutos (None = até desligar)
const CICLO: [Option<u64>; 4] = [None, Some(30), Some(60), Some(120)];
static PASSO: AtomicUsize = AtomicUsize::new(0);

pub fn ligada() -> bool {
    ATE.load(Ordering::Relaxed) != 0
}
fn minutos(ate: u64, agora: u64) -> Option<u64> {
    (ate != SEM_FIM).then(|| ate.saturating_sub(agora).div_ceil(60_000))
}
/// "∞" ou o que falta; vazio desligada
pub fn rotulo() -> String {
    let ate = ATE.load(Ordering::Relaxed);
    match (ate, minutos(ate, unsafe { GetTickCount64() })) {
        (0, _) => String::new(),
        (_, None) => "∞".into(),
        (_, Some(m)) if m > 60 => format!("{}:{:02} h", m / 60, m % 60),
        (_, Some(m)) => format!("{m} min"),
    }
}
/// liga por `min` minutos (None = até desligar). Só na thread da interface: o Windows guarda o pedido por thread
pub fn liga(min: Option<u64>) {
    let agora = unsafe { GetTickCount64() };
    if unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) } == EXECUTION_STATE(0) {
        log!("cafeina: o Windows recusou o pedido");
        return;
    }
    ATE.store(min.map_or(SEM_FIM, |m| agora + m * 60_000), Ordering::Relaxed);
    let t = unsafe { SetTimer(HWND::default(), TIMER.load(Ordering::Relaxed), 5000, Some(confere)) };
    TIMER.store(t, Ordering::Relaxed);
    log!("cafeina: ligada");
}
pub fn desliga() {
    PASSO.store(0, Ordering::Relaxed);
    if ATE.swap(0, Ordering::Relaxed) == 0 {
        return;
    }
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS);
        let _ = KillTimer(HWND::default(), TIMER.swap(0, Ordering::Relaxed));
    }
    log!("cafeina: desligada");
}
/// o clique no notch: até desligar, 30 min, 1 h, 2 h, desligada
pub fn proximo() {
    let p = if ligada() { PASSO.load(Ordering::Relaxed) } else { 0 };
    match CICLO.get(p) {
        Some(m) => {
            liga(*m);
            PASSO.store(p + 1, Ordering::Relaxed);
        }
        None => desliga(),
    }
}
fn bateria_no_fim() -> bool {
    let mut ps = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut ps).is_ok() && ps.ACLineStatus == 0 && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= BATERIA_MIN }
}
unsafe extern "system" fn confere(_: HWND, _: u32, _: usize, _: u32) {
    let ate = ATE.load(Ordering::Relaxed);
    if ate == 0 {
        return;
    }
    if GetTickCount64() >= ate || bateria_no_fim() {
        desliga();
        crate::ilha::cafeina_mudou(true);
    } else if ate != SEM_FIM {
        crate::ilha::cafeina_mudou(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remaining_minutes_round_up() {
        assert_eq!(minutos(SEM_FIM, 5), None);
        assert_eq!(minutos(60_001, 0), Some(2));
        assert_eq!(minutos(60_000, 0), Some(1));
        assert_eq!(minutos(10, 500), Some(0));
    }
}
