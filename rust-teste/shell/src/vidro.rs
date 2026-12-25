//! src\comum\vidro.h e squircle.h: a borda do Liquid Glass desenhada em D2D (borda escurecida + brilho especular), a
//! luz que segue o ponteiro, a "gosma" do Spotlight e o canto contínuo da Apple (squircle, corner smoothing de 60%).
#![allow(dead_code)]

use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::*;

/// a borda do Liquid Glass (agora na comum, que o menu de contexto também usa)
pub use comum::vidro::borda;
/// A luz do brilho seguindo o ponteiro, numa mola crítica de 0,3 s integrada por quadro
#[derive(Clone, Copy)]
pub struct LuzSegue {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
}
impl Default for LuzSegue {
    fn default() -> Self {
        LuzSegue { x: -1.0, y: -1.0, vx: 0.0, vy: 0.0 }
    }
}
impl LuzSegue {
    /// avança até o alvo; true enquanto ainda anda
    pub fn passo(&mut self, tx: f32, ty: f32, dt_sec: f32) -> bool {
        if tx < 0.0 || ty < 0.0 {
            *self = LuzSegue::default();
            return false;
        }
        if self.x < 0.0 || self.y < 0.0 {
            *self = LuzSegue { x: tx, y: ty, vx: 0.0, vy: 0.0 }; // entrou agora: começa no ponteiro
            return false;
        }
        let w = 2.0 * std::f32::consts::PI / 0.3;
        let dt = dt_sec.clamp(0.0, 0.05);
        for _ in 0..4 {
            let h = dt / 4.0;
            let ax = w * w * (tx - self.x) - 2.0 * w * self.vx;
            let ay = w * w * (ty - self.y) - 2.0 * w * self.vy;
            self.vx += ax * h;
            self.vy += ay * h;
            self.x += self.vx * h;
            self.y += self.vy * h;
        }
        let moving = (tx - self.x).abs() > 0.3 || (ty - self.y).abs() > 0.3 || self.vx.abs() > 2.0 || self.vy.abs() > 2.0;
        if !moving {
            *self = LuzSegue { x: tx, y: ty, vx: 0.0, vy: 0.0 };
        }
        moving
    }
}
/// o pescoço rompe quando a folga entre os dois passa disto
pub fn gosma_rompe(raio: f32) -> f32 {
    0.28 * raio
}
/// "Gosma" do Liquid Glass: a cápsula e os círculos como uma peça só (pescoços côncavos entre vizinhos)
pub unsafe fn gosma(f: &ID2D1Factory, cap: RectF, cap_r: f32, cs: &[D2D1_ELLIPSE], broken: u32) -> Option<ID2D1Geometry> {
    let rrg = f.CreateRoundedRectangleGeometry(&comum::rr(cap, cap_r, cap_r)).ok()?;
    let mut acc: ID2D1Geometry = rrg.into();
    let unite = |acc: &mut ID2D1Geometry, g: ID2D1Geometry| {
        let Ok(p) = f.CreatePathGeometry() else { return };
        if let Ok(s) = p.Open() {
            if acc.CombineWithGeometry(&g, D2D1_COMBINE_MODE_UNION, None, 0.2, &s).is_ok() {
                let _ = s.Close();
                *acc = p.into();
            }
        }
    };
    let cy = (cap.top + cap.bottom) / 2.0;
    let mut prev = ell(pt(cap.right - cap_r, cy), cap_r, cap_r); // a ponta da cápsula
    for (i, c) in cs.iter().enumerate() {
        if c.radiusX < 0.5 || c.radiusY < 0.5 {
            continue;
        }
        if let Ok(eg) = f.CreateEllipseGeometry(c) {
            unite(&mut acc, eg.into());
        }
        let m = prev.radiusY.min(c.radiusY);
        let gap = (c.point.x - c.radiusX) - (prev.point.x + prev.radiusX);
        let g = gosma_rompe(m);
        if gap < g && c.point.x > prev.point.x && broken & (1 << i) == 0 {
            let k = (1.0 - gap / g).clamp(0.0, 4.0);
            let h = m * (0.05 + 0.28 * k).clamp(0.0, 0.92); // meia altura do pescoço no meio
            let (ax, bx) = (prev.point.x + prev.radiusX * 0.35, c.point.x - c.radiusX * 0.35);
            let mx = (ax + bx) / 2.0;
            let (ay, by) = (prev.radiusY * 0.937, c.radiusY * 0.937);
            if bx > ax {
                if let Ok(bp) = f.CreatePathGeometry() {
                    if let Ok(s) = bp.Open() {
                        s.BeginFigure(pt(ax, cy - ay), D2D1_FIGURE_BEGIN_FILLED);
                        s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(mx, cy - h), point2: pt(bx, cy - by) });
                        s.AddLine(pt(bx, cy + by));
                        s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: pt(mx, cy + h), point2: pt(ax, cy + ay) });
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = s.Close();
                        unite(&mut acc, bp.into());
                    }
                }
            }
        }
        prev = *c;
    }
    Some(acc)
}
// ---- canto contínuo (squircle.h): reutiliza o cache de perfil e geometria D2D da comum
#[allow(unused_imports)]
pub use comum::squircle::{perfil_sq, sq_raio, sq_retangulo, squircle, SqPerfil};
