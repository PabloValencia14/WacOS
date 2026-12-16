//! Offline text recognition for premultiplied BGRA images.
pub fn recognize(px: &[u8], w: u32, h: u32) -> Option<Vec<String>> {
    use crate::windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use crate::windows::Media::Ocr::OcrEngine;
    use crate::windows::Storage::Streams::DataWriter;
    let n = (w as usize).checked_mul(h as usize)?;
    if n > 32_000_000 { return None; }
    if n == 0 || px.len() < n * 4 {
        return None;
    }
    // o motor le melhor com fundo opaco: desfaz o pre-multiplicado e poe branco atras
    let mut op = vec![255u8; n * 4];
    for i in 0..n {
        let al = px[i * 4 + 3] as u32;
        for k in 0..3 {
            op[i * 4 + k] = (((px[i * 4 + k] as u32 * 255 + 255 * (255 - al)) + 127) / 255).min(255) as u8;
        }
    }
    let es = DataWriter::new().ok()?;
    es.WriteBytes(&op).ok()?;
    let buf = es.DetachBuffer().ok()?;
    let sb = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32).ok()?;
    let eng = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let res = eng.RecognizeAsync(&sb).ok()?.get().ok()?;
    let linhas = res.Lines().ok()?;
    let mut v = Vec::new();
    for i in 0..linhas.Size().unwrap_or(0) {
        if let Ok(l) = linhas.GetAt(i) {
            if let Ok(t) = l.Text() {
                let t = t.to_string();
                if !t.trim().is_empty() {
                    v.push(t);
                }
            }
        }
    }
    Some(v)
}
