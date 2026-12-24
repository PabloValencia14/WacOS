// ---- AI Quotas in the Notch (T3 Code limits + local Antigravity, Codex, Claude, OpenCode usage).

const WM_IL_IA_USO: u32 = WM_APP + 87;

pub fn ia_uso_aviso() {
    post(WM_IL_IA_USO, 0, 0);
}

fn ia_uso_on() -> bool {
    shell::setting("ilha_ia_uso", "1") == "1"
}

fn ia_uso_chegou() {
    let st = s();
    if st.shown && !st.running && st.mode == Mode::Open && st.tab == TAB_QUOTA {
        paint();
    }
}

fn quota_bar_color(pct: f64) -> Cor {
    if pct >= 90.0 {
        RED
    } else if pct >= 70.0 {
        ORANGE
    } else if pct > 0.0 {
        col(0.32, 0.78, 0.98, 1.0)
    } else {
        col(0.36, 0.80, 0.52, 1.0)
    }
}

fn quota_text_color(pct: f64) -> Cor {
    if pct >= 90.0 {
        RED
    } else if pct >= 70.0 {
        ORANGE
    } else if pct > 0.0 {
        WHITE
    } else {
        GRAY
    }
}

unsafe fn draw_quota_bar(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, pct: f64) {
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.12)));
    let rad = (r.bottom - r.top) / 2.0;
    dc.FillRoundedRectangle(&comum::rr(r, rad, rad), br);
    let fill = (pct.clamp(0.0, 100.0) / 100.0) as f32;
    if fill > 0.005 {
        let w = ((r.right - r.left) * fill).max(rad * 2.0).min(r.right - r.left);
        br.SetColor(&tinta(&quota_bar_color(pct)));
        dc.FillRoundedRectangle(&comum::rr(rf(r.left, r.top, r.left + w, r.bottom), rad, rad), br);
    }
}

fn ia_quota_natural_h() -> f32 {
    let Some(r) = crate::ia_uso::resumo() else {
        return 170.0;
    };
    let agy_count = r.t3_limits.iter().filter(|p| p.driver == "antigravity").count();
    let agy_rows = if agy_count > 1 { (agy_count + 1) / 2 } else { 1 };
    let agy_h = 26.0 + agy_rows as f32 * 34.0 + 8.0;
    let codex_h = 46.0;
    let bottom_h = 40.0;
    let sess_h = if r.sessoes.is_empty() { 0.0 } else { 22.0 + r.sessoes.len().min(3) as f32 * 18.0 };
    (42.0 + agy_h + codex_h + bottom_h + sess_h + 14.0).max(210.0)
}

