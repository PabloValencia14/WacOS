use windows::core::{Interface, BSTR, VARIANT};
use windows::Win32::{System::Com::*, UI::Shell::*};

// Use the desktop's dispatch object. Creating Shell.Application in the caller
// can launch applications inside the caller's job and with its elevation.
pub fn launch(file: &str, args: &str, dir: &str, verb: &str, show: i32) -> windows::core::Result<()> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let result = (|| {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let empty = VARIANT::default();
            let mut hwnd = 0;
            let desktop = windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
            let services: IServiceProvider = desktop.cast()?;
            let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser)?;
            let view = browser.QueryActiveShellView()?;
            let folder: IShellFolderViewDual = view.GetItemObject::<IDispatch>(SVGIO_BACKGROUND)?.cast()?;
            let shell: IShellDispatch2 = folder.Application()?.cast()?;
            shell.ShellExecute(&BSTR::from(file), &VARIANT::from(args), &VARIANT::from(dir), &VARIANT::from(verb), &VARIANT::from(show))
        })();
        if init.is_ok() { CoUninitialize(); }
        result
    }
}

// Standalone installations can deliberately run without an Explorer desktop.
// Never retry a failed desktop dispatch locally under the elevated shell token.
pub fn open(file: &str, args: &str, dir: &str, verb: &str, show: i32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, SHOW_WINDOW_CMD};
    use windows::core::{HSTRING, PCWSTR};
    if file.is_empty() { return false; }
    unsafe {
        if !GetShellWindow().0.is_null() || IsUserAnAdmin().as_bool() {
            return launch(file, args, dir, verb, show).is_ok();
        }
        let optional = |s: &HSTRING| if s.is_empty() { PCWSTR::null() } else { PCWSTR(s.as_ptr()) };
        let (v, a, d) = (HSTRING::from(verb), HSTRING::from(args), HSTRING::from(dir));
        ShellExecuteW(None, optional(&v), &HSTRING::from(file), optional(&a), optional(&d), SHOW_WINDOW_CMD(show)).0 as isize > 32
    }
}
