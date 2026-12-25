// ---- as seções do notch expandido como bolhas na lateral esquerda (pedido de 25/12/2026). Incluído no fim do ilha.rs
// (include!). Cada seção é uma bolha da cor do corpo, solta ao lado da parede; a ativa encosta e se funde com o notch por
// um pescoço de líquido. Ao trocar, o pescoço da antiga afina até romper enquanto a nova é puxada para dentro.

const BOLHA_FOLGA: f32 = 9.0;
/// distância da parede (em raios) em que o pescoço rompe
const BOLHA_ROMPE: f32 = 0.42;
/// quanto a bolha ativa entra na parede (em raios)
const BOLHA_FUNDE: f32 = 0.42;

#[derive(Default)]
struct Bolhas {
    /// a borda da bolha até a parede (pt): > 0 solta, < 0 dentro do corpo
    vao: [Spr; TAB_N],
    /// o tamanho (0 recolhida, 1 inteira)
    tam: [Spr; TAB_N],
    /// a faixa clicável da última região da janela (px)
    faixa: RECT,
    cor: Cor,
}
static BOLHAS: Global<Option<Bolhas>> = Global::new(None);
/// só na foto: (aba que sai, aba que entra, andamento da troca)
static BOLHAS_FOTO: Global<Option<(usize, usize, f32)>> = Global::new(None);
fn bolhas() -> &'static mut Bolhas {
    BOLHAS.get().get_or_insert_with(Bolhas::default)
}
fn bolhas_abertas() -> bool {
    notch() && s().mode == Mode::Open && ia().grande
}

/// as seções à vista: (aba, nome, símbolo)
fn secoes_notch() -> Vec<(usize, String, &'static str)> {
    let st = s();
    let todas = [
        (TAB_HOME, "house.fill"),
        (TAB_SHELF, "tray.fill"),
        (TAB_FLOW, "flow.logo"),
        (TAB_T3, "bolt.fill"),
        (TAB_CLAUDE, "claude.spark"),
        (TAB_QUOTA, "gauge.with.dots.needle.67percent"),
        (TAB_CAPTURE, "record.circle"),
        (TAB_TIMER, "timer"),
        (TAB_CLIP, "paperclip"),
        (TAB_STATS, "desktopcomputer"),
        (TAB_IA, "sparkles"),
    ];
    todas
        .into_iter()
        .filter(|(t, _)| match *t {
            TAB_FLOW => st.flow.available || st.flow.running || st.tab == TAB_FLOW,
            TAB_CLAUDE => claude_on(),
            TAB_QUOTA => ia_uso_on() || st.tab == TAB_QUOTA,
            TAB_T3 => st.t3.server_alive || !st.t3.threads.is_empty() || st.tab == TAB_T3,
            TAB_IA => ia().on || st.tab == TAB_IA,
            _ => true,
        })
        .map(|(t, icone)| (t, nome_secao(t), icone))
        .collect()
}
fn nome_secao(t: usize) -> String {
    match t {
        TAB_HOME => tr("Início"),
        TAB_SHELF => tr("Estante"),
        TAB_FLOW => "Flow".into(),
        TAB_T3 => "T3 Code".into(),
        TAB_CLAUDE => "Claude".into(),
        TAB_QUOTA => notch_text("Cuotas", "Quotas", "Cuotas"),
        TAB_CAPTURE => notch_text("Captura", "Capture", "Captura"),
        TAB_TIMER => notch_text("Timer", "Timer", "Temporizador"),
        TAB_CLIP => tr("Copiados"),
        TAB_STATS => tr("Meu PC"),
        _ => tr("Conversa"),
    }
}

/// (raio, passo, centro da primeira) de `n` bolhas, a partir do alto do notch
fn bolhas_medidas(n: usize, barra: f32) -> (f32, f32, f32) {
    let (r, passo) = if n <= 7 { (14.5, 36.0) } else { (12.5, 30.0) };
    (r, passo, barra + 9.0 + r)
}
/// a altura do notch em que a última bolha ainda encosta na parte reta da parede, acima do canto de baixo
fn bolhas_altura(n: usize, barra: f32, canto: f32) -> f32 {
    let (r, passo, y0) = bolhas_medidas(n, barra);
    y0 + passo * n.saturating_sub(1) as f32 + r * 1.6 + canto
}
/// o conteúdo mínimo do painel, para a parede alcançar todas as bolhas
fn bolhas_conteudo_min() -> f32 {
    bolhas_altura(secoes_notch().len(), s().bar_pt, 24.0) - boring_header_h() - 12.0
}

