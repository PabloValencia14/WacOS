//! Prévia das janelas no Dock (issue #467): com o ponteiro parado ~0,6 s sobre um app aberto, um painel acima do
//! ícone (ao lado, com o Dock na esquerda ou na direita) mostra as janelas dele como miniaturas vivas do DWM, com o
//! título embaixo. Clicar numa miniatura traz aquela janela (a minimizada volta). Passar para outro app troca o painel
//! na hora; sair do Dock e do painel fecha. Ajuste `dock_previa` (padrão desligado, Ajustes > Mesa e Dock).
//! Com o ponteiro sobre uma miniatura, o botão vermelho de fechar aparece no canto de cima à esquerda dela: fecha
//! aquela janela (WM_CLOSE, como o X dela) e a tira do painel (pedido de Ren! no Discord).
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::UI::Controls::MARGINS;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{log, shell, ui};

const T_ABRE: usize = 1;
const T_FECHA: usize = 2;
/// aberta: confere a cada 250 ms se o ponteiro ainda está nela ou no Dock (o aviso de saída do Dock nem sempre chega
/// e a miniatura ficava na tela com o ponteiro longe, vídeo de usuário de 02/12)
const T_VIGIA: usize = 3;
/// aparecer e sumir em ~170 ms (opacidade da janela em camadas e das miniaturas; entra subindo 6 pt, como no Mac)
const WM_PREVIEW_FRAME: u32 = WM_APP + 514;
const FADE_MS: f32 = 170.0;
const MAX_JANELAS: usize = 8;
const NAV_NONE: i32 = -1;
const NAV_PREV: i32 = -2;
const NAV_NEXT: i32 = -3;

#[derive(Default)]
struct S {
    wnd: HWND,
    rt: Option<ID2D1HwndRenderTarget>,
    tf: Option<IDWriteTextFormat>,
    /// o que está aberto: (janela, título)
    wins: Vec<(HWND, String)>,
    thumbs: Vec<isize>,
    /// as caixas das miniaturas (px da janela) e a faixa do título embaixo de cada uma
    cells: Vec<RECT>,
    titulo_h: i32,
    nav_h: i32,
    hover: i32,
    /// o pedido do Dock ainda não mostrado
    quer: Vec<(HWND, String)>,
    /// lista integral do app, sem truncar as janelas que não cabem na página atual
    lista: Vec<(HWND, String)>,
    pagina: usize,
    por_pagina: usize,
    monitor: HMONITOR,
    monitor_largura: i32,
    tamanho_pref: String,
    nav_hover: i32,
    anchor: POINT,
    pos: i32,
    sc: f32,
    /// tamanho da janela aberta (px), para seguir o ícone sem remontar
    tam: (i32, i32),
    /// opacidade agora (0..1), a de partida, o alvo e quando a animação começou
    alfa: f32,
    alfa0: f32,
    alvo: f32,
    fade_t0: f64,
    closing_at: u64,
    wheel: i32,
    aberto: bool,
    fechando: bool,
    rastreando: bool,
    /// o ponteiro sobre o botão de fechar da miniatura em `hover`
    x_hover: bool,
    /// as janelas que mandamos fechar há pouco (e quando): o Dock ainda as lista até o app fechar de fato
    fechadas: Vec<(HWND, u64)>,
}
static G: Global<Option<S>> = Global::new(None);
fn s() -> &'static mut S {
    G.get().get_or_insert_with(S::default)
}

/// issue #548: quanto o ponteiro fica parado antes de abrir (ms; antes 600 fixo) e o tamanho das miniaturas
fn atraso() -> u32 {
    shell::setting("dock_previa_atraso", "250").parse::<u32>().unwrap_or(250).clamp(0, 2000)
}
fn tamanho_de(pref: &str) -> f32 {
    match pref {
        "p" => 0.6,
        "g" => 1.0,
        _ => 0.8,
    }
}
/// a prévia está na tela (o Dock a faz acompanhar o ícone)
pub fn aberta() -> bool {
    s().aberto
}
/// o temporizador de fechar está contando (ponteiro saiu do painel ou do ícone)
pub fn fechando() -> bool {
    s().fechando
}
/// ligado nos Ajustes (Mesa e Dock > Prévia das janelas)
pub fn ligado() -> bool {
    shell::setting("dock_previa", "0") == "1"
}

