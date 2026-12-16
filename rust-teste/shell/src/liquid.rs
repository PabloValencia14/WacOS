//! liquid.cpp: desenho D2D do tema macOS Tahoe (Liquid Glass) nos painÃ©is do Shell, por cima do vidro do backdrop:
//! contorno especular e blocos de vidro. Tema = Ajustes > AparÃªncia > Tema (liquid_glass).
#![allow(dead_code)]

use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::*;

use crate::backdrop;

/// Tema = macOS Tahoe (liquid_glass), mesmo com a transparÃªncia reduzida
pub fn on() -> bool {
    backdrop::current().liquid
}
/// Tema = macOS Golden Gate (liquid_glass + golden_gate): o Tahoe com o que mudou no macOS 27
pub fn golden() -> bool {
    backdrop::current().golden
}
/// Tema = Mac OS X Leopard (leopard=1, sem liquid_glass)
pub fn leopard() -> bool {
    backdrop::current().leopard
}
/// contorno especular (o vidro "clear": fio branco em volta toda, sem borda escura)
pub unsafe fn rim(dc: &ID2D1RenderTarget, r: RectF, rad: f32, dark: bool, strength: f32, spec: f32, lx: f32, ly: f32) {
    let depth = if r.bottom - r.top < 48.0 { 0.78 } else { 1.0 };
    crate::vidro::borda(dc, r, rad, 1.0, dark, strength * depth, true, spec, lx, ly);
}
pub unsafe fn rim0(dc: &ID2D1RenderTarget, r: RectF, rad: f32, dark: bool) {
    rim(dc, r, rad, dark, 1.0, 1.0, -1.0, -1.0);
}
/// bloco/cÃ¡psula de vidro sobre um painel de vidro: corpo claro translÃºcido e o contorno especular
pub unsafe fn tile(dc: &ID2D1RenderTarget, r: RectF, rad: f32, dark: bool, fill: f32) {
    // Reuse a single brush per target. Only its position and opacity vary between tiles.
    thread_local! {
        static SURFACE: std::cell::RefCell<Option<(ID2D1RenderTarget, bool, ID2D1LinearGradientBrush)>> =
            const { std::cell::RefCell::new(None) };
    }
    let shape = comum::rr(r, rad, rad);
    let alpha = (if dark { 0.125 } else { 0.34 }) * fill;
    let painted = SURFACE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().map(|(target, mode, _)| target != dc || *mode != dark).unwrap_or(true) {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: col(1.0, 1.0, 1.0, 1.0) },
                D2D1_GRADIENT_STOP { position: 0.42, color: col(0.96, 0.98, 1.0, if dark { 0.48 } else { 0.66 }) },
                D2D1_GRADIENT_STOP { position: 1.0, color: col(1.0, 1.0, 1.0, if dark { 0.73 } else { 0.9 }) },
            ];
            let Ok(colors) = dc.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return false };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, 0.0), endPoint: pt(0.0, 1.0) };
            let Ok(brush) = dc.CreateLinearGradientBrush(&props, None, &colors) else { return false };
            *slot = Some((dc.clone(), dark, brush));
        }
        let Some((_, _, brush)) = slot.as_ref() else { return false };
        brush.SetStartPoint(pt(r.left, r.top));
        brush.SetEndPoint(pt(r.left, r.bottom));
        brush.SetOpacity(alpha.clamp(0.0, 1.0));
        dc.FillRoundedRectangle(&shape, brush);
        true
    });
    if !painted {
        if let Ok(brush) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, alpha * 0.85), None) {
            dc.FillRoundedRectangle(&shape, &brush);
        }
    }
    rim(dc, r, rad, dark, 0.8, 1.0, -1.0, -1.0);
}