/// o pescoço entre a bolha (borda a `vao` da parede) e o corpo: (ângulo em que sai da bolha, meia altura na parede).
/// None: longe demais, rompido
fn pescoco(vao: f32, r: f32) -> Option<(f32, f32)> {
    let (longe, perto) = (r * BOLHA_ROMPE, -r * BOLHA_FUNDE);
    if vao >= longe {
        return None;
    }
    let f = ((longe - vao) / (longe - perto)).clamp(0.0, 1.0);
    Some(((16.0 + 68.0 * f).to_radians(), r * (0.22 + 1.33 * f)))
}

/// anda as molas; true enquanto alguma se mexe
fn bolhas_passo(dt: f32, agora: f64) -> bool {
    let b = bolhas();
    let aberto = bolhas_abertas();
    let sec = secoes_notch();
    let (r, _, _) = bolhas_medidas(sec.len(), s().bar_pt);
    let parado = anim::reduce_motion();
    let mut anda = false;
    for t in 0..TAB_N {
        let i = sec.iter().position(|x| x.0 == t);
        // saem da parede uma depois da outra, de cima para baixo
        let espera = aberto && i.is_some_and(|i| agora - s().mode_at < 90.0 + i as f64 * 26.0) && b.tam[t].t == 0.0 && !parado;
        let fora = aberto && i.is_some() && !espera;
        anda |= espera;
        let ativa = s().tab == t;
        b.tam[t].t = if fora { 1.0 } else { 0.0 };
        b.vao[t].t = if !fora { -2.0 * r } else if ativa { -r * BOLHA_FUNDE } else { BOLHA_FOLGA };
        if parado {
            (b.vao[t].x, b.vao[t].v) = (b.vao[t].t, 0.0);
            (b.tam[t].x, b.tam[t].v) = (b.tam[t].t, 0.0);
            continue;
        }
        let (resp, damp) = if !aberto { (0.20, 1.0) } else if ativa { (0.42, 0.62) } else { (0.36, 0.70) };
        anda |= b.vao[t].step(dt, resp, damp, 0.03);
        anda |= b.tam[t].step(dt, if aberto { 0.34 } else { 0.18 }, if aberto { 0.74 } else { 1.0 }, 0.004);
    }
    anda
}

/// a faixa das bolhas em pt da janela, sem o corpo; None recolhidas
fn bolhas_faixa() -> Option<RectF> {
    if !notch() || s().foto.is_some() || BOLHAS.get().is_none() || !bolhas().tam.iter().any(|t| t.x > 0.01) {
        return None;
    }
    let p = shape_rect();
    let (r, passo, y0) = bolhas_medidas(secoes_notch().len(), s().bar_pt);
    let parede = p.left + s().rt.x.max(0.0);
    let n = secoes_notch().len();
    let y = p.top + y0;
    Some(rf(parede - BOLHA_FOLGA - 2.0 * r - 6.0, y - r - 4.0, parede + 2.0, y + passo * n.saturating_sub(1) as f32 + r + 4.0))
}

/// a bolha com o pescoço até a parede em x = `parede`
unsafe fn bolha_forma(c: Ponto, r: f32, vao: f32, parede: f32) -> Option<ID2D1Geometry> {
    let g = ui::d2d().CreatePathGeometry().ok()?;
    let sk = g.Open().ok()?;
    sk.SetFillMode(D2D1_FILL_MODE_WINDING);
    // o arco horário de centro `c`, do ângulo `de` ao `ate` (rad), em trechos de até 90°
    let arco = |de: f32, ate: f32| {
        let n = ((ate - de) / std::f32::consts::FRAC_PI_2).ceil().max(1.0);
        let passo = (ate - de) / n;
        let k = r * 4.0 / 3.0 * (passo / 4.0).tan();
        for i in 0..n as usize {
            let ((s0, c0), (s1, c1)) = ((de + passo * i as f32).sin_cos(), (de + passo * (i + 1) as f32).sin_cos());
            sk.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(c.x + r * c0 - k * s0, c.y + r * s0 + k * c0),
                point2: pt(c.x + r * c1 + k * s1, c.y + r * s1 - k * c1),
                point3: pt(c.x + r * c1, c.y + r * s1),
            });
        }
    };
    if let Some((ang, meia)) = pescoco(vao, r) {
        let (sn, cs) = ang.sin_cos();
        let (cima, baixo) = (pt(c.x + r * cs, c.y - r * sn), pt(c.x + r * cs, c.y + r * sn));
        let d = (parede - cima.x).max(0.5);
        // sai tangente à bolha e chega tangente à parede: a curva côncava do líquido
        let (sai, chega) = (d * 0.55, meia * 0.62);
        sk.BeginFigure(baixo, D2D1_FIGURE_BEGIN_FILLED);
        arco(ang, std::f32::consts::TAU - ang);
        sk.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(cima.x + sn * sai, cima.y + cs * sai), point2: pt(parede, c.y - meia + chega * 0.5), point3: pt(parede, c.y - meia) });
        sk.AddLine(pt(parede + 2.0, c.y - meia));
        sk.AddLine(pt(parede + 2.0, c.y + meia));
        sk.AddLine(pt(parede, c.y + meia));
        sk.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(parede, c.y + meia - chega * 0.5), point2: pt(baixo.x + sn * sai, baixo.y - cs * sai), point3: baixo });
    } else {
        sk.BeginFigure(pt(c.x + r, c.y), D2D1_FIGURE_BEGIN_FILLED);
        arco(0.0, std::f32::consts::TAU);
    }
    sk.EndFigure(D2D1_FIGURE_END_CLOSED);
    sk.Close().ok()?;
    g.cast().ok()
}

