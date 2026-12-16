#[test]
fn rejects_empty_and_truncated_images() {
    assert!(comum::live_text::recognize(&[],0,0).is_none());
    assert!(comum::live_text::recognize(&[255;8],2,2).is_none());
    assert!(comum::live_text::recognize(&[],u32::MAX,u32::MAX).is_none());
}

#[test]
#[ignore = "Requires a local Windows OCR language and an 800x160 BGRA sample containing TEST 1234"]
fn read_synthetic_ocr_sample() {
    use comum::windows::Win32::System::Com::{CoInitializeEx,COINIT_MULTITHREADED,CoUninitialize};
    let bytes = std::fs::read(std::env::var_os("WACOS_OCR_SAMPLE").unwrap()).unwrap();
    unsafe { CoInitializeEx(None,COINIT_MULTITHREADED).ok().unwrap(); }
    let text = comum::live_text::recognize(&bytes,800,160).unwrap().join(" ");
    unsafe { CoUninitialize(); }
    assert!(text.to_uppercase().contains("TEST") && text.contains("1234"), "{text}");
}
