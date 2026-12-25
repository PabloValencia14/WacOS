//! Cantos das janelas pelo próprio Windows (09/12/2026): o DWM arredonda e recorta todas as janelas com 8 px; o
//! WacOSCantos.exe (apps/cantos), rodando como administrador por uma tarefa agendada, troca esse raio pelo do tema
//! (16 pt no Tahoe e no Golden Gate, 12 no Sequoia). Assim os apps que desenham pela placa de vídeo (Chrome, Electron)
//! ficam com o canto do Mac sem sobra, com a borda e a sombra do Windows acompanhando. Ligado por `cantos_dwm=1`.
//! Aqui fica o que o Shell e os Ajustes precisam: saber se o ajudante instalado é o desta versão e pedir a instalação.
use std::path::PathBuf;

/// muda quando o ajudante muda: o Shell/Ajustes pedem a instalação de novo (UAC) só quando não bate
pub const VERSAO: &str = "3";
/// na raiz do Agendador (numa pasta própria o schtasks /Create falhou com "caminho não encontrado")
pub const TAREFA: &str = "WacOS Cantos";

/// Auto-reset event owned by the Shell: Windows (UIPI) blocks its messages to an elevated FancyZones, so the elevated
/// helper sends the fixed "work area changed" message instead. It carries no data.
const FANCYZONES_EVENT: windows::core::PCWSTR = windows::core::w!("Local\\WacOSFancyZonesWorkArea");
pub const HELPER_MUTEX: windows::core::PCWSTR = windows::core::w!("Local\\WacOSCantos");

fn helper_running() -> bool {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, HELPER_MUTEX) } {
        Ok(h) => {
            let _ = unsafe { CloseHandle(h) };
            true
        }
        // created by an elevated process: it exists, but the Shell cannot open it
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}
/// Shell side: asks the helper to notify FancyZones. False when no helper of this version is running.
pub fn request_fancyzones_notice() -> bool {
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};
    static EVENT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let event = *EVENT.get_or_init(|| unsafe { CreateEventW(None, false, false, FANCYZONES_EVENT) }.map_or(0, |h| h.0 as isize));
    event != 0 && instalado() && helper_running() && unsafe { SetEvent(windows::Win32::Foundation::HANDLE(event as *mut _)) }.is_ok()
}
/// Helper side: waits up to `ms` for a Shell request.
pub fn wait_fancyzones_request(ms: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenEventW, WaitForSingleObject, SYNCHRONIZATION_SYNCHRONIZE};
    unsafe {
        let Ok(event) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, FANCYZONES_EVENT) else {
            std::thread::sleep(std::time::Duration::from_millis(ms.into()));
            return false;
        };
        let requested = WaitForSingleObject(event, ms) == WAIT_OBJECT_0;
        let _ = CloseHandle(event);
        requested
    }
}

/// pasta só de administrador (o ajudante roda elevado: não pode ficar onde o usuário escreve)
pub fn pasta() -> PathBuf {
    let pf = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).unwrap_or_else(|| "C:\\Program Files".into());
    PathBuf::from(pf).join("WacOS")
}
/// o ajudante desta versão já está instalado (a tarefa é criada junto com o arquivo de versão)
pub fn instalado() -> bool {
    std::fs::read_to_string(pasta().join("versao.txt")).map(|s| s.trim() == VERSAO).unwrap_or(false)
}
/// o raio que o tema pede (em pontos, como o DWM usa antes da escala do monitor); 8 = o do Windows
pub fn raio_do_tema(ajustes: &std::collections::BTreeMap<String, String>) -> f32 {
    let v = |k: &str| ajustes.get(k).map(|s| s.as_str()) == Some("1");
    if !v("cantos_dwm") {
        8.0
    } else if v("liquid_glass") {
        16.0
    } else {
        12.0
    }
}
/// janelas maximizadas também arredondadas, como no Mac (`cantos_maximizada`, ligado por padrão junto com os cantos)
pub fn maximizada(ajustes: &std::collections::BTreeMap<String, String>) -> bool {
    ajustes.get("cantos_dwm").map(|s| s.as_str()) == Some("1") && ajustes.get("cantos_maximizada").map(|s| s.as_str()) != Some("0")
}
/// pede a instalação (UAC) quando ligado e o ajudante instalado não é o desta versão. Devolve false se o usuário
/// recusou o UAC ou o ajudante não está ao lado deste programa
pub fn instalar_se_preciso() -> bool {
    if instalado() {
        return true;
    }
    let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("WacOSCantos.exe"))).filter(|p| p.exists()) else {
        return false;
    };
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let (verbo, arq, args) = (crate::wz("runas"), crate::wz(&exe.to_string_lossy()), crate::wz("--instalar"));
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: crate::pc(&verbo),
        lpFile: crate::pc(&arq),
        lpParameters: crate::pc(&args),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut sei).is_err() {
            return false; // recusado no UAC
        }
        let hp = sei.hProcess; // cópia: no x86 a estrutura é compactada (packed)
        if !hp.is_invalid() {
            let _ = windows::Win32::System::Threading::WaitForSingleObject(hp, 30000);
            let _ = windows::Win32::Foundation::CloseHandle(hp);
        }
    }
    instalado()
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};

    #[test]
    fn helper_takes_each_request_once() {
        assert!(!wait_fancyzones_request(1));
        unsafe {
            let event = CreateEventW(None, false, false, FANCYZONES_EVENT).unwrap();
            assert!(!wait_fancyzones_request(1));
            SetEvent(event).unwrap();
            assert!(wait_fancyzones_request(1000));
            assert!(!wait_fancyzones_request(1));
            let _ = CloseHandle(event);
        }
    }
}