fn total_paginas(total: usize, por_pagina: usize) -> usize {
    if total == 0 || por_pagina == 0 { 0 } else { total.div_ceil(por_pagina) }
}
fn intervalo_pagina(total: usize, por_pagina: usize, pagina: usize) -> std::ops::Range<usize> {
    if por_pagina == 0 || total == 0 { return 0..0; }
    let inicio = pagina.min(total_paginas(total, por_pagina) - 1) * por_pagina;
    inicio..(inicio + por_pagina).min(total)
}
fn comparar_ids(a: &[(HWND, String)], b: &[(HWND, String)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.0 == y.0)
}
fn quitar_y_clampar(lista: &mut Vec<(HWND, String)>, hwnd: HWND, pagina: usize, por_pagina: usize) -> usize {
    lista.retain(|w| w.0 != hwnd);
    pagina.min(total_paginas(lista.len(), por_pagina).saturating_sub(1))
}
fn iter_ids_iguais<T: AsRef<str>, I: Iterator<Item = (HWND, T)> + Clone>(mut iter: I, cache: &[(HWND, String)]) -> bool {
    for (hwnd, _) in cache {
        match iter.next() { Some((id, _)) if id == *hwnd => {}, _ => return false }
    }
    iter.next().is_none()
}
fn iter_titulos_mudaram<T: AsRef<str>, I: Iterator<Item = (HWND, T)> + Clone>(iter: I, cache: &[(HWND, String)]) -> bool {
    iter.zip(cache).any(|((_, title), (_, old))| title.as_ref() != old)
}
fn materializa<T: AsRef<str>, I: Iterator<Item = (HWND, T)>>(iter: I) -> Vec<(HWND, String)> {
    iter.map(|(hwnd, title)| (hwnd, title.as_ref().to_owned())).collect()
}
fn prepara_lista<T: AsRef<str>, I: Iterator<Item = (HWND, T)> + Clone>(iter: I, cache: &[(HWND, String)]) -> (bool, bool, Option<Vec<(HWND, String)>>) {
    let same_ids = iter_ids_iguais(iter.clone(), cache);
    let titles_changed = same_ids && iter_titulos_mudaram(iter.clone(), cache);
    let updated = if !same_ids || titles_changed { Some(materializa(iter)) } else { None };
    (same_ids, titles_changed, updated)
}
fn capacidade_pagina(largura: i32, k: f32, f0: f32) -> usize {
    let k = k.max(0.5);
    let pad = (12.0 * k).round() as i32;
    let gap = pad;
    let card = (220.0 * k * f0).round().max(1.0) as i32;
    let disponivel = (largura - 2 * pad - (40.0 * k).round() as i32).max(card);
    (((disponivel + gap) / (card + gap)).max(1) as usize).min(MAX_JANELAS)
}
fn largura_monitor(monitor: HMONITOR) -> i32 {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(monitor, &mut mi); }
    mi.rcMonitor.right - mi.rcMonitor.left
}

fn cria() -> bool {
    let st = s();
    if !st.wnd.0.is_null() {
        return true;
    }
    unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return false };
        let cls = w!("WacOSDockPrevia");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi.into(), lpszClassName: cls, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        st.wnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, cls, w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        if st.wnd.0.is_null() {
            return false;
        }
        crate::apps::ours().push(st.wnd);
        // cantos redondos e o vidro do Windows atrás (o que não for pintado fica com o fundo desfocado)
        let canto: u32 = 2;
        let _ = DwmSetWindowAttribute(st.wnd, DWMWINDOWATTRIBUTE(33), &canto as *const _ as *const _, 4);
        let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(st.wnd, &m);
    }
    true
}

/// o Dock: o ponteiro está sobre um app com estas janelas (vazio = não está sobre um app aberto)
pub fn quer<T: AsRef<str>, I: Iterator<Item = (HWND, T)> + Clone>(wins: I, anchor: POINT, pos: i32, sc: f32) {
    let st = s();
    let agora = agora_ms();
    st.fechadas.retain(|f| agora.saturating_sub(f.1) < 2000);
    let fechadas = &st.fechadas;
    let wins = wins.filter(|w| !fechadas.iter().any(|f| f.0 == w.0));
    if wins.clone().next().is_none() || !ligado() {
        solta();
        return;
    }
    if !cria() {
        return;
    }
    unsafe {
        let _ = KillTimer(st.wnd, T_FECHA);
    }
    st.closing_at = 0;
    let scale = if sc > 0.0 { sc } else { 1.0 };
    let (same_list, titles_changed, updated) = prepara_lista(wins.clone(), &st.lista);
    if let Some(updated) = updated {
        st.lista = updated;
    }
    if !same_list { st.pagina = 0; st.wheel = 0; }
    let old_anchor = st.anchor;
    let old_pos = st.pos;
    let old_scale = st.sc;
    let monitor = unsafe { MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST) };
    let size_pref = shell::setting("dock_previa_tamanho", "m");
    let monitor_changed = monitor != st.monitor;
    let preference_changed = size_pref != st.tamanho_pref;
    let layout_changed = monitor_changed || preference_changed || old_scale.to_bits() != scale.to_bits();
    if monitor_changed {
        st.monitor_largura = largura_monitor(monitor);
        st.monitor = monitor;
    }
    if !same_list || layout_changed || st.por_pagina == 0 {
        st.por_pagina = capacidade_pagina(st.monitor_largura, scale, tamanho_de(&size_pref));
    }
    st.tamanho_pref = size_pref;
    st.anchor = anchor;
    st.pos = pos;
    st.sc = scale;
    st.pagina = st.pagina.min(total_paginas(st.lista.len(), st.por_pagina).saturating_sub(1));
    let range = intervalo_pagina(st.lista.len(), st.por_pagina, st.pagina);
    let page = &st.lista[range];
    if same_list {
        let same_page = comparar_ids(&st.wins, page);
        if st.aberto && same_page {
            if titles_changed { st.wins = page.to_vec(); }
            if layout_changed {
                st.quer = page.to_vec();
                mostra();
            } else {
                if old_anchor != anchor || old_pos != pos { posiciona(true); }
                if titles_changed { let _ = unsafe { InvalidateRect(st.wnd, None, FALSE) }; }
            }
            return;
        }
        if !st.aberto && !st.quer.is_empty() && comparar_ids(&st.quer, &page) {
            if titles_changed { st.quer = page.to_vec(); }
            return;
        }
    }
    st.quer = page.to_vec();
    unsafe {
        // Reverse an in-flight close before its cleanup can erase this request.
        if st.aberto || (st.alvo == 0.0 && IsWindowVisible(st.wnd).as_bool()) {
            mostra(); // já aberto: o do vizinho na hora, como no Mac
        } else {
            SetTimer(st.wnd, T_ABRE, atraso(), None);
        }
    }
}
/// o ponteiro saiu do ícone: fecha logo, a não ser que tenha ido para o painel
pub fn solta() {
    let st = s();
    st.quer.clear();
    if st.wnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = KillTimer(st.wnd, T_ABRE);
        schedule_close();
    }
}
/// some num fade (a janela fica até a opacidade chegar a 0; aí esconde_ja)
pub fn esconde() {
    let st = s();
    if st.wnd.0.is_null() || !st.aberto || !unsafe { IsWindowVisible(st.wnd) }.as_bool() {
        esconde_ja();
        return;
    }
    st.quer.clear();
    st.aberto = false;
    st.fechando = false;
    st.hover = -1;
    unsafe {
        let _ = KillTimer(st.wnd, T_ABRE);
        let _ = KillTimer(st.wnd, T_FECHA);
        let _ = KillTimer(st.wnd, T_VIGIA);
    }
    fade_para(0.0);
}
fn agora_ms() -> u64 {
    unsafe { comum::windows::Win32::System::SystemInformation::GetTickCount64() }
}
fn schedule_close() {
    let st = s();
    if st.aberto && st.closing_at == 0 {
        st.closing_at = agora_ms() + 350;
        if unsafe { SetTimer(st.wnd, T_FECHA, 350, None) } == 0 {
            st.closing_at = 0;
        }
    }
}