unsafe fn draw_ia_quota(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let f = fonts();
    let (l, r_edge) = (b.left + 12.0, b.right - 12.0);
    let w = (r_edge - l).max(120.0);

    let resumo = crate::ia_uso::resumo();
    let Some(res) = resumo else {
        text(dc, br, &notch_text("Cuotas IA desactivadas", "AI Quotas disabled", "Cuotas IA desactivadas"), &f.sub, rf(l, y0 + 18.0, r_edge, y0 + 36.0), GRAY);
        return;
    };

    // Header row: title + today tokens / rate + refresh button
    let title = notch_text("Cuotas IA", "AI Quotas", "Cuotas IA");
    text(dc, br, &title, &f.title, rf(l, y0 + 2.0, l + 110.0, y0 + 20.0), WHITE);

    let hoje_tok: u64 = res.provedores().map(|p| p.hoje).sum();
    let rate5 = res.taxa5();
    let summary = if rate5 >= 1.0 {
        format!("{} · {}/s", crate::ia_uso::compacto(hoje_tok as f64), crate::ia_uso::compacto(rate5))
    } else if hoje_tok > 0 {
        format!("{} {}", crate::ia_uso::compacto(hoje_tok as f64), tr("hoy"))
    } else {
        tr("T3 Code + local")
    };
    text(dc, br, &summary, &f.small_r, rf(l + 90.0, y0 + 4.0, r_edge - 26.0, y0 + 18.0), GRAY);

    let ref_btn = rf(r_edge - 20.0, y0 + 1.0, r_edge, y0 + 21.0);
    if hover(HitId::IaQuotaRefresh, 0) {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.14)));
        dc.FillRoundedRectangle(&comum::rr(ref_btn, 6.0, 6.0), br);
    }
    sym(dc, br, "arrow.clockwise", around((ref_btn.left + ref_btn.right) / 2.0, (ref_btn.top + ref_btn.bottom) / 2.0, 11.0, 11.0), if hover(HitId::IaQuotaRefresh, 0) { WHITE } else { GRAY });
    add_hit(HitId::IaQuotaRefresh, ref_btn, 0);

    let mut y = y0 + 26.0;
    let agora = res.agora;

    // 1. Antigravity (all T3 Code accounts if present, otherwise CLI/local fallback)
    let agy_accounts: Vec<&crate::ilha::t3code::T3ProviderLimit> = res.t3_limits.iter().filter(|p| p.driver == "antigravity").collect();
    if !agy_accounts.is_empty() {
        let card_h = 24.0 + ((agy_accounts.len() + 1) / 2) as f32 * 32.0 + 6.0;
        let card = rf(l, y, r_edge, y + card_h);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.045)));
        dc.FillRoundedRectangle(&comum::rr(card, 9.0, 9.0), br);

        draw_provider_logo(dc, br, around(l + 15.0, y + 13.0, 12.0, 12.0), "antigravity");
        text(dc, br, "Antigravity", &f.small, rf(l + 26.0, y + 6.0, l + 130.0, y + 20.0), WHITE);
        let ready_n = agy_accounts.iter().filter(|a| a.windows.iter().all(|w| w.used_percent < 99.5)).count();
        let meta = format!("{ready_n}/{} {}", agy_accounts.len(), notch_text("disp.", "avail.", "disp."));
        text(dc, br, &meta, &f.small_r, rf(r_edge - 120.0, y + 6.0, r_edge - 8.0, y + 20.0), GRAY);

        let col_w = (w - 22.0) / 2.0;
        for (idx, acc) in agy_accounts.iter().enumerate() {
            let col_i = (idx % 2) as f32;
            let row_i = (idx / 2) as f32;
            let cx = l + 8.0 + col_i * (col_w + 6.0);
            let cy = y + 24.0 + row_i * 32.0;
            let cell = rf(cx, cy, cx + col_w, cy + 28.0);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.035)));
            dc.FillRoundedRectangle(&comum::rr(cell, 6.0, 6.0), br);

            let short_name = acc.display_name.strip_prefix("Antigravity ").unwrap_or(&acc.display_name);
            let label = if short_name.len() <= 3 { format!("#{short_name}") } else { acc.display_name.clone() };
            let win = acc.windows.first();
            let pct = win.map(|w| w.used_percent).unwrap_or(0.0);
            let reset_str = win
                .filter(|w| w.used_percent >= 1.0 && w.resets_at > agora)
                .map(|w| crate::ia_uso::tempo(w.resets_at - agora))
                .unwrap_or_default();

            text(dc, br, &label, &f.small, rf(cx + 6.0, cy + 3.0, cx + 44.0, cy + 16.0), GRAY2);
            if !reset_str.is_empty() {
                text(dc, br, &reset_str, &f.small, rf(cx + 36.0, cy + 3.0, cx + col_w - 38.0, cy + 16.0), GRAY);
            }
            text(dc, br, &crate::ia_uso::pct(pct), &f.small_r, rf(cx + col_w - 40.0, cy + 3.0, cx + col_w - 6.0, cy + 16.0), quota_text_color(pct));
            draw_quota_bar(dc, br, rf(cx + 6.0, cy + 20.0, cx + col_w - 6.0, cy + 23.5), pct);
        }
        y += card_h + 6.0;
    } else if let Some(agy) = &res.antigravity {
        let card = rf(l, y, r_edge, y + 36.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.045)));
        dc.FillRoundedRectangle(&comum::rr(card, 9.0, 9.0), br);
        draw_provider_logo(dc, br, around(l + 15.0, y + 13.0, 12.0, 12.0), "antigravity");
        text(dc, br, "Antigravity", &f.small, rf(l + 26.0, y + 6.0, l + 130.0, y + 20.0), WHITE);
        let right_txt = if let Some(lim) = agy.pior() {
            crate::ia_uso::pct(lim.usado)
        } else if let Some(st_txt) = &agy.status {
            st_txt.clone()
        } else {
            format!("{} tok", crate::ia_uso::compacto(agy.hoje as f64))
        };
        let right_col = agy.pior().map(|l| quota_text_color(l.usado)).unwrap_or(GRAY);
        text(dc, br, &right_txt, &f.small_r, rf(l + 110.0, y + 6.0, r_edge - 8.0, y + 20.0), right_col);
        if let Some(lim) = agy.pior() {
            draw_quota_bar(dc, br, rf(l + 8.0, y + 25.0, r_edge - 8.0, y + 28.5), lim.usado);
        }
        y += 42.0;
    }

    // 2. Codex (prefer T3 Code live limits, fallback to local Codex JSONL limits)
    let t3_codex = res.t3_limits.iter().find(|p| p.driver == "codex");
    if t3_codex.is_some() || res.codex.is_some() {
        let card = rf(l, y, r_edge, y + 44.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.045)));
        dc.FillRoundedRectangle(&comum::rr(card, 9.0, 9.0), br);

        draw_provider_logo(dc, br, around(l + 15.0, y + 13.0, 12.0, 12.0), "codex");
        text(dc, br, "Codex", &f.small, rf(l + 26.0, y + 6.0, l + 90.0, y + 20.0), WHITE);
        let plan = t3_codex
            .and_then(|c| c.plan.as_deref())
            .or_else(|| res.codex.as_ref().and_then(|c| c.plano.as_deref()))
            .unwrap_or("");
        let plan_short = if plan.contains("Plus") { "Plus" } else if plan.contains("Pro") { "Pro" } else { plan };
        if !plan_short.is_empty() {
            text(dc, br, plan_short, &f.small, rf(l + 74.0, y + 6.0, l + 135.0, y + 20.0), GRAY);
        }
        if let Some(cx) = &res.codex {
            if cx.hoje > 0 {
                text(dc, br, &format!("{} tok", crate::ia_uso::compacto(cx.hoje as f64)), &f.small_r, rf(r_edge - 90.0, y + 6.0, r_edge - 8.0, y + 20.0), GRAY);
            }
        }

        // Two quota windows side by side (5h + Weekly)
        let mut wins: Vec<(String, f64, i64)> = Vec::new();
        if let Some(c) = t3_codex {
            for win in c.windows.iter().take(2) {
                let lbl = if win.window_mins == 300 { "5h".into() } else if win.window_mins == 10080 { tr("Sem.") } else { win.label.clone() };
                wins.push((lbl, win.used_percent, win.resets_at));
            }
        } else if let Some(cx) = &res.codex {
            for lim in cx.limites.iter().take(2) {
                let lbl = if lim.rotulo == crate::ia_uso::ROT_5H { "5h".into() } else { tr("Sem.") };
                wins.push((lbl, lim.usado, lim.zera_em));
            }
        }
        if !wins.is_empty() {
            let cw = (w - 22.0) / wins.len() as f32;
            for (i, (lbl, pct, reset_at)) in wins.iter().enumerate() {
                let x = l + 8.0 + i as f32 * (cw + 6.0);
                let reset_s = if *reset_at > agora { format!(" · {}", crate::ia_uso::tempo(*reset_at - agora)) } else { String::new() };
                text(dc, br, &format!("{lbl}{reset_s}"), &f.small, rf(x, y + 22.0, x + cw - 36.0, y + 34.0), GRAY);
                text(dc, br, &crate::ia_uso::pct(*pct), &f.small_r, rf(x + cw - 38.0, y + 22.0, x + cw, y + 34.0), quota_text_color(*pct));
                draw_quota_bar(dc, br, rf(x, y + 36.0, x + cw, y + 39.5), *pct);
            }
        }
        y += 50.0;
    }

    // 3. Bottom row: Claude + OpenCode side by side
    let half_w = (w - 6.0) / 2.0;
    let t3_claude = res.t3_limits.iter().find(|p| p.driver == "claudeAgent");
    // Claude card
    {
        let card = rf(l, y, l + half_w, y + 38.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.045)));
        dc.FillRoundedRectangle(&comum::rr(card, 9.0, 9.0), br);
        draw_provider_logo(dc, br, around(l + 15.0, y + 13.0, 12.0, 12.0), "claude");
        text(dc, br, "Claude", &f.small, rf(l + 26.0, y + 6.0, l + half_w - 45.0, y + 20.0), WHITE);

        let cl_pct = t3_claude
            .and_then(|c| c.windows.first().map(|w| w.used_percent))
            .or_else(|| res.claude.as_ref().and_then(|c| c.pior().map(|l| l.usado)));
        if let Some(pct) = cl_pct {
            text(dc, br, &crate::ia_uso::pct(pct), &f.small_r, rf(l + half_w - 44.0, y + 6.0, l + half_w - 8.0, y + 20.0), quota_text_color(pct));
            draw_quota_bar(dc, br, rf(l + 8.0, y + 26.0, l + half_w - 8.0, y + 29.5), pct);
        } else {
            let sub = match &res.claude {
                Some(c) if c.hoje > 0 => format!("{} tok", crate::ia_uso::compacto(c.hoje as f64)),
                _ => notch_text("Sin actividad", "Idle", "Sin actividad"),
            };
            text(dc, br, &sub, &f.small, rf(l + 8.0, y + 21.0, l + half_w - 8.0, y + 34.0), GRAY);
        }
    }
    // OpenCode card
    {
        let ox = l + half_w + 6.0;
        let card = rf(ox, y, r_edge, y + 38.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.045)));
        dc.FillRoundedRectangle(&comum::rr(card, 9.0, 9.0), br);
        draw_provider_logo(dc, br, around(ox + 15.0, y + 13.0, 12.0, 12.0), "opencode");
        text(dc, br, "OpenCode", &f.small, rf(ox + 26.0, y + 6.0, r_edge - 8.0, y + 20.0), WHITE);

        let sub = match &res.opencode {
            Some(op) if op.hoje > 0 => {
                if op.custo_hoje >= 0.01 {
                    format!("{} tok · ${:.2}", crate::ia_uso::compacto(op.hoje as f64), op.custo_hoje)
                } else {
                    format!("{} tok {}", crate::ia_uso::compacto(op.hoje as f64), tr("hoy"))
                }
            }
            Some(_) => notch_text("Sin cuota API · 0 tok hoy", "No API quota · 0 tok today", "Sin cuota API · 0 tok hoy"),
            None => notch_text("No instalado", "Not installed", "No instalado"),
        };
        text(dc, br, &sub, &f.small, rf(ox + 8.0, y + 21.0, r_edge - 8.0, y + 34.0), GRAY);
    }
    y += 44.0;

    // 4. Recent sessions (only when expanded tall enough)
    if b.bottom - y > 38.0 && !res.sessoes.is_empty() {
        text(dc, br, &notch_text("Sesiones activas (30m)", "Active sessions (30m)", "Sesiones activas (30m)"), &f.small, rf(l, y, r_edge, y + 14.0), GRAY2);
        y += 16.0;
        for ses in res.sessoes.iter().take(3) {
            if y + 16.0 > b.bottom - 4.0 {
                break;
            }
            draw_provider_logo(dc, br, around(l + 6.0, y + 7.0, 10.0, 10.0), ses.provedor);
            let lbl = if ses.projeto.is_empty() { ses.titulo.clone() } else { format!("{} · {}", ses.projeto, ses.titulo) };
            text(dc, br, &lbl, &f.small, rf(l + 16.0, y, r_edge - 62.0, y + 14.0), WHITE);
            text(dc, br, &format!("{} tok", crate::ia_uso::compacto(ses.tok30 as f64)), &f.small_r, rf(r_edge - 60.0, y, r_edge, y + 14.0), GRAY);
            y += 17.0;
        }
    }
}