/// (vão, tamanho) da bolha de `t` neste quadro
fn bolha_estado(t: usize, r: f32) -> (f32, f32) {
    let st = s();
    if st.foto.is_none() {
        let b = bolhas();
        return (b.vao[t].x, b.tam[t].x.max(0.0));
    }
    let funde = -r * BOLHA_FUNDE;
    match *BOLHAS_FOTO.get() {
        Some((sai, _, k)) if sai == t => (funde + (BOLHA_FOLGA - funde) * k, 1.0),
        Some((_, entra, k)) if entra == t => (BOLHA_FOLGA + (funde - BOLHA_FOLGA) * k, 1.0),
        Some(_) => (BOLHA_FOLGA, 1.0),
        None => (if st.tab == t { funde } else { BOLHA_FOLGA }, 1.0),
    }
}

unsafe fn draw_bolhas(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, alpha: f32) {
    let st = s();
    if !notch() || (st.foto.is_some() && !bolhas_abertas()) {
        return;
    }
    let sec = secoes_notch();
    let (raio, passo, y0) = bolhas_medidas(sec.len(), st.bar_pt);
    let p = shape_rect();
    let parede = p.left + st.rt.x.max(0.0);
    let cor = bolhas().cor;
    let cor = Cor { a: cor.a * alpha, ..cor };
    let clicavel = bolhas_abertas();
    for (i, (t, _, icone)) in sec.iter().enumerate() {
        let (vao, tam) = bolha_estado(*t, raio);
        if tam < 0.02 {
            continue;
        }
        let quente = hover(HitId::Tab, *t as i32);
        let apertada = quente && st.press_hit == HitId::Tab;
        let r = raio * tam * if apertada { 0.94 } else if quente && st.tab != *t { 1.07 } else { 1.0 };
        // a parede recolhendo leva as bolhas junto
        let y = p.top + (y0 + passo * i as f32).min((p.bottom - p.top - r).max(0.0));
        let c = pt(parede - vao - r, y);
        if let Some(g) = bolha_forma(c, r, vao, parede) {
            if CONTORNO.load(Ordering::Relaxed) {
                br.SetColor(&col(1.0, 1.0, 1.0, 0.55 * alpha));
                dc.PushAxisAlignedClip(&rf(0.0, 0.0, parede, hmax()), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                dc.DrawGeometry(&g, br, 2.0 / sc().max(0.5), None);
                dc.PopAxisAlignedClip();
            }
            br.SetColor(&cor);
            dc.FillGeometry(&g, br, None);
        }
        let k = (tam * 1.6 - 0.6).clamp(0.0, 1.0) * alpha;
        let lado = raio * 0.98 * tam.min(1.1);
        let ativa = st.tab == *t;
        let tinta_ic = if ativa || quente { WHITE } else { alfa(WHITE, 0.62) };
        sym(dc, br, icone, around(c.x, c.y, lado, lado), Cor { a: tinta_ic.a * k, ..tinta_ic });
        if (*t == TAB_FLOW && st.flow.recording) || (*t == TAB_T3 && t3_active()) || (*t == TAB_TIMER && st.t_run && !ativa) {
            let aviso = if *t == TAB_FLOW { RED } else if *t == TAB_TIMER || st.t3.pending_requests > 0 { ORANGE } else { GREEN };
            br.SetColor(&Cor { a: k, ..aviso });
            dc.FillEllipse(&ell(pt(c.x + r * 0.62, c.y - r * 0.62), 2.6, 2.6), br);
        }
        if clicavel && tam > 0.5 {
            // a área vai até a parede, sem buraco entre uma bolha e a outra
            add_hit(HitId::Tab, rf(parede - BOLHA_FOLGA - 2.0 * raio - 4.0, y - passo / 2.0, parede, y + passo / 2.0), *t as i32);
        }
    }
}

#[cfg(test)]
mod bolhas_tests {
    use super::*;
    #[test]
    fn neck_breaks_when_the_bubble_is_loose_and_opens_as_it_merges() {
        let r = 14.5;
        assert!(pescoco(BOLHA_FOLGA, r).is_none());
        let fino = pescoco(r * BOLHA_ROMPE - 0.1, r).unwrap();
        let fundido = pescoco(-r * BOLHA_FUNDE, r).unwrap();
        assert!(fino.1 < r * 0.3 && fundido.1 > r * 1.4);
        assert!(fino.0 < fundido.0);
        let mut antes = 0.0;
        for i in 0..=40 {
            let vao = r * BOLHA_ROMPE - 0.01 - i as f32 * r * (BOLHA_ROMPE + BOLHA_FUNDE) / 40.0;
            let m = pescoco(vao, r).unwrap().1;
            assert!(m >= antes);
            antes = m;
        }
    }
    #[test]
    fn every_bubble_reaches_the_straight_wall() {
        for n in 1..=TAB_N {
            let (r, passo, y0) = bolhas_medidas(n, 24.0);
            let h = bolhas_altura(n, 24.0, 24.0);
            let ultima = y0 + passo * (n - 1) as f32;
            assert!(ultima + pescoco(-r * BOLHA_FUNDE, r).unwrap().1 <= h - 24.0);
            assert!(passo > 2.0 * r, "as bolhas soltas não se tocam");
            assert!(h < 420.0);
        }
    }
    #[test]
    fn bubbles_stay_on_screen_with_and_without_the_camera() {
        for tela in [640.0, 683.0, 720.0, 800.0, 960.0, 1440.0] {
            let (base, camera) = boring_larguras(tela);
            assert!((tela - base - camera) / 2.0 >= BOLHA_FOLGA + 29.0, "{tela}");
        }
        assert_eq!(boring_larguras(1440.0), (640.0, 160.0));
        assert_eq!(boring_larguras(720.0), (640.0, 0.0));
    }
    #[test]
    fn home_controls_fit_before_the_calendar() {
        for tela in [560.0, 569.0, 640.0, 683.0, 720.0, 1440.0] {
            let larg = boring_larguras(tela).0;
            for folga in [0.0, 44.0, 132.0] {
                let (lado, desce) = boring_home_capa_em(larg, folga);
                let sobra = larg - 292.0 - lado - 20.0;
                let passo = ((sobra - 24.0) / 4.0).clamp(22.0, 36.0);
                // a área de clique pode usar parte dos 15 pt livres antes da agenda; o ícone (16 pt), não
                assert!(4.0 * passo + 16.0 <= sobra, "{tela} {folga}");
                assert!((4.0 * passo + passo.min(30.0) - sobra) / 2.0 < 15.0, "{tela} {folga}");
                assert!(lado >= 50.0 && desce >= 0.0);
            }
        }
        assert_eq!(boring_home_capa_em(640.0, 132.0), (134.0, 44.0));
    }
    #[test]
    fn pomodoro_silence_follows_the_countdown() {
        assert_eq!(silencio_do_foco(1, false, 100, 60_000.0), 161);
        assert_eq!(silencio_do_foco(1, false, 100, 120_000.0), 221);
        assert_eq!(silencio_do_foco(1, true, 100, 60_000.0), 0);
        assert_eq!(silencio_do_foco(2, false, 100, 60_000.0), 0);
        assert_eq!(silencio_do_foco(0, false, 100, 60_000.0), 0);
    }
    #[test]
    fn exact_spring_matches_fine_integration_at_any_frame_rate() {
        for (resp, damp) in [(0.42, 0.62), (0.42, 0.8), (0.45, 1.0)] {
            let anda = |fps: f32| {
                let mut m = Spr { x: 0.0, v: 0.0, t: 100.0 };
                for _ in 0..(fps * 0.25) as usize {
                    m.step(1000.0 / fps, resp, damp, 0.0);
                }
                m.x
            };
            assert!((anda(60.0) - anda(240.0)).abs() < 0.05);
            assert!((anda(20.0) - anda(240.0)).abs() < 0.05);
        }
    }
}