fn wheel_page(residual: &mut i32, delta: i16) -> i32 {
    // Precision devices send fractions of a wheel detent. Discard a partial
    // gesture on reversal so that scrolling back responds immediately.
    let d = i32::from(delta);
    if *residual * d < 0 { *residual = 0; }
    *residual += d;
    let pages = *residual / 120;
    *residual %= 120;
    -pages
}

fn preview_alpha(start: f32, target: f32, elapsed_ms: f64) -> f32 {
    let t = (elapsed_ms as f32 / FADE_MS).clamp(0.0, 1.0);
    target + (start - target) * (1.0 - t) * (1.0 - t)
}

fn fade_para(alvo: f32) {
    let st = s();
    st.alfa0 = st.alfa;
    st.alvo = alvo;
    st.fade_t0 = crate::anim::now();
    if crate::anim::reduce_motion() || st.alfa == alvo {
        ui::frame_clock(st.wnd, WM_PREVIEW_FRAME, false);
        st.alfa = alvo;
        if alvo == 0.0 { esconde_ja(); } else { aplica_alfa(); }
    } else {
        ui::frame_clock(st.wnd, WM_PREVIEW_FRAME, true);
    }
}
/// a opacidade na janela e nas miniaturas; entrando, sobe de 6 pt abaixo do lugar
fn aplica_alfa() {
    let st = s();
    let a = st.alfa.clamp(0.0, 1.0);
    unsafe {
        let _ = SetLayeredWindowAttributes(st.wnd, COLORREF(0), (a * 255.0).round() as u8, LWA_ALPHA);
        for &t in &st.thumbs {
            if t != 0 {
                let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_OPACITY, opacity: (a * 255.0).round() as u8, ..Default::default() };
                let _ = DwmUpdateThumbnailProperties(t, &p);
            }
        }
    }
    if st.alvo > 0.5 {
        posiciona(true);
    }
}
/// clique no Dock, arrasto, menu: fecha já, sem fade
fn esconde_ja() {
    let st = s();
    st.quer.clear();
    if st.wnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = KillTimer(st.wnd, T_ABRE);
        let _ = KillTimer(st.wnd, T_FECHA);
        let _ = KillTimer(st.wnd, T_VIGIA);
        ui::frame_clock(st.wnd, WM_PREVIEW_FRAME, false);
        for &t in &st.thumbs {
            let _ = DwmUnregisterThumbnail(t);
        }
        let _ = ShowWindow(st.wnd, SW_HIDE);
    }
    st.thumbs.clear();
    st.wins.clear();
    st.cells.clear();
    st.lista.clear();
    st.pagina = 0;
    st.por_pagina = 0;
    st.nav_hover = NAV_NONE;
    st.aberto = false;
    st.fechando = false;
    st.hover = -1;
    st.rastreando = false;
    st.alfa = 0.0;
    st.alvo = 0.0;
    st.closing_at = 0;
    st.wheel = 0;
    st.x_hover = false;
}

