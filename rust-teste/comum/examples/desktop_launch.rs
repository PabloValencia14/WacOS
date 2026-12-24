// Interactive Windows smoke test. Run with Explorer active, optionally from
// an elevated console. The second instance must belong to the desktop.
use comum::windows::Win32::{
    Foundation::CloseHandle,
    System::Diagnostics::ToolHelp::*,
    UI::{Shell::IsUserAnAdmin, WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId}},
};
use std::{env, fs, time::Duration};

fn main() {
    if env::args().nth(1).as_deref() == Some("--child") {
        assert_eq!(env::args().nth(2).as_deref(), Some("two words"));
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
            let mut item = PROCESSENTRY32W::default();
            item.dwSize = std::mem::size_of_val(&item) as u32;
            Process32FirstW(snapshot, &mut item).unwrap();
            while item.th32ProcessID != std::process::id() {
                Process32NextW(snapshot, &mut item).unwrap();
            }
            CloseHandle(snapshot).unwrap();
            let mut desktop = 0;
            GetWindowThreadProcessId(GetShellWindow(), Some(&mut desktop));
            let report = format!("parent={} explorer={} elevated={}", item.th32ParentProcessID, desktop, IsUserAnAdmin().as_bool());
            assert!(env::current_dir().unwrap().file_name().unwrap().to_string_lossy().starts_with("WacOS launch test "));
            fs::write("pending.txt", report).unwrap();
            fs::rename("pending.txt", "result.txt").unwrap();
        }
        return;
    }
    let dir = env::temp_dir().join(format!("WacOS launch test {}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let result = dir.join("result.txt");
    println!("Launcher elevated={}", unsafe { IsUserAnAdmin().as_bool() });
    assert!(comum::explorer_launch::open(env::current_exe().unwrap().to_str().unwrap(),
        "--child \"two words\"", dir.to_str().unwrap(), "open", 0));
    for _ in 0..100 {
        if let Ok(report) = fs::read_to_string(&result) {
            if report.is_empty() { continue; }
            println!("{report}");
            fs::remove_file(result).unwrap();
            fs::remove_dir(dir).unwrap();
            let values: Vec<_> = report.split_whitespace().map(|s| s.split_once('=').unwrap().1).collect();
            assert_eq!(values[0], values[1]);
            assert_eq!(values[2], "false");
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("Desktop launch failed or working directory was not preserved");
}