fn fonte() -> Option<IDWriteTextFormat> {
    let st = s();
    if st.tf.is_none() {
        unsafe {
            if let Ok(tf) = ui::dw().CreateTextFormat(&HSTRING::from(ui::family()), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 11.5, w!("")) {
                let _ = comum::cjk::quebrar(&tf, DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = comum::cjk::alinhar(&tf, DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if let Ok(sinal) = ui::dw().CreateEllipsisTrimmingSign(&tf) {
                    let tr_ = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                    let _ = tf.SetTrimming(&tr_, &sinal);
                }
                st.tf = Some(tf);
            }
        }
    }
    st.tf.clone()
}

/// acima do ícone (Dock embaixo), centrada nele como a etiqueta do Mac, ou ao lado (Dock na esquerda/direita); dentro
/// do monitor. `so_mover`: já aberta, só acompanha o ícone
fn posiciona(so_mover: bool) {
    let st = s();
    let (ww, hh) = st.tam;
    if ww <= 0 || hh <= 0 || st.wnd.0.is_null() {
        return;
    }
    let k = st.sc;
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(st.anchor, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    let area = mi.rcMonitor;
    let (mut x, mut y) = match st.pos {
        1 => (st.anchor.x + (6.0 * k) as i32, st.anchor.y - hh / 2),
        2 => (st.anchor.x - ww - (6.0 * k) as i32, st.anchor.y - hh / 2),
        _ => (st.anchor.x - ww / 2, st.anchor.y - hh - (6.0 * k) as i32),
    };
    if st.alvo > 0.5 {
        let travel = ((1.0 - st.alfa.clamp(0.0, 1.0)) * 6.0 * k).round() as i32;
        match st.pos { 1 => x -= travel, 2 => x += travel, _ => y += travel }
    }
    x = x.clamp(area.left + 4, (area.right - ww - 4).max(area.left + 4));
    y = y.clamp(area.top + 4, (area.bottom - hh - 4).max(area.top + 4));
    unsafe {
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, x, y, ww, hh, SWP_NOACTIVATE | if so_mover { SWP_NOSIZE } else { SET_WINDOW_POS_FLAGS(0) });
    }
}
fn mostra() {
    let st = s();
    if st.quer.is_empty() {
        return;
    }
    let novas = std::mem::take(&mut st.quer);
    unsafe {
        for &t in &st.thumbs {
            let _ = DwmUnregisterThumbnail(t);
        }
        st.thumbs.clear();
        // tamanho de cada janela (a minimizada não tem miniatura: o retângulo da última posição)
        let k = st.sc;
        let f0 = tamanho_de(&st.tamanho_pref);
        let (mut bw, mut bh) = (220.0 * k * f0, 140.0 * k * f0);
        let (pad, gap) = ((12.0 * k).round() as i32, (12.0 * k).round() as i32);
        st.titulo_h = (22.0 * k).round() as i32;
        st.nav_h = if total_paginas(st.lista.len(), st.por_pagina) > 1 { (32.0 * k).round() as i32 } else { 0 };
        let n = novas.len() as i32;
        // cabe no monitor (sem passar da área de trabalho): as caixas encolhem
        let mon = MonitorFromPoint(st.anchor, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let area = mi.rcMonitor;
        let cabe = (area.right - area.left - 2 * pad - (n - 1) * gap - (40.0 * k) as i32) as f32;
        if bw * n as f32 > cabe && cabe > 0.0 {
            let f = cabe / (bw * n as f32);
            bw *= f;
            bh *= f;
        }
        let (bwi, bhi) = (bw.round() as i32, bh.round() as i32);
        let ww = 2 * pad + n * bwi + (n - 1) * gap;
        let hh = 2 * pad + st.nav_h + bhi + st.titulo_h;
        st.cells.clear();
        for i in 0..n {
            let x = pad + i * (bwi + gap);
            let top = pad + st.nav_h;
            st.cells.push(RECT { left: x, top, right: x + bwi, bottom: top + bhi });
        }
        st.tam = (ww, hh);
        let escuro: u32 = ui::dark() as u32;
        let _ = DwmSetWindowAttribute(st.wnd, DWMWINDOWATTRIBUTE(20), &escuro as *const _ as *const _, 4);
        let vidro: u32 = 3; // acrílico (Windows 11 22H2+); antes disso o fundo pintado já basta
        let _ = DwmSetWindowAttribute(st.wnd, DWMWINDOWATTRIBUTE(38), &vidro as *const _ as *const _, 4);
        posiciona(false);
        if let Some(rt) = &st.rt {
            let _ = rt.Resize(&D2D_SIZE_U { width: ww as u32, height: hh as u32 });
        }
        let _ = InvalidateRect(st.wnd, None, FALSE);
        for (i, (h, _)) in novas.iter().enumerate() {
            let Ok(th) = DwmRegisterThumbnail(st.wnd, *h) else {
                st.thumbs.push(0);
                continue;
            };
            // a miniatura no meio da caixa, sem deformar
            let src = DwmQueryThumbnailSourceSize(th).unwrap_or_default();
            // um respiro em volta, para o botão de fechar no canto não ficar embaixo da miniatura (o DWM a pinta por cima)
            let ins = (4.0 * k).round() as i32;
            let c0 = st.cells[i];
            let c = RECT { left: c0.left + ins, top: c0.top + ins, right: c0.right - ins, bottom: c0.bottom - ins };
            let (cw, ch) = ((c.right - c.left) as f32, (c.bottom - c.top) as f32);
            let f = if src.cx > 0 && src.cy > 0 { (cw / src.cx as f32).min(ch / src.cy as f32).min(1.0) } else { 1.0 };
            let (tw, th_) = ((src.cx as f32 * f).round() as i32, (src.cy as f32 * f).round() as i32);
            let dst = RECT { left: c.left + ((cw as i32 - tw) / 2), top: c.top + ((ch as i32 - th_) / 2), right: c.left + ((cw as i32 - tw) / 2) + tw, bottom: c.top + ((ch as i32 - th_) / 2) + th_ };
            let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DWM_TNP_OPACITY, rcDestination: dst, fVisible: TRUE, fSourceClientAreaOnly: FALSE, opacity: 255, ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(th, &p);
            st.thumbs.push(th);
        }
        st.wins = novas;
        st.hover = -1;
        st.nav_hover = NAV_NONE;
        st.x_hover = false;
        st.aberto = true;
        st.fechando = false;
        let _ = KillTimer(st.wnd, T_FECHA);
        SetTimer(st.wnd, T_VIGIA, 250, None);
        // já na tela (outro ícone, ou sumindo): só muda e volta a 1, sem piscar; nova: entra do 0
        let visivel = IsWindowVisible(st.wnd).as_bool() && st.alfa > 0.01;
        if !visivel {
            st.alfa = 0.0;
        }
        st.alvo = 1.0;
        aplica_alfa();
        let _ = ShowWindow(st.wnd, SW_SHOWNOACTIVATE);
        fade_para(1.0);
        let _ = InvalidateRect(st.wnd, None, FALSE);
    }
    log!("dock: prévia de {} janela(s)", st.wins.len());
}

fn nav_button_rect(which: i32) -> RECT {
    let st = s();
    let k = st.sc;
    let w = (34.0 * k).round() as i32;
    let h = (26.0 * k).round() as i32;
    let inset = (8.0 * k).round() as i32;
    let left = if which == NAV_PREV { inset } else { st.tam.0 - inset - w };
    let top = (st.nav_h - h) / 2;
    RECT { left, top, right: left + w, bottom: top + h }
}
fn nav_hit(x: i32, y: i32) -> i32 {
    let st = s();
    if st.nav_h == 0 || y < 0 || y >= st.nav_h { return NAV_NONE; }
    for which in [NAV_PREV, NAV_NEXT] {
        let r = nav_button_rect(which);
        if x >= r.left - 4 && x < r.right + 4 && y >= r.top - 3 && y < r.bottom + 3 { return which; }
    }
    NAV_NONE
}
fn muda_pagina(delta: i32) {
    let st = s();
    let total = total_paginas(st.lista.len(), st.por_pagina);
    if total < 2 { return; }
    let pagina = (st.pagina as i32 + delta).clamp(0, total as i32 - 1) as usize;
    if pagina == st.pagina { return; }
    st.pagina = pagina;
    let range = intervalo_pagina(st.lista.len(), st.por_pagina, pagina);
    st.quer = st.lista[range].to_vec();
    mostra();
}

fn pinta() {
    let st = s();
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(st.wnd, &mut rc);
        if st.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: comum::windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: st.wnd, pixelSize: D2D_SIZE_U { width: rc.right as u32, height: rc.bottom as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
            st.rt = ui::d2d().CreateHwndRenderTarget(&props, &hp).ok();
        }
        let Some(rt) = st.rt.clone() else { return };
        let escuro = ui::dark();
        rt.BeginDraw();
        rt.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
        if let Ok(b) = rt.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 0.0), None) {
            let k = st.sc;
            let (wf, hf) = (rc.right as f32, rc.bottom as f32);
            // o fundo: translúcido por cima do vidro do Windows (sem o vidro, ainda dá para ler)
            b.SetColor(&if escuro { col(0.11, 0.11, 0.13, 0.82) } else { col(0.96, 0.96, 0.98, 0.84) });
            rt.FillRoundedRectangle(&rr(rf(0.0, 0.0, wf, hf), 12.0 * k, 12.0 * k), &b);
            b.SetColor(&if escuro { col(0.0, 0.0, 0.0, 0.34) } else { col(0.0, 0.0, 0.0, 0.12) });
            rt.DrawRoundedRectangle(&rr(rf(0.5, 0.5, wf - 0.5, hf - 0.5), 12.0 * k, 12.0 * k), &b, 1.0, None);
            let panel_rim = if escuro {
                [(0.0, col(1.0, 1.0, 1.0, 0.26)), (0.35, col(1.0, 1.0, 1.0, 0.09)), (0.72, col(1.0, 1.0, 1.0, 0.04)), (1.0, col(1.0, 1.0, 1.0, 0.14))]
            } else {
                [(0.0, col(1.0, 1.0, 1.0, 0.78)), (0.35, col(1.0, 1.0, 1.0, 0.28)), (0.72, col(1.0, 1.0, 1.0, 0.14)), (1.0, col(1.0, 1.0, 1.0, 0.42))]
            };
            if let Some(g) = comum::linear(&rt, &panel_rim, pt(0.0, 0.0), pt(0.0, hf)) {
                rt.DrawRoundedRectangle(&rr(rf(1.5, 1.5, wf - 1.5, hf - 1.5), (12.0 * k - 1.0).max(0.0), (12.0 * k - 1.0).max(0.0)), &g, 1.0, None);
            }
            let tf = fonte();
            let pages = total_paginas(st.lista.len(), st.por_pagina);
            if pages > 1 {
                for which in [NAV_PREV, NAV_NEXT] {
                    let r = nav_button_rect(which);
                    let enabled = if which == NAV_PREV { st.pagina > 0 } else { st.pagina + 1 < pages };
                    let hovered = st.nav_hover == which && enabled;
                    let rect = rf(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
                    b.SetColor(&if !enabled {
                        if escuro { col(1.0, 1.0, 1.0, 0.035) } else { col(0.0, 0.0, 0.0, 0.025) }
                    } else if hovered {
                        if escuro { col(1.0, 1.0, 1.0, 0.19) } else { col(0.0, 0.0, 0.0, 0.10) }
                    } else if escuro { col(1.0, 1.0, 1.0, 0.10) } else { col(0.0, 0.0, 0.0, 0.06) });
                    rt.FillRoundedRectangle(&rr(rect, 7.0 * k, 7.0 * k), &b);
                    if let Some(tf) = &tf {
                        b.SetColor(&if enabled { if escuro { col(1.0, 1.0, 1.0, 0.95) } else { col(0.0, 0.0, 0.0, 0.84) } }
                            else if escuro { col(1.0, 1.0, 1.0, 0.30) } else { col(0.0, 0.0, 0.0, 0.28) });
                        let glyph = if which == NAV_PREV { "‹" } else { "›" };
                        rt.SetTransform(&comum::windows::Foundation::Numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                        rt.DrawText(&w(glyph), tf, &rf(rect.left / k, rect.top / k - 1.0, rect.right / k, rect.bottom / k + 1.0), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                        rt.SetTransform(&comum::windows::Foundation::Numerics::Matrix3x2::identity());
                    }
                }
                if let Some(tf) = &tf {
                    b.SetColor(&if escuro { col(1.0, 1.0, 1.0, 0.82) } else { col(0.0, 0.0, 0.0, 0.78) });
                    let counter = format!("{} / {}", st.pagina + 1, pages);
                    let x0 = nav_button_rect(NAV_PREV).right as f32 + 3.0 * k;
                    let x1 = nav_button_rect(NAV_NEXT).left as f32 - 3.0 * k;
                    rt.SetTransform(&comum::windows::Foundation::Numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                    rt.DrawText(&w(&counter), tf, &rf(x0 / k, 0.0, x1 / k, st.nav_h as f32 / k), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    rt.SetTransform(&comum::windows::Foundation::Numerics::Matrix3x2::identity());
                }
            }
            for (i, c) in st.cells.iter().enumerate() {
                let caixa = rf(c.left as f32, c.top as f32, c.right as f32, c.bottom as f32);
                let hovered = i as i32 == st.hover;
                if hovered {
                    let m = 5.0 * k;
                    let hr = rf(caixa.left - m, caixa.top - m, caixa.right + m, caixa.bottom + st.titulo_h as f32);
                    let hrad = 9.0 * k;
                    b.SetColor(&if escuro { col(1.0, 1.0, 1.0, 0.15) } else { col(0.0, 0.0, 0.0, 0.07) });
                    rt.FillRoundedRectangle(&rr(hr, hrad, hrad), &b);
                    b.SetColor(&if escuro { col(0.0, 0.0, 0.0, 0.26) } else { col(0.0, 0.0, 0.0, 0.12) });
                    rt.DrawRoundedRectangle(&rr(hr, hrad, hrad), &b, 1.0, None);
                    let h_stops = if escuro {
                        [(0.0, col(1.0, 1.0, 1.0, 0.48)), (0.45, col(1.0, 1.0, 1.0, 0.22)), (1.0, col(1.0, 1.0, 1.0, 0.32))]
                    } else {
                        [(0.0, col(1.0, 1.0, 1.0, 0.88)), (0.45, col(1.0, 1.0, 1.0, 0.45)), (1.0, col(1.0, 1.0, 1.0, 0.65))]
                    };
                    if let Some(hg) = comum::linear(&rt, &h_stops, pt(0.0, hr.top), pt(0.0, hr.bottom)) {
                        rt.DrawRoundedRectangle(&rr(rf(hr.left + 0.5, hr.top + 0.5, hr.right - 0.5, hr.bottom - 0.5), (hrad - 0.5).max(0.0), (hrad - 0.5).max(0.0)), &hg, 1.0, None);
                    }
                }
                // sombra suave sob cada cartão de miniatura
                let card_rad = 7.0 * k;
                let sh_layers: [(f32, f32, f32); 3] = if escuro {
                    [(3.2 * k, 2.0 * k, 0.06), (1.8 * k, 1.1 * k, 0.10), (0.7 * k, 0.4 * k, 0.14)]
                } else {
                    [(3.2 * k, 2.0 * k, 0.035), (1.8 * k, 1.1 * k, 0.060), (0.7 * k, 0.4 * k, 0.090)]
                };
                for (sp, sdy, a) in sh_layers {
                    b.SetColor(&col(0.0, 0.0, 0.0, a));
                    rt.FillRoundedRectangle(&rr(rf(caixa.left - sp, caixa.top - sp * 0.5 + sdy, caixa.right + sp, caixa.bottom + sp * 0.5 + sdy), card_rad + sp, card_rad + sp), &b);
                }
                // fundo e moldura do cartão (para minimizadas e contorno limpo ao redor da miniatura DWM)
                let sem_thumb = st.thumbs.get(i).copied().unwrap_or(0) == 0 || st.wins.get(i).map(|w| IsIconic(w.0).as_bool()).unwrap_or(false);
                b.SetColor(&if sem_thumb {
                    if escuro { col(1.0, 1.0, 1.0, 0.09) } else { col(0.0, 0.0, 0.0, 0.06) }
                } else if escuro {
                    col(1.0, 1.0, 1.0, 0.04)
                } else {
                    col(0.0, 0.0, 0.0, 0.03)
                });
                rt.FillRoundedRectangle(&rr(caixa, card_rad, card_rad), &b);
                let frame = rf(caixa.left - 0.5 * k, caixa.top - 0.5 * k, caixa.right + 0.5 * k, caixa.bottom + 0.5 * k);
                b.SetColor(&if escuro { col(0.0, 0.0, 0.0, 0.30) } else { col(0.0, 0.0, 0.0, 0.12) });
                rt.DrawRoundedRectangle(&rr(frame, card_rad + 0.5 * k, card_rad + 0.5 * k), &b, 1.0, None);
                b.SetColor(&if hovered {
                    if escuro { col(1.0, 1.0, 1.0, 0.32) } else { col(1.0, 1.0, 1.0, 0.70) }
                } else if escuro {
                    col(1.0, 1.0, 1.0, 0.14)
                } else {
                    col(1.0, 1.0, 1.0, 0.42)
                });
                rt.DrawRoundedRectangle(&rr(caixa, card_rad, card_rad), &b, 1.0, None);
                if i as i32 == st.hover {
                    // o botão de fechar no canto da miniatura (com o "x" escuro, como o semáforo da janela)
                    let (cx, cy, r) = botao_fechar(i);
                    b.SetColor(&comum::semaforo::close());
                    rt.FillEllipse(&ell(pt(cx, cy), r, r), &b);
                    comum::semaforo::gloss(&rt, pt(cx, cy), r, &b);
                    b.SetColor(&col(0.75, 0.2, 0.18, 0.6));
                    rt.DrawEllipse(&ell(pt(cx, cy), r - 0.25, r - 0.25), &b, 0.5, None);
                    b.SetColor(&col(0.30, 0.0, 0.0, if st.x_hover { 0.9 } else { 0.7 }));
                    let q = r * 0.42;
                    draw_strokes(&rt, &b, &[(pt(cx - q, cy - q), pt(cx + q, cy + q)), (pt(cx - q, cy + q), pt(cx + q, cy - q))], 1.2 * k, None);
                }
                if let (Some(tf), Some((_, titulo))) = (&tf, st.wins.get(i)) {
                    b.SetColor(&if escuro { col(1.0, 1.0, 1.0, 0.92) } else { col(0.0, 0.0, 0.0, 0.86) });
                    let t = rf(caixa.left + 4.0 * k, caixa.bottom + 2.0 * k, caixa.right - 4.0 * k, caixa.bottom + st.titulo_h as f32);
                    // o texto em DIP: o alvo está em 96 ppp, então a fonte cresce com a escala
                    rt.SetTransform(&comum::windows::Foundation::Numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                    rt.DrawText(&w(titulo), tf, &rf(t.left / k, t.top / k, t.right / k, t.bottom / k), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                    rt.SetTransform(&comum::windows::Foundation::Numerics::Matrix3x2::identity());
                }
            }
        }
        if rt.EndDraw(None, None).is_err() {
            st.rt = None;
        }
    }
}

fn hit(x: i32, y: i32) -> i32 {
    let st = s();
    for (i, c) in st.cells.iter().enumerate() {
        if x >= c.left - 6 && x < c.right + 6 && y >= c.top - 6 && y < c.bottom + st.titulo_h {
            return i as i32;
        }
    }
    -1
}

/// o centro e o raio (px) do botão de fechar da miniatura `i`: no canto de cima à esquerda, fora da imagem
fn botao_fechar(i: usize) -> (f32, f32, f32) {
    let st = s();
    let k = st.sc;
    let c = st.cells.get(i).copied().unwrap_or_default();
    (c.left as f32 - 2.0 * k, c.top as f32 - 2.0 * k, 6.5 * k)
}
/// o ponteiro sobre o botão de fechar da miniatura com o hover (ele só aparece nela)
fn no_fechar(x: i32, y: i32) -> bool {
    let st = s();
    if st.hover < 0 {
        return false;
    }
    let (cx, cy, r) = botao_fechar(st.hover as usize);
    let (dx, dy) = (x as f32 - cx, y as f32 - cy);
    dx * dx + dy * dy <= (r + 3.0 * st.sc).powi(2)
}
/// fecha a janela `i` (WM_CLOSE, como o X dela: o app ainda pode perguntar se salva) e a tira do painel
fn fecha(i: usize) {
    let st = s();
    let Some((h, _)) = st.wins.get(i).cloned() else { return };
    unsafe {
        if PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0)).is_err() { return; }
    }
    log!("dock: prévia fechou uma janela");
    st.fechadas.push((h, agora_ms()));
    st.pagina = quitar_y_clampar(&mut st.lista, h, st.pagina, st.por_pagina);
    if st.lista.is_empty() {
        esconde();
        return;
    }
    let range = intervalo_pagina(st.lista.len(), st.por_pagina, st.pagina);
    // Remount the current page; keep the page index unless the final page disappeared.
    st.quer = st.lista[range].to_vec();
    mostra();
}

fn ativa(i: usize) {
    let Some((h, _)) = s().wins.get(i).cloned() else { return };
    esconde();
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
    }
    shell::traz_pra_frente(h);
}

fn ponteiro_dentro() -> bool {
    let st = s();
    let mut c = POINT::default();
    let mut r = RECT::default();
    unsafe { GetCursorPos(&mut c).is_ok() && GetWindowRect(st.wnd, &mut r).is_ok() && IsWindowVisible(st.wnd).as_bool() && c.x >= r.left && c.x < r.right && c.y >= r.top && c.y < r.bottom }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    let st = s();
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_PREVIEW_FRAME => {
            if st.alfa != st.alvo {
                let elapsed = crate::anim::now() - st.fade_t0;
                st.alfa = preview_alpha(st.alfa0, st.alvo, elapsed);
                aplica_alfa();
            }
            if st.alfa == st.alvo {
                ui::frame_clock(h, WM_PREVIEW_FRAME, false);
                if st.alvo == 0.0 && !st.wins.is_empty() { esconde_ja(); }
            }
            ui::frame_ack(h, WM_PREVIEW_FRAME);
            return LRESULT(0);
        }
        WM_TIMER => {
            if w_.0 == T_ABRE {
                let _ = KillTimer(h, T_ABRE);
                mostra();
            } else if w_.0 == T_VIGIA && st.aberto && st.closing_at == 0 {
                let mut c = POINT::default();
                let _ = GetCursorPos(&mut c);
                let sob = WindowFromPoint(c);
                let raiz = GetAncestor(sob, GA_ROOT);
                let no_dock = crate::dock::eh_dock(sob) || crate::dock::eh_dock(raiz);
                if !ponteiro_dentro() && !no_dock && !st.fechando {
                    log!("dock: prévia fechada (o ponteiro saiu sem aviso)");
                    esconde();
                }
            } else if w_.0 == T_FECHA && st.closing_at != 0 && agora_ms() >= st.closing_at {
                let _ = KillTimer(h, T_FECHA);
                st.closing_at = 0;
                if !ponteiro_dentro() { esconde(); }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let _ = KillTimer(h, T_FECHA);
            st.closing_at = 0;
            if !st.rastreando {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                st.rastreando = true;
            }
            let (x, y) = ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32);
            let nav = nav_hit(x, y);
            // no botão de fechar (que sai um pouco da miniatura), a miniatura continua com o hover
            let sobre_x = no_fechar(x, y);
            let i = if nav != NAV_NONE { -1 } else if sobre_x { st.hover } else { hit(x, y) };
            if nav != st.nav_hover || i != st.hover || sobre_x != st.x_hover {
                st.nav_hover = nav;
                st.hover = i;
                st.x_hover = sobre_x;
                let _ = InvalidateRect(h, None, FALSE);
            }
            return LRESULT(0);
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            st.rastreando = false;
            if st.hover >= 0 || st.nav_hover != NAV_NONE {
                st.hover = -1;
                st.x_hover = false;
                st.nav_hover = NAV_NONE;
                let _ = InvalidateRect(h, None, FALSE);
            }
            schedule_close();
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let (x, y) = ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32);
            match nav_hit(x, y) {
                NAV_PREV => { muda_pagina(-1); return LRESULT(0); }
                NAV_NEXT => { muda_pagina(1); return LRESULT(0); }
                _ => {}
            }
            if no_fechar(x, y) {
                fecha(st.hover as usize);
                return LRESULT(0);
            }
            let i = hit(x, y);
            if i >= 0 {
                ativa(i as usize);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((w_.0 >> 16) & 0xFFFF) as i16;
            let pages = wheel_page(&mut st.wheel, delta);
            if pages != 0 { muda_pagina(pages); }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            pinta();
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        _ => {}
    }
    DefWindowProcW(h, m, w_, l)
}

#[cfg(test)]
mod tests {
    use super::{capacidade_pagina, intervalo_pagina, prepara_lista, quitar_y_clampar, total_paginas};
    use comum::windows::Win32::Foundation::HWND;

    #[test]
    fn precision_wheel_accumulates_and_reverses() {
        let mut r = 0;
        for _ in 0..3 { assert_eq!(super::wheel_page(&mut r, 30), 0); }
        assert_eq!(super::wheel_page(&mut r, 30), -1);
        assert_eq!(super::wheel_page(&mut r, -240), 2);
        assert_eq!(super::wheel_page(&mut r, 60), 0);
        assert_eq!(super::wheel_page(&mut r, -120), 1);
    }

    #[test]
    fn fade_reversal_preserves_current_opacity() {
        let a = super::preview_alpha(1.0, 0.0, 80.0);
        assert!((super::preview_alpha(a, 1.0, 0.0) - a).abs() < 1e-6);
        assert_eq!(super::preview_alpha(a, 1.0, 171.0), 1.0);
        assert_eq!(super::preview_alpha(a, 0.0, 171.0), 0.0);
    }

    fn hw(id: usize) -> HWND { HWND(id as *mut _) }

    #[test]
    fn pagination_covers_every_window_without_overflow() {
        assert_eq!(total_paginas(0, 8), 0);
        assert_eq!(total_paginas(17, 8), 3);
        assert_eq!(intervalo_pagina(17, 8, 0), 0..8);
        assert_eq!(intervalo_pagina(17, 8, 1), 8..16);
        assert_eq!(intervalo_pagina(17, 8, 2), 16..17);
        assert_eq!(intervalo_pagina(17, 8, 99), 16..17);
        assert!(intervalo_pagina(17, 0, 0).is_empty());
        // Closing the only item on the final page keeps the remaining windows visible.
        let mut lista: Vec<_> = (0..17).map(|id| (hw(id + 1), format!("Window {id}"))).collect();
        let page = quitar_y_clampar(&mut lista, hw(17), 2, 8);
        assert_eq!(page, 1);
        assert_eq!(lista.len(), 16);
        assert_eq!(intervalo_pagina(lista.len(), 8, page), 8..16);
    }

    #[test]
    fn page_capacity_respects_monitor_width_and_scale() {
        let narrow = capacidade_pagina(500, 1.0, 0.8);
        let wide = capacidade_pagina(1800, 1.0, 0.8);
        let scaled = capacidade_pagina(1800, 2.0, 0.8);
        assert!(narrow >= 1 && narrow < wide);
        assert!(wide <= 8 && scaled <= 8);
        assert!(scaled < wide);
    }

    #[test]
    fn repeated_identity_and_titles_do_not_materialize_a_new_list() {
        let cache = vec![(hw(1), "Editor".to_owned()), (hw(2), "Terminal".to_owned())];
        let incoming = cache.iter().map(|(h, title)| (*h, title.as_str()));
        let (same_ids, titles_changed, updated) = prepara_lista(incoming, &cache);
        assert!(same_ids);
        assert!(!titles_changed);
        assert!(updated.is_none());

        let renamed = cache.iter().map(|(h, title)| (*h, if *h == hw(1) { "Draft" } else { title.as_str() }));
        let (same_ids, titles_changed, updated) = prepara_lista(renamed, &cache);
        assert!(same_ids && titles_changed);
        assert_eq!(updated.unwrap()[0].1, "Draft");
    }
}
