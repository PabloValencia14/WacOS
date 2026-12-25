//! ilha.cpp: a Ilha Dinâmica no topo da tela, em três estilos (`ilha_estilo`): notch (entalhe preto grudado na borda,
//! com as orelhas côncavas), ilha (pílula sempre visível dentro da barra) e notificacao (a pílula só quando acontece algo).
//! Fechada mostra música (capa e barrinhas na cor da capa), timer, volume/brilho, Caps Lock, bateria, "Copiado" e o
//! ponto verde/laranja de câmera/microfone; espia notificações, downloads e o timer concluído; aberta tem as abas
//! Início (player), Timer, Transferência (histórico cifrado com DPAPI), Estante (arquivos arrastados) e Sistema.
//! Medidas e molas observadas no Atoll (nada do código dele). Ociosa é ociosa: tudo chega por eventos.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use comum::windows::core::*;
use comum::windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use comum::windows::Media::Control::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::{BeginPaint, CreateRectRgn, EndPaint, GetMonitorInfoW, IntersectRect, MonitorFromPoint, MonitorFromWindow, SetWindowRgn, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT};
use comum::windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use comum::windows::Win32::Media::Audio::*;
use comum::windows::Win32::NetworkManagement::IpHelper::*;
use comum::windows::Win32::Security::Cryptography::*;
use comum::windows::Win32::Storage::FileSystem::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::DataExchange::*;
use comum::windows::Win32::System::Memory::*;
use comum::windows::Win32::System::Ole::*;
use comum::windows::Win32::System::Power::*;
use comum::windows::Win32::System::Registry::*;
use comum::windows::Win32::System::SystemInformation::*;
use comum::windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use comum::windows::Win32::System::Threading::*;
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::bloqueio;
use crate::som;
use crate::mesa;
use crate::{anim, apps, central, liquid, log, menubar, shell, tray, ui, widgets};

#[path = "flow.rs"]
mod flow;
#[path = "t3code.rs"]
pub(crate) mod t3code;
#[path = "ilha_share.rs"]
mod ilha_share;
#[path = "ilha_mirror.rs"]
mod ilha_mirror;
#[path = "simpmusic.rs"]
mod simpmusic;

const WM_IL_FRAME: u32 = WM_APP + 1;
const WM_IL_MEDIA: u32 = WM_APP + 2;
const WM_IL_CAPS: u32 = WM_APP + 3;
const WM_IL_PRIV: u32 = WM_APP + 4;
const WM_IL_DOWN: u32 = WM_APP + 5;
const WM_IL_BRI: u32 = WM_APP + 6;
const WM_IL_BOTAO: u32 = WM_APP + 7;
// a IA da Ilha: WM_IL_IA (Win+J / `assistente`), WM_IL_PALAVRA (voz::palavra ouviu o nome), WM_IL_VOZ (o ditado),
// WM_IL_IARESP (a resposta do serviço, wParam = número da pergunta, lParam = Box<IaFim>)
const WM_IL_IA: u32 = WM_APP + 8;
const WM_IL_PALAVRA: u32 = WM_APP + 9;
const WM_IL_VOZ: u32 = WM_APP + 10;
const WM_IL_IARESP: u32 = WM_APP + 11;
const WM_IL_LETRA: u32 = WM_APP + 32;
const TM_IA: usize = 15;
const TM_IAFIM: usize = 16;
const TM_IAMUSICA: usize = 17;
const TM_IALEMBRA: usize = 18;
const TM_PISCA: usize = 19;
const TM_PISCAQ: usize = 20;
const TM_HOVER: usize = 1;
const TM_LEAVE: usize = 2;
const TM_PEEK: usize = 3;
const TM_HUD: usize = 4;
const TM_EQ: usize = 5;
const TM_PAUSE: usize = 6;
const TM_GONE: usize = 7;
const TM_TICK: usize = 8;
const TM_STATS: usize = 9;
const TM_CAPS: usize = 10;
const TM_OLA: usize = 11;
const TM_FULL: usize = 12;
const TM_ARRASTO: usize = 13;
const TM_TEMPOFF: usize = 14;
const TM_FLASH: usize = 108;
const TM_CLIP: usize = 120;
/// a Ilha aberta fica aberta até um clique fora dela (pedido de 02/12/2026: "tem que ficar até o usuário clicar fora
/// ou fechar por ele mesmo, isso vale pro notch todo"): antes ela fechava quando o ponteiro saía. Este relógio olha os
/// botões do mouse enquanto ela está aberta e fecha no clique que cai fora da janela dela.
const TM_FORA: usize = 142;
/// (02/12/2026: "só na aba Chat ela não pode sumir; nas outras, fica 3-4 segundos parada até o usuário interagir de
/// novo") fora do Chat, o ponteiro saiu e não voltou em 3,5 s: fecha
const TM_SAIDA: usize = 143;
/// a conversa contínua (pedido de 02/12/2026: "a IA continua captando depois que o usuário chamou, dá para conversar
/// sem parar"; ajuste ilha_ia_continuo): acabou de falar a resposta, volta a ouvir sozinha. Para com um silêncio
/// (ninguém falou), com "pode parar"/"tchau"/"é só isso", com Esc/o X ou um clique fora
const TM_CONT: usize = 145;
/// a escuta do nome conferida a cada 5 s: com a IA parada e o nome ligado, se a escuta morreu, liga de novo (issue #561)
const TM_PALAVRA: usize = 146;
const WM_IL_SIMP: u32 = WM_APP + 81;
const TM_CAPTURE_TOOLS: usize = 152;
const WM_IL_FLOW: u32 = WM_APP + 80;
const WM_IL_T3: u32 = WM_APP + 79;
const WM_IL_T3_REPLY: u32 = WM_APP + 82;
const WM_IL_PERIPH: u32 = WM_APP + 83;
const WM_IL_AGENDA: u32 = WM_APP + 84;
const WM_IL_POWER: u32 = WM_APP + 85;
const WM_IL_VOLUME_READY: u32 = WM_APP + 86;
const TM_T3: usize = 150;
/// a pessoa falou por cima da resposta (voz::vigia_interrupcao): a Ilha já se calou e a gravação segue
const WM_IL_INTERROMPE: u32 = WM_APP + 31;
static SEM_OUVIR: AtomicBool = AtomicBool::new(false);
/// a ligação acaba quando a resposta que está tocando terminar (o "Até mais!" ou a confirmação do @end)
static LIGA_FIM: AtomicBool = AtomicBool::new(false);
/// encerrar a conversa contínua / a ligação (pedido da pessoa ou o @end da IA): a resposta atual ainda é falada
fn conversa_encerra() {
    CONTINUO.store(false, Ordering::SeqCst);
    if px().liga {
        LIGA_FIM.store(true, Ordering::SeqCst);
    }
}
static CONTINUO: AtomicBool = AtomicBool::new(false);
static REOUVIR: AtomicBool = AtomicBool::new(false);
fn continuo_ligado() -> bool {
    shell::setting("ilha_ia_continuo", "0") == "1"
}
/// volta a ouvir na conversa contínua
fn cont_ouvir() {
    if !CONTINUO.load(Ordering::SeqCst) || !ia().on {
        return;
    }
    REOUVIR.store(true, Ordering::SeqCst);
    let a = ia();
    a.fase = IaFase::Nada;
    ia_comeca();
}
/// a pessoa pediu para parar ("pode parar", "tchau", "encerra a call", "Jarvis, desliga"...). 02/12/2026: a lista exata
/// não pegava "pode encerrar a call"; agora vale um verbo de encerrar com "call/ligação/conversa", ou o verbo sozinho
/// numa frase curta. "desliga a luz" não encerra (o objeto não é a conversa)
fn e_pedido_de_parar(q: &str) -> bool {
    let t: String = q.to_lowercase().chars().map(|c| match c {
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' => 'u',
        'ç' => 'c',
        c if c.is_alphanumeric() || c == ' ' => c,
        _ => ' ',
    }).collect();
    // sem o nome do assistente e as palavras de enchimento
    let nome: String = ia().nome.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    const ENCHE: [&str; 16] = ["pode", "por", "favor", "ja", "agora", "a", "o", "essa", "esta", "isso", "ai", "entao", "ok", "ei", "hey", "please"];
    let palavras: Vec<&str> = t.split_whitespace().filter(|p| !ENCHE.contains(p) && (nome.is_empty() || !nome.ends_with(*p))).collect();
    let j = palavras.join(" ");
    const FIM: [&str; 18] = ["parar", "para", "pare", "chega", "tchau", "ate mais", "ate logo", "e so", "so", "obrigado e so", "valeu e so", "encerrar", "encerra", "stop", "bye", "goodbye", "thats all", "that s all"];
    if FIM.contains(&j.as_str()) {
        return true;
    }
    const VERBO: [&str; 9] = ["encerr", "deslig", "finaliz", "termin", "parar", "para", "acab", "fecha", "sair"];
    const OBJ: [&str; 9] = ["call", "chamada", "ligacao", "conversa", "papo", "escuta", "conversacao", "microfone", "chat"];
    let tem_verbo = palavras.iter().any(|p| VERBO.iter().any(|v| p.starts_with(v)) || matches!(*p, "end" | "hang" | "stop"));
    let tem_obj = palavras.iter().any(|p| OBJ.contains(p));
    // "encerra a call", "pode desligar a ligação"; ou o verbo sozinho numa frase curta ("desliga", "pode encerrar")
    (tem_verbo && tem_obj) || (palavras.len() == 1 && palavras.first().is_some_and(|p| ["encerr", "deslig", "finaliz", "termin"].iter().any(|v| p.starts_with(v))))
}
/// a aba Chat (a Conversa do assistente): só ela fica aberta até um clique fora
fn aba_chat() -> bool {
    s().tab == TAB_IA && ia().sub == 0
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Notch,
    Ilha,
    Aviso,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Hidden,
    Idle,
    Media,
    Timer,
    Hud,
    Peek,
    Open,
    Ia,
    FlowLive,
    Claude,
    T3Prompt,
    CaptureTools,
}
const TAB_HOME: usize = 0;
const TAB_TIMER: usize = 1;
const TAB_CLIP: usize = 2;
const TAB_SHELF: usize = 3;
const TAB_STATS: usize = 4;
const TAB_IA: usize = 5; // só com a IA ligada (ilha_ia)
const TAB_FLOW: usize = 6;
const TAB_T3: usize = 7;
const TAB_CAPTURE: usize = 8;
const TAB_CLAUDE: usize = 9;
const TAB_QUOTA: usize = 10;
const TAB_N: usize = 11;

#[derive(Default)]
struct CaptureRecording {
    status: u8,
    changed_at: u64,
    elapsed_ms: u64,
}
static CAPTURE_RECORDING: Global<CaptureRecording> = Global::new(CaptureRecording { status: 0, changed_at: 0, elapsed_ms: 0 });
const TM_CAPTURE_RECORDING: usize = 21;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hud {
    Peripheral,
    Vol,
    Caps,
    Bat,
    Copy,
    Shot,
    Bri,
    Aviso,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    Sequoia,
    Tahoe,
    Golden,
    Leopard,
}
// medidas em pt
const WMAX0: f32 = 470.0;
const HMAX0: f32 = 210.0;
/// o painel do assistente (a ilha aberta "médio" em 1,0x ou "grande" em 1,35x, sobre a base 660 x 400 pt)
const PANEL_Z_MEDIO: f32 = 1.0;
const PANEL_Z_GRANDE: f32 = 1.35;
const PANEL_W0: f32 = 660.0;
const PANEL_H0: f32 = 400.0;
fn panel_z() -> f32 {
    if notch() { return 1.0; }
    if ia().panel_z > 0.0 { ia().panel_z } else { PANEL_Z_GRANDE }
}
fn panel_h_scale() -> f32 {
    if notch() { 1.0 } else if (panel_z() - PANEL_Z_MEDIO).abs() < 0.01 { 0.75 } else { 1.0 }
}
fn panel_w() -> f32 {
    PANEL_W0 * panel_z()
}
fn panel_h() -> f32 {
    PANEL_H0 * panel_z() * panel_h_scale() + 6.0
}
/// a ilha compacta com visualizador (ilha_tamanho=compacto): combina capa/visualizador integrado com menu flutuante desfocado
const MEDIO_W: f32 = 436.0;
const MEDIO_H: f32 = 158.0;
const K_MEDIO_MENU: u64 = 0xA100_0000_0000_0050;
/// a janela: o maior tamanho (aberta) com folga para a mola e a sombra; com a ilha compacta/média/grande, cresce junto
fn wmax() -> f32 {
    if notch() && ia().grande {
        // a câmera (160) e, dos dois lados para continuar centrado, a coluna das bolhas
        BORING_OPEN_W + 160.0 + 2.0 * BOLHAS_COLUNA
    } else if ia().grande {
        WMAX0.max(panel_w() + 38.0 + 40.0)
    } else if ia().medio {
        WMAX0.max(MEDIO_W + 38.0 + 40.0)
    } else {
        WMAX0
    }
}
fn hmax() -> f32 {
    if ia().grande {
        HMAX0.max(s().bar_pt + 40.0 + panel_h() + 30.0)
    } else if ia().medio {
        HMAX0.max(s().bar_pt + MEDIO_H + 64.0)
    } else {
        HMAX0
    }
}
const PILL_H: f32 = 22.0;
const OPEN_W: f32 = 300.0;
const BODY_H: f32 = 106.0;
const NOTCH_W: f32 = 185.0;
const BORING_OPEN_W: f32 = 640.0;
/// a coluna das bolhas ao lado do notch, com a margem até a borda da tela
const BOLHAS_COLUNA: f32 = 40.0;
/// a largura do monitor da ilha em pt, medida no place()
static TELA_W: AtomicI32 = AtomicI32::new(i32::MAX);
/// (largura do notch aberto, o que a câmera acrescenta) para as bolhas caberem na tela
fn boring_larguras(tela: f32) -> (f32, f32) {
    let livre = tela - 2.0 * BOLHAS_COLUNA;
    (BORING_OPEN_W.min(livre).max(480.0), if livre >= BORING_OPEN_W + 160.0 { 160.0 } else { 0.0 })
}
fn boring_larg() -> (f32, f32) {
    boring_larguras(TELA_W.load(Ordering::Relaxed) as f32)
}
const BORING_OPEN_H: f32 = 190.0;
const TM_BORING_STATUS: usize = 153;
const TM_BORING_MIRROR: usize = 151;
const WING_ACT: f32 = 12.0;
const WING_HUD: f32 = 18.0;
const CLIP_MAX: usize = 20;
const CLIP_ROWS: usize = 4;
const CLIP_ARQS: char = '\u{1}';

/// mola do SwiftUI (resposta, amortecimento), integrada por quadro: pode trocar de alvo no meio
#[derive(Clone, Copy, Default)]
struct Spr {
    x: f32,
    v: f32,
    t: f32,
}
impl Spr {
    fn step(&mut self, dt_ms: f32, response: f32, damping: f32, eps: f32) -> bool {
        // solução exata: o mesmo caminho a 60, 144 ou 240 Hz, e um quadro atrasado não muda a curva
        let wn = std::f32::consts::TAU / response;
        let dt = (dt_ms / 1000.0).max(0.0);
        let (y, v) = (self.x - self.t, self.v);
        if damping < 0.9999 {
            let z = damping.max(0.0) * wn;
            let wd = (wn * wn - z * z).sqrt();
            let (sn, cs) = (wd * dt).sin_cos();
            let e = (-z * dt).exp();
            self.x = self.t + e * (y * cs + (v + z * y) / wd * sn);
            self.v = e * (v * cs - (z * v + wn * wn * y) / wd * sn);
        } else {
            let c = v + wn * y;
            let e = (-wn * dt).exp();
            self.x = self.t + e * (y + c * dt);
            self.v = e * (v - wn * c * dt);
        }
        if (self.x - self.t).abs() < eps && self.v.abs() < eps * 10.0 {
            self.x = self.t;
            self.v = 0.0;
            return false;
        }
        true
    }
}
#[derive(Default)]
struct Peek {
    title: String,
    sub: String,
    glyph: u16,
    sym: &'static str,
    color: Cor,
    click: Option<Box<dyn Fn()>>,
    /// o "olá" escrito à mão de quando o PC liga (issue #8)
    ola: bool,
}
#[derive(Clone, Default)]
struct Media {
    has: bool,
    playing: bool,
    shuffle: bool,
    can_shuffle: bool,
    can_seek: bool,
    range_only: bool,
    position_estimated: bool,
    seek_min: f64,
    seek_max: f64,
    /// o modo de repetir do GSMTC (MediaPlaybackAutoRepeatMode: 0 nenhum, 1 a faixa, 2 a lista) e se o app deixa trocar
    repeat: i32,
    can_repeat: bool,
    title: String,
    artist: String,
    album: String,
    aumid: String,
    art: Vec<u8>,
    aw: u32,
    ah: u32,
    art_gen: u32,
    anim_mp4: String,
    anim_gen: u32,
    tint: Cor,
    pos: f64,
    len: f64,
    start: f64,
    at: f64,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HitId {
    None,
    Tab,
    Gear,
    Prev,
    Play,
    Next,
    Shuf,
    /// o aleatório e o repetir de verdade (GSMTC), só quando o app deixa trocar (pedido de vanerd no Discord)
    Embaralha,
    Repete,
    Out,
    Seek,
    Art,
    Preset,
    TPause,
    TStop,
    TPlus,
    Clip,
    ClipClr,
    Shelf,
    ShelfClr,
    TMinus,
    IaX,
    IaMic,
    IaSub,
    IaItem,
    IaExp,
    Painel,
    MCor,
    MOlhos,
    MAcess,
    MHumor,
    Entrada,
    Enviar,
    MTipo,
    AppVol,
    AppMute,
    Sugestao,
    // o painel (ilha_painel.rs)
    Roda,
    TIniciar,
    TRecente,
    TSom,
    Tarefa,
    Quick,
    ChatMsg,
    MemFundo,
    AjToggle,
    AjPagina,
    AjCc,
    AjMais,
    AjSlider,
    LigaIni,
    LigaFim,
    LigaMudo,
    LigaToque,
    ConvNova,
    ConvItem,
    ConvApaga,
    IaProvPill,
    IaModPill,
    IaMenu,
    VzLingua,
    VzLinguaItem,
    VzSo,
    VzImporta,
    VzPlay,
    VzApaga,
    VzAcao,
    VzLinha,
    VzBusca,
    VzLimpa,
    TemaIlha,
    VzBarra,
    VzPagina,
    GuiaAnt,
    GuiaProx,
    GuiaPonto,
    Fonte,
    AjOuvir,
    AjWhisper,
    AjWModelo,
    AjGroq,
    ChatOuvir,
    CcWifi,
    CcBt,
    CcFoco,
    CcEscuro,
    CcBrilho,
    CcVolume,
    CcMudo,
    FlowWing,
    FlowItem,
    FlowFocus,
    BoringCalendarDay,
    BoringCalendarList,
    BoringReminderComplete,
    BoringCalendarOpen,
    BoringMeetingJoin,
    BoringShelfPreview,
    BoringShelfSelect,
    BoringShelfRemove,
    BoringShelfShare,
    BoringMirror,
    Cafeina,
    Pomodoro,
    BoringMirrorCamera,
    BoringBatteryDetails,
    BoringBatterySettings,
    BoringHudVolume,
    BoringHudBrightness,
    BoringMediaSkip,
    BoringMediaVolume,
    LyricJump,
    BoringMusicQueue,
    BoringQueueTrack,
    BoringMusicCompact,
    T3Wing,
    T3Thread,
    T3Focus,
    CaptureTool,
    T3PromptOpt,
    T3PromptApprove,
    T3PromptInput,
    T3PromptSend,
    T3PromptClose,
    T3TaskList,
    T3TaskRow,
    T3TaskPage,
    T3View,
    T3ActivityRow,
    T3ActivityPage,
    T3CopyDetail,
    T3CurrentStep,
    SimpItem,
    IaQuotaRefresh,
    MedioBtn,
    MedioBg,
    MedioTab,
}
#[derive(Clone, Copy)]
struct Hit {
    id: HitId,
    r: RectF,
    arg: i32,
}
#[derive(Default)]
struct Stats {
    cpu: VecDeque<f32>,
    mem: VecDeque<f32>,
    net: VecDeque<f32>,
    cpu_now: f32,
    mem_now: f32,
    down: f64,
    up: f64,
}
#[derive(Clone)]
struct Fonts {
    title: IDWriteTextFormat,
    sub: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_r: IDWriteTextFormat,
    small_c: IDWriteTextFormat,
    wing_r: IDWriteTextFormat,
    big: IDWriteTextFormat,
    val: IDWriteTextFormat,
    chip: IDWriteTextFormat,
    icon_s: IDWriteTextFormat,
    icon_l: IDWriteTextFormat,
    sub_c: IDWriteTextFormat, // #342: a letra centrada, no mesmo tipo e tamanho do resto do painel
    letra: IDWriteTextFormat,
}
struct S {
    wnd: HWND,
    faixa: HWND,
    temp: bool,
    botao_em: POINT,
    full_checado: u64,
    full_pendente: bool,
    /// 0 no lugar, 1 acima do topo da tela: sai e volta assim quando um vídeo entra e sai da tela cheia
    sobe: Spr,
    s: ui::GpuSurface,
    on: bool,
    letra_on: bool,
    notes_on: bool,
    vol_on: bool,
    hover_open: bool,
    copy_on: bool,
    copy_files: bool,
    shot_clip: bool,
    peripheral: (String, String, i32, String),
    aviso_txt: String,
    copy_at: u32,
    style: Style,
    bar_pt: f32,
    full: bool,
    overview: bool,
    shown: bool,
    mode: Mode,
    prev: Mode,
    mode_at: f64,
    frame_at: f64,
    spring_kind: i32,
    w: Spr,
    h: Spr,
    rt: Spr,
    rb: Spr,
    a: Spr,
    /// com o fundo de vidro (ilha_vidro=1): 0 = corpo preto (fechada, música, avisos), 1 = Liquid Glass (aberta)
    vid: Spr,
    running: bool,
    rgn: RECT,
    /// tamanho do buffer no último quadro apresentado (mudou: apresenta inteiro)
    ultimo_w: i32,
    ultimo_h: i32,
    fonts: Option<Fonts>,
    tf_ola: Option<IDWriteTextFormat>,
    open_on: bool,
    hover_in: bool,
    pause_hold: bool,
    drag_in: bool,
    tab: usize,
    hub_style: bool,
    hub_music: bool,
    music_compact_on: bool,
    panel_scroll: f32,
    expanded_content_override_h: f32,
    tab_at: f64,
    tab_dir: f32,
    peek_on: bool,
    peek: Peek,
    hud_on: bool,
    hud: Hud,
    vol: f32,
    bri: f32,
    mute: bool,
    caps: bool,
    bat_pct: i32,
    charge_start: u64,
    saver: bool,
    bat_ac: bool,
    priv_: i32,
    priv_reg: i32,
    has_battery: bool,
    t_run: bool,
    t_paused: bool,
    t_end: f64,
    t_left: f64,
    t_total: f64,
    m: Media,
    art_gen_ui: u32,
    art: Option<ID2D1Bitmap>,
    meter: Option<IAudioMeterInformation>,
    meter_at: f64,
    eq_frame: f64,
    eq_timer_ms: u32,
    bars: [f32; 4],
    clips: VecDeque<String>,
    clip_tentou: i32,
    clip_top: usize,
    self_copy: bool,
    shelf: Vec<String>,
    shelf_icons: HashMap<String, Option<ID2D1Bitmap>>,
    /// a geração do dispositivo da interface (ui::gpu_geracao) em que art e shelf_icons foram feitos
    ger_ui: u32,
    st: Stats,
    last_idle: u64,
    last_kern: u64,
    /// a última amostra do Sistema (anim::now)
    stats_at: f64,
    last_user: u64,
    last_net_at: f64,
    net_last: HashMap<u32, (u32, u32)>,
    hits: Vec<Hit>,
    hover_hit: HitId,
    hover_arg: i32,
    press_hit: HitId,
    press_arg: i32,
    pressed_queue_video_id: Option<String>,
    press_pt: POINT,
    flash_at: f64,
    flash_clip: i32,
    theme: Theme,
    ola_tentativas: i32,
    flow: flow::Snapshot,
    claude_on: bool,
    cl: crate::ilha_claude::Estado,
    t3: t3code::Snapshot,
    t3_sel: usize,
    t3_selected_id: String,
    t3_view: usize,
    t3_activity_scroll: usize,
    t3_activity_selected: Option<usize>,
    t3_task_scroll: usize,
    t3_task_rows: usize,
    t3_task_selected: Option<usize>,
    t3_reply: String,
    t3_reply_focus: bool,
    t3_prompt_hidden: String,
    t3_sending: Option<String>,
    t3_reply_error: Option<String>,
    flow_signal_energy: f64,
    flow_signal_phase: f64,
    flow_signal_last: f64,
    painel_estilo: String,
    /// modo foto: onde a janela estaria (px)
    foto: Option<(f32, f32)>,
}
static SS: Global<Option<S>> = Global::new(None);
fn s() -> &'static mut S {
    SS.get().get_or_insert_with(|| S {
        wnd: HWND::default(),
        faixa: HWND::default(),
        temp: false,
        botao_em: POINT::default(),
        full_checado: 0,
        full_pendente: false,
        sobe: Spr::default(),
        s: ui::GpuSurface::default(),
        on: false,
        letra_on: false,
        notes_on: true,
        vol_on: true,
        hover_open: true,
        copy_on: true,
        copy_files: false,
        shot_clip: false,
        peripheral: Default::default(),
        aviso_txt: String::new(),
        copy_at: 0,
        style: Style::Notch,
        bar_pt: 24.0,
        full: false,
        overview: false,
        shown: false,
        mode: Mode::Hidden,
        prev: Mode::Hidden,
        mode_at: 0.0,
        frame_at: 0.0,
        spring_kind: 0,
        w: Spr::default(),
        h: Spr::default(),
        rt: Spr::default(),
        rb: Spr::default(),
        a: Spr::default(),
        vid: Spr::default(),
        running: false,
        rgn: RECT::default(),
        ultimo_w: 0,
        ultimo_h: 0,
        fonts: None,
        tf_ola: None,
        open_on: false,
        hover_in: false,
        pause_hold: false,
        drag_in: false,
        tab: TAB_HOME,
        hub_style: false,
        hub_music: false,
        music_compact_on: false,
        panel_scroll: 0.0,
        expanded_content_override_h: 0.0,
        tab_at: -1e9,
        tab_dir: 1.0,
        peek_on: false,
        peek: Peek::default(),
        hud_on: false,
        hud: Hud::Vol,
        vol: 0.0,
        bri: 0.0,
        mute: false,
        caps: false,
        bat_pct: 0,
        charge_start: 0,
        saver: false,
        bat_ac: false,
        priv_: 0,
        priv_reg: 0,
        has_battery: false,
        t_run: false,
        t_paused: false,
        t_end: 0.0,
        t_left: 0.0,
        t_total: 0.0,
        m: Media::default(),
        art_gen_ui: u32::MAX,
        art: None,
        meter: None,
        meter_at: -1e9,
        eq_frame: 0.0,
        eq_timer_ms: 0,
        bars: [0.18; 4],
        clips: VecDeque::new(),
        clip_tentou: 0,
        clip_top: 0,
        self_copy: false,
        shelf: Vec::new(),
        shelf_icons: HashMap::new(),
        ger_ui: 0,
        st: Stats::default(),
        last_idle: 0,
        last_kern: 0,
        stats_at: 0.0,
        last_user: 0,
        last_net_at: 0.0,
        net_last: HashMap::new(),
        hits: Vec::new(),
        hover_hit: HitId::None,
        hover_arg: -1,
        press_hit: HitId::None,
        press_arg: -1,
        pressed_queue_video_id: None,
        press_pt: POINT::default(),
        flash_at: 0.0,
        flash_clip: -1,
        theme: Theme::Sequoia,
        ola_tentativas: 0,
        flow: flow::Snapshot::default(),
        claude_on: false,
        cl: Default::default(),
        t3: t3code::Snapshot::default(),
        t3_sel: 0,
        t3_selected_id: String::new(),
        t3_view: 0,
        t3_activity_scroll: 0,
        t3_activity_selected: None,
        t3_task_scroll: 0,
        t3_task_rows: 0,
        t3_task_selected: None,
        t3_reply: String::new(),
        t3_reply_focus: false,
        t3_prompt_hidden: String::new(),
        t3_sending: None,
        t3_reply_error: None,
        flow_signal_energy: 0.0,
        flow_signal_phase: 0.0,
        flow_signal_last: 0.0,
        painel_estilo: "limpo".into(),
        foto: None,
    })
}
static WND: AtomicIsize = AtomicIsize::new(0);
fn post(m: u32, w: usize, l: isize) -> bool {
    let h = WND.load(Ordering::Relaxed);
    h != 0 && unsafe { PostMessageW(HWND(h as *mut _), m, WPARAM(w), LPARAM(l)).is_ok() }
}
pub fn notify_peripherals() {
    post(WM_IL_PERIPH, 0, 0);
}
const WHITE: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
const GRAY: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.55 };
const GRAY2: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.35 };
const ORANGE: Cor = Cor { r: 1.0, g: 0.62, b: 0.04, a: 1.0 };
const GREEN: Cor = Cor { r: 0.2, g: 0.84, b: 0.29, a: 1.0 };
const RED: Cor = Cor { r: 1.0, g: 0.27, b: 0.23, a: 1.0 };
fn sc() -> f32 {
    if s().foto.is_some() {
        ui::foto_scale()
    } else {
        ui::scale(s().wnd) * escala_ilha()
    }
}
/// Discord (3mk, 05/12/2026: "make it scaleable from settings"): ilha_escala em % (70-150, padrão 100 = como sempre).
/// Entra no fator de escala da janela (sc), então tudo é desenhado em vetor no tamanho novo, sem esticar bitmap; o
/// place() usa o mesmo fator para a janela e para a altura da barra (o notch continua do tamanho exato da barra)
static ESCALA: AtomicI32 = AtomicI32::new(100);
fn escala_ilha() -> f32 {
    ESCALA.load(Ordering::Relaxed) as f32 / 100.0
}
/// Discord (3mk): o fio claro em volta da ilha (ilha_contorno, desligado por padrão)
static CONTORNO: AtomicBool = AtomicBool::new(false);
/// Discord (3mk: "make the notch shows in the both monitors"): ilha_monitor=todos (padrão principal). A ilha é uma só e
/// acompanha o monitor do ponteiro (o caminho de menor risco: nada de duas cópias com mídia, timer e IA para manter em
/// sincronia). Ela só troca de monitor parada (nunca aberta, com o ponteiro em cima ou arrastando). MON guarda o monitor
/// atual (0 = o principal)
static TODOS: AtomicBool = AtomicBool::new(false);
static MON: AtomicIsize = AtomicIsize::new(0);
/// o monitor onde a ilha fica: o principal ou, com ilha_monitor=todos, o último em que o ponteiro esteve
fn mon_ilha() -> HMONITOR {
    unsafe {
        let prim = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let m = MON.load(Ordering::Relaxed);
        if !TODOS.load(Ordering::Relaxed) || m == 0 {
            return prim;
        }
        let h = HMONITOR(m as *mut std::ffi::c_void);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // o monitor pode ter sido desligado: volta ao principal
        if GetMonitorInfoW(h, &mut mi).as_bool() { h } else { prim }
    }
}
/// com ilha_monitor=todos e mais de um monitor: olha o monitor do ponteiro (2 vezes por segundo, só neste caso)
const TM_MONITOR: usize = 147;
fn monitor_vigia() {
    let st = s();
    if st.wnd.0.is_null() || st.foto.is_some() {
        return;
    }
    unsafe {
        if TODOS.load(Ordering::Relaxed) && st.on && GetSystemMetrics(SM_CMONITORS) > 1 {
            SetTimer(st.wnd, TM_MONITOR, 500, None);
        } else {
            let _ = KillTimer(st.wnd, TM_MONITOR);
            MON.store(0, Ordering::Relaxed);
        }
    }
}
fn monitor_segue() {
    let st = s();
    unsafe {
        let mut c = POINT::default();
        if GetCursorPos(&mut c).is_err() {
            return;
        }
        let m = MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST);
        let atual = mon_ilha();
        if m == atual || st.open_on || st.hover_in || st.drag_in || st.peek_on || ia().fase != IaFase::Nada {
            return;
        }
        MON.store(m.0 as isize, Ordering::Relaxed);
        log!("ilha: segue o ponteiro para outro monitor");
        place();
        menubar::notch_status_changed();
        if st.shown {
            update();
            if !st.running {
                st.rgn = RECT::default();
                paint();
            }
        }
    }
}
/// Discord (12951, 05/12/2026: "make jarvis microphone not showing as privacy dot"): com privacidade_sem_wacos=1
/// (desligado por padrão), o microfone aberto pelo próprio WacOS só para escutar o nome do assistente não acende a
/// bolinha laranja; ouvindo um comando de verdade, acende (como a Siri no Mac). A vigia do registro manda o uso do
/// WacOS no bit 4 (o 1 é o de outros apps)
static PRIV_SEM_WACOS: AtomicBool = AtomicBool::new(false);
/// o assistente está ouvindo um comando agora (não só a palavra de ativação)
fn ouvindo_comando() -> bool {
    crate::voz::ouvindo() || ia().fase == IaFase::Ouvindo
}
/// microfone (1) e câmera (2) que valem para a bolinha, a partir dos bits da vigia (4 = microfone só do WacOS)
fn priv_efetivo(reg: i32) -> i32 {
    let filtra = PRIV_SEM_WACOS.load(Ordering::Relaxed) && !ouvindo_comando();
    let mut v = reg & 3;
    if reg & 4 != 0 && !filtra {
        v |= 1;
    }
    let mut t = tray::privacy_bits();
    // o ícone de privacidade do Windows diz o nome do app no texto: só o WacOS usando, ignora com o filtro
    if filtra && t & 1 != 0 && tray::privacy_so_wacos() {
        t &= !1;
    }
    v | t
}
/// TM_PRIVSEM: com o filtro ligado e o WacOS usando o microfone, relê a cada meio segundo (o comando começa e acaba sem
/// mexer no registro, porque o microfone continua aberto pela escuta do nome)
const TM_PRIVSEM: usize = 148;
/// a saída animada para um vídeo em tela cheia passou do tempo (o relógio de quadros parou): some de vez
const TM_SOME: usize = 149;

// ================= mídia (thread própria, por eventos)
struct MediaShared {
    md: Media,
    wake: bool,
    rebind: bool,
    cmds: Vec<(i32, f64)>,
    /// a capa na tela: reconhece a da faixa anterior chegando atrasada (issue #218)
    art_hash: u64,
}
static MMX: Mutex<Option<MediaShared>> = Mutex::new(None);
static MCV: Condvar = Condvar::new();
static M_THREAD: AtomicBool = AtomicBool::new(false);
/// Polling de seek fica ativo apenas com letras sincronizadas habilitadas.
static LETRA_ATIVA: AtomicBool = AtomicBool::new(false);
/// já há um WM_IL_MEDIA esperando na fila da ilha (GitHub #197)
static MEDIA_NA_FILA: AtomicBool = AtomicBool::new(false);
fn with_m<R>(f: impl FnOnce(&mut MediaShared) -> R) -> R {
    let mut g = MMX.lock().unwrap();
    f(g.get_or_insert_with(|| MediaShared { md: Media::default(), wake: false, rebind: false, cmds: Vec::new(), art_hash: 0 }))
}
fn media_wake(rebind: bool) {
    with_m(|m| {
        m.wake = true;
        m.rebind |= rebind;
    });
    MCV.notify_all();
}
pub fn media_wake_lock() {
    media_wake(true);
}
fn live_playback_pos(pos: f64, at_ms: f64, len: f64, playing: bool, has: bool, now_ms: f64) -> f64 {
    let mut live = if pos.is_finite() && pos > 0.0 { pos } else { 0.0 };
    if playing && has && now_ms.is_finite() && at_ms.is_finite() {
        let dt = (now_ms - at_ms) / 1000.0;
        if dt > 0.0 && dt < 6.0 * 3600.0 {
            live += dt;
        }
    }
    if len.is_finite() && len > 1.0 {
        live = live.min(len);
    }
    live
}
fn sync_auth_media() {
    let now_ms = anim::now();
    let snap = with_m(|m| {
        let d = &m.md;
        let need_art = d.has && !d.art.is_empty() && crate::bloqueio_midia::needs_art(d.art_gen);
        let mut flags = 0u32;
        if d.can_shuffle {
            flags |= 1 << 0;
        }
        if d.shuffle {
            flags |= 1 << 1;
        }
        if d.can_repeat {
            flags |= 1 << 2;
        }
        flags |= ((d.repeat.clamp(0, 2) as u32) & 0x3) << 3;
        let live_pos = live_playback_pos(d.pos, d.at, d.len, d.playing, d.has, now_ms);
        (
            d.has,
            d.playing,
            d.tint,
            live_pos,
            d.len,
            d.title.clone(),
            d.artist.clone(),
            d.album.clone(),
            d.art_gen,
            d.aw,
            d.ah,
            if need_art { d.art.clone() } else { Vec::new() },
            flags,
            d.anim_gen,
            d.anim_mp4.clone(),
        )
    });
    crate::bloqueio_midia::publish(
        snap.0, snap.1, snap.2, snap.3, snap.4, &snap.5, &snap.6, &snap.7, snap.8, snap.9, snap.10, &snap.11, snap.12, snap.13, &snap.14,
    );
}
/// FNV-1a dos pixels: diz se a capa que o app mandou é a mesma que já está na ilha (PR #223, issue #218)
fn hash_art(px: &[u8]) -> u64 {
    let mut h = 14695981039346656037u64;
    for &b in px {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}
/// capa atrasada: quantas vezes já esperou a da faixa nova; e acordar em instantes para tentar de novo
#[derive(Default)]
struct Retentar {
    vezes: i32,
    logo: bool,
}
/// cor das barrinhas e do tempo restante: a média da capa, viva e clara o bastante para aparecer no preto
fn art_tint(px: &[u8]) -> Cor {
    let (mut r, mut g, mut b, mut n) = (0.0f64, 0.0, 0.0, 0.0);
    for p in px.chunks_exact(4).step_by(7) {
        let a = p[3] as f64;
        if a < 8.0 {
            continue;
        }
        let (pb, pg, pr) = (p[0] as f64 / a, p[1] as f64 / a, p[2] as f64 / a);
        let wgt = 0.25 + (pr.max(pg).max(pb) - pr.min(pg).min(pb)); // cores vivas pesam mais
        r += pr * wgt;
        g += pg * wgt;
        b += pb * wgt;
        n += wgt;
    }
    if n <= 0.0 {
        return WHITE;
    }
    let (r, g, b) = (r / n, g / n, b / n);
    let mx = r.max(g).max(b).max(0.001);
    let (r, g, b) = (r / mx, g / mx, b / mx);
    let k = 0.25;
    col((r + (1.0 - r) * k) as f32, (g + (1.0 - g) * k) as f32, (b + (1.0 - b) * k) as f32, 1.0)
}
/// a sessão que está tocando; senão a "atual" do Windows (pausada/mudando/parada); senão qualquer outra pausada/parada
fn pick_session(mgr: &GlobalSystemMediaTransportControlsSessionManager) -> Option<GlobalSystemMediaTransportControlsSession> {
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as PS;
    let cur = mgr.GetCurrentSession().ok();
    let status = |x: &GlobalSystemMediaTransportControlsSession| x.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok();
    let cur_st = cur.as_ref().and_then(&status);
    if cur_st == Some(PS::Playing) {
        return cur;
    }
    let mut paused = None;
    let mut stopped = None;
    if let Ok(all) = mgr.GetSessions() {
        for x in all {
            match status(&x) {
                Some(PS::Playing) => return Some(x),
                Some(PS::Paused | PS::Changing) if paused.is_none() => paused = Some(x),
                Some(PS::Stopped) if stopped.is_none() => stopped = Some(x),
                _ => {}
            }
        }
    }
    if matches!(cur_st, Some(PS::Paused | PS::Changing)) {
        return cur;
    }
    paused.or(cur).or(stopped)
}
fn ticks_now() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}
/// Checagem leve para players que atrasam/omitem TimelinePropertiesChanged ao buscar.
/// Não relê metadados/capa nem acessa rede; uma única chamada síncrona ao GSMTC.
fn refresh_timeline(ses: &GlobalSystemMediaTransportControlsSession) -> Result<bool> {
    let tl = ses.GetTimelineProperties()?;
    let (start, end, mut pos) = (
        tl.StartTime()?.Duration as f64 / 1e7,
        tl.EndTime()?.Duration as f64 / 1e7,
        tl.Position()?.Duration as f64 / 1e7,
    );
    let len = (end - start).max(0.0);
    pos -= start;
    let playing = with_m(|m| m.md.playing);
    if playing && len > 1.0 {
        let age = (ticks_now() - tl.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if age > 0.0 && age < 6.0 * 3600.0 {
            pos += age;
        }
    }
    if !pos.is_finite() {
        return Ok(false);
    }
    pos = pos.max(0.0);
    if len > 1.0 {
        pos = pos.min(len);
    }
    let now = anim::now();
    let mut seeked = false;
    with_m(|m| {
        if !m.md.has || len <= 1.0 {
            return;
        }
        let expected = live_playback_pos(m.md.pos, m.md.at, m.md.len, m.md.playing, m.md.has, now);
        // Pequeno atraso de GSMTC (<1,8 s atrás do relógio local enquanto toca) não deve puxar a barra para trás.
        let backward_jitter = m.md.playing && pos < expected && (expected - pos) < 1.8;
        if !backward_jitter && is_seek(expected, pos) {
            m.md.pos = pos;
            m.md.len = len;
            m.md.start = start;
            m.md.at = now;
            seeked = true;
        }
    });
    Ok(seeked)
}
const SEEK_EPSILON_SECONDS: f64 = 0.45;
fn is_seek(expected: f64, actual: f64) -> bool {
    expected.is_finite() && actual.is_finite() && (actual - expected).abs() >= SEEK_EPSILON_SECONDS
}
fn wake_handler<A, B>(rebind: bool) -> TypedEventHandler<A, B>
where
    A: RuntimeType + 'static,
    B: RuntimeType + 'static,
{
    TypedEventHandler::new(move |_, _| {
        media_wake(rebind);
        Ok(())
    })
}
/// a capa pela internet (01/12/2026: o Spotify às vezes não manda a capa para o Windows): quando o app não manda nenhuma,
/// procura a faixa na busca do iTunes (sem chave; vai só "artista título") e baixa a capa de 600 px. Ajuste
/// ilha_capa_busca (Ajustes > Ilha Dinâmica), ligado por padrão. Os pedidos vão pelo curl.exe do Windows.
static CAPA_BUSCA: AtomicBool = AtomicBool::new(true);
fn http_get(url: &str) -> Option<Vec<u8>> {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let o = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-L", "--max-time", "10", url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    (o.status.success() && !o.stdout.is_empty()).then_some(o.stdout)
}
fn http_content_length(url: &str) -> u64 {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let Ok(o) = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-I", "-L", "--max-time", "6", url])
        .creation_flags(0x0800_0000)
        .output() else { return 0 };
    if !o.status.success() {
        return 0;
    }
    let txt = String::from_utf8_lossy(&o.stdout);
    let mut cl = 0u64;
    for line in txt.lines() {
        let low = line.trim().to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("content-length:") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                cl = v;
            }
        }
    }
    cl
}
fn http_get_to_file_progress(url: &str, dest: &std::path::Path, max_secs: u32, total_bytes: u64, on_pct: impl Fn(u8)) -> bool {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let secs = max_secs.to_string();
    let Some(dest_str) = dest.to_str() else { return false };
    let Ok(mut child) = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-L", "--max-time", &secs, "-o", dest_str, url])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn() else { return false };
    let mut step = 0u64;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) => {
                step += 1;
                let cur = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                let pct = if total_bytes > 0 {
                    ((cur.saturating_mul(100)) / total_bytes).clamp(2, 99) as u8
                } else {
                    ((step * 5).clamp(5, 92)) as u8
                };
                on_pct(pct);
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            Err(_) => return false,
        }
    }
}
fn decode_bytes(b: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use comum::windows::Win32::Graphics::Imaging::*;
    unsafe {
        let is = SHCreateMemStream(Some(b))?;
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = f.CreateDecoderFromStream(&is, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = f.CreateFormatConverter().ok()?;
        cv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0, 0);
        cv.GetSize(&mut w, &mut h).ok()?;
        // o tamanho vem do cabeçalho da imagem: um arquivo pequeno pode declarar bilhões de pixels e esgotar a memória do Shell
        if w == 0 || h == 0 || w as u64 * h as u64 > 25_000_000 {
            return None;
        }
        let mut px = vec![0u8; (w * h * 4) as usize];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some((w, h, px))
    }
}
struct ItunesSong {
    artist: String,
    track: String,
    collection: String,
    collection_url: String,
    artwork_100: String,
}
fn url_encode_term(term: &str) -> String {
    term.bytes()
        .map(|c| match c {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' => (c as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{c:02X}"),
        })
        .collect()
}
fn norm_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        for lc in ch.to_lowercase() {
            if lc.is_alphanumeric() {
                out.push(lc);
                last_space = false;
            } else if !last_space {
                out.push(' ');
                last_space = true;
            }
        }
    }
    out.trim().to_string()
}
fn strip_enclosed_tags(input: &str, only_version_or_noise: bool) -> String {
    let mut s = input.to_string();
    loop {
        let trimmed = s.trim_end();
        let mut cut = None;
        for (open, close) in [('(', ')'), ('[', ']')] {
            if trimmed.ends_with(close) {
                if let Some(idx) = trimmed.rfind(open) {
                    let inner = trimmed[idx + 1..trimmed.len() - 1].to_lowercase();
                    let is_noise = open == '['
                        || inner.contains("official")
                        || inner.contains("lyric")
                        || inner.contains("audio")
                        || inner.contains("video")
                        || inner.contains("visualizer")
                        || inner.starts_with("feat")
                        || inner.starts_with("ft.")
                        || inner.starts_with("ft ")
                        || inner.starts_with("with ")
                        || matches!(inner.trim(), "hd" | "hq" | "4k" | "mv" | "m/v" | "explicit");
                    let is_ver = inner.contains("acoustic")
                        || inner.contains("remix")
                        || inner.contains("live")
                        || inner.contains("remaster")
                        || inner.contains("version")
                        || inner.contains("edit")
                        || inner.contains("slowed")
                        || inner.contains("sped up")
                        || inner.contains("deluxe")
                        || inner.contains("instrumental");
                    if is_noise || (!only_version_or_noise && is_ver) {
                        cut = Some(idx);
                        break;
                    }
                }
            }
        }
        if let Some(idx) = cut {
            let candidate = trimmed[..idx].trim();
            if !candidate.is_empty() {
                s = candidate.to_string();
                continue;
            }
        }
        break;
    }
    s.trim().to_string()
}
fn strip_trailing_dash_tag(s: &str, include_versions: bool) -> String {
    let mut out = s.trim().to_string();
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = out.rfind(sep) {
            let rhs = out[idx + sep.len()..].to_lowercase();
            let is_noise = rhs.contains("official")
                || rhs.contains("lyric")
                || rhs.contains("audio")
                || rhs.contains("video")
                || rhs.contains("topic")
                || (include_versions
                    && (rhs.contains("remaster")
                        || rhs.contains("acoustic")
                        || rhs.contains("remix")
                        || rhs.contains("live")
                        || rhs.contains("radio edit")
                        || rhs.contains("version")
                        || rhs.contains("single")
                        || rhs == "ep"));
            if is_noise && !out[..idx].trim().is_empty() {
                out = out[..idx].trim().to_string();
            }
        }
    }
    out
}
fn clean_artist_str(raw: &str) -> String {
    let mut a = raw.trim().to_string();
    for sep in [" • ", " · ", " | "] {
        if let Some(i) = a.find(sep) {
            if !a[..i].trim().is_empty() {
                a.truncate(i);
            }
        }
    }
    a = strip_trailing_dash_tag(&a, true);
    let low = a.to_lowercase();
    if low.ends_with("vevo") && a.len() > 7 {
        a.truncate(a.len() - 4);
    }
    a.trim().to_string()
}
fn primary_artist_str(clean_artist: &str) -> String {
    let mut best = clean_artist.trim();
    for sep in [",", ";", "&", " x ", " X ", " ft.", " Ft.", " feat.", " Feat."] {
        if let Some(i) = best.find(sep) {
            let cand = best[..i].trim();
            if !cand.is_empty() {
                best = cand;
            }
        }
    }
    best.trim().to_string()
}
fn split_artist_tokens(s: &str) -> Vec<String> {
    let replaced = s
        .replace('&', ",")
        .replace(';', ",")
        .replace(" feat. ", ",")
        .replace(" Feat. ", ",")
        .replace(" ft. ", ",")
        .replace(" Ft. ", ",")
        .replace(" featuring ", ",")
        .replace(" x ", ",")
        .replace(" X ", ",");
    replaced
        .split(',')
        .map(norm_words)
        .filter(|t| t.len() >= 2)
        .collect()
}
fn artists_match(playing_artist: &str, primary_artist: &str, itunes_artist: &str) -> bool {
    let pa_norm = norm_words(primary_artist);
    if pa_norm.is_empty() {
        return true;
    }
    let ia_norm = norm_words(itunes_artist);
    if ia_norm.is_empty() {
        return false;
    }
    if ia_norm == pa_norm || ia_norm.contains(&pa_norm) || pa_norm.contains(&ia_norm) {
        return true;
    }
    let mut p_toks = split_artist_tokens(playing_artist);
    if !p_toks.contains(&pa_norm) {
        p_toks.push(pa_norm);
    }
    let i_toks = split_artist_tokens(itunes_artist);
    for pt in &p_toks {
        for it in &i_toks {
            if pt == it || (pt.len() >= 4 && it.contains(pt.as_str())) || (it.len() >= 4 && pt.contains(it.as_str())) {
                return true;
            }
        }
    }
    false
}
fn titles_match(base_title: &str, itunes_track: &str) -> bool {
    let bt = norm_words(base_title);
    let it = norm_words(&strip_enclosed_tags(itunes_track, false));
    if bt.is_empty() || it.is_empty() {
        return false;
    }
    if bt == it || it.contains(&bt) || bt.contains(&it) {
        return true;
    }
    let b_words: Vec<&str> = bt.split_whitespace().filter(|w| w.len() >= 2).collect();
    let i_words: Vec<&str> = it.split_whitespace().collect();
    if b_words.is_empty() {
        return false;
    }
    let hits = b_words.iter().filter(|w| i_words.contains(w)).count();
    hits * 2 >= b_words.len()
}
fn clean_track_artist_for_lookup(titulo: &str, artista: &str, album: &str) -> (String, String, String, String, String) {
    let mut full_artist = clean_artist_str(artista);
    let mut t = titulo.trim().to_string();
    if let Some(i) = t.find(" | ") {
        if !t[..i].trim().is_empty() {
            t.truncate(i);
        }
    }
    let mut primary = primary_artist_str(&full_artist);
    for sep in [" - ", " – ", " — "] {
        if let Some(idx) = t.find(sep) {
            let lhs = t[..idx].trim();
            let rhs = t[idx + sep.len()..].trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                let lhs_is_artist = primary.is_empty()
                    || artists_match(&full_artist, &primary, &clean_artist_str(lhs));
                if lhs_is_artist {
                    if primary.is_empty() {
                        full_artist = clean_artist_str(lhs);
                        primary = primary_artist_str(&full_artist);
                    }
                    t = rhs.to_string();
                    break;
                }
            }
        }
    }
    let clean_t = strip_trailing_dash_tag(&strip_enclosed_tags(&t, true), false);
    let base_t = strip_trailing_dash_tag(&strip_enclosed_tags(&clean_t, false), true);
    let clean_al = strip_trailing_dash_tag(&strip_enclosed_tags(album.trim(), true), true);
    (clean_t, base_t, full_artist, primary, clean_al)
}
fn query_itunes_songs(term: &str, limit: usize) -> Vec<ItunesSong> {
    if term.trim().is_empty() {
        return Vec::new();
    }
    let encoded = url_encode_term(term);
    let Some(bytes) = http_get(&format!("https://itunes.apple.com/search?entity=song&limit={limit}&term={encoded}")) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Vec::new();
    };
    let Some(arr) = val.get("results").and_then(|r| r.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let collection_url = item.get("collectionViewUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let artwork_100 = item.get("artworkUrl100").and_then(|v| v.as_str()).unwrap_or("").to_string();
            if collection_url.is_empty() && artwork_100.is_empty() {
                return None;
            }
            Some(ItunesSong {
                artist: item.get("artistName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                track: item.get("trackName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                collection: item.get("collectionName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                collection_url,
                artwork_100,
            })
        })
        .collect()
}
fn canonical_album_url(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}
fn extract_mvod_m3u8(html: &str) -> Option<String> {
    let mk = html.find("https://mvod.itunes.apple.com/")?;
    let me = mk + html[mk..].find(".m3u8")? + 5;
    Some(html[mk..me].to_string())
}
fn query_itunes_art(term: &str, primary_artist: &str) -> Option<(u32, u32, Vec<u8>)> {
    let songs = query_itunes_songs(term, 4);
    let pick = songs
        .iter()
        .find(|s| !s.artwork_100.is_empty() && artists_match(primary_artist, primary_artist, &s.artist))
        .or_else(|| songs.iter().find(|s| !s.artwork_100.is_empty()))?;
    let url = pick.artwork_100.replace("100x100bb", "600x600bb");
    decode_bytes(&http_get(&url)?)
}
#[derive(Default)]
struct DurationLookup {
    pending: Option<(String, String)>,
    active: Option<(String, String)>,
    completed: Option<(String, String, Option<f64>)>,
    running: bool,
}
static MEDIA_DURATION_LOOKUP: Mutex<Option<DurationLookup>> = Mutex::new(None);
fn request_media_duration(title: &str, artist: &str) {
    // Reuse the existing opt-in for internet artwork/track metadata.
    if !CAPA_BUSCA.load(Ordering::Relaxed) || title.is_empty() || artist.is_empty() { return; }
    let key = (title.to_string(), artist.to_string());
    let mut lock = MEDIA_DURATION_LOOKUP.lock().unwrap();
    let state = lock.get_or_insert_with(DurationLookup::default);
    if state.pending.as_ref() == Some(&key) || state.active.as_ref() == Some(&key)
        || state.completed.as_ref().is_some_and(|(t, a, _)| t == title && a == artist) { return; }
    state.pending = Some(key);
    if state.running { return; }
    state.running = true;
    drop(lock);
    std::thread::spawn(|| loop {
        let (title, artist) = {
            let mut lock = MEDIA_DURATION_LOOKUP.lock().unwrap();
            let state = lock.as_mut().unwrap();
            let Some(key) = state.pending.take() else { state.active = None; state.running = false; return; };
            state.active = Some(key.clone());
            key
        };
        let duration = if CAPA_BUSCA.load(Ordering::Relaxed) { comum::rede::music_duration(&title, &artist) } else { None };
        {
            let mut lock = MEDIA_DURATION_LOOKUP.lock().unwrap();
            let state = lock.as_mut().unwrap();
            state.active = None;
            state.completed = Some((title, artist, duration));
        }
        post(WM_IL_MEDIA, 0, 0);
    });
}
fn metadata_media_duration(title: &str, artist: &str) -> f64 {
    if !CAPA_BUSCA.load(Ordering::Relaxed) { return 0.0; }
    MEDIA_DURATION_LOOKUP.lock().unwrap().as_ref().and_then(|state| state.completed.as_ref())
        .filter(|(t, a, _)| t == title && a == artist).and_then(|(_, _, duration)| *duration).unwrap_or(0.0)
}
fn estimated_position(previous: f64, elapsed_ms: f64, playing: bool, duration: f64, seek: Option<f64>) -> f64 {
    if let Some(position) = seek { return position.max(0.0); }
    let elapsed = if playing && (0.0..21_600_000.0).contains(&elapsed_ms) { elapsed_ms / 1000.0 } else { 0.0 };
    let next = previous + elapsed;
    if duration > 1.0 && next >= duration && playing { next % duration } else { next }
}

#[test]
fn zero_samples_with_duration_keep_the_playback_clock() {
    let mut pos = 0.0;
    for _ in 0..15 { pos = estimated_position(pos, 1000.0, true, 240.0, None); }
    assert_eq!(pos, 15.0);
    assert_eq!(estimated_position(pos, 3000.0, false, 240.0, None), 15.0);
    assert_eq!(estimated_position(pos, 1000.0, true, 240.0, Some(0.0)), 0.0);
    assert_eq!(estimated_position(pos, 1000.0, true, 240.0, Some(72.0)), 72.0);
}
fn fetch_apple_motion_mp4(titulo: &str, artista: &str, album: &str) -> Option<String> {
    let (clean_t, base_t, clean_a, primary, clean_al) = clean_track_artist_for_lookup(titulo, artista, album);
    if clean_t.is_empty() && base_t.is_empty() {
        return None;
    }

    let mut terms: Vec<String> = Vec::new();
    let mut push_term = |s: String| {
        let s = s.trim().to_string();
        if !s.is_empty() && !terms.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
            terms.push(s);
        }
    };
    if !primary.is_empty() {
        push_term(format!("{primary} {clean_t}"));
        if !clean_al.is_empty() && norm_words(&clean_al) != norm_words(&clean_t) {
            push_term(format!("{primary} {clean_al} {base_t}"));
        }
        if !base_t.is_empty() && norm_words(&base_t) != norm_words(&clean_t) {
            push_term(format!("{primary} {base_t}"));
        }
        if norm_words(&clean_a) != norm_words(&primary) {
            push_term(format!("{clean_a} {clean_t}"));
        }
    } else {
        push_term(clean_t.clone());
        if !base_t.is_empty() {
            push_term(base_t.clone());
        }
    }

    let mut candidates: Vec<(i32, ItunesSong)> = Vec::new();
    let mut seen_canon = std::collections::HashSet::new();
    let al_norm = norm_words(&clean_al);
    let ct_norm = norm_words(&clean_t);
    for term in terms {
        for r in query_itunes_songs(&term, 8) {
            if r.collection_url.is_empty() {
                continue;
            }
            if !primary.is_empty() && !artists_match(&clean_a, &primary, &r.artist) {
                continue;
            }
            let r_al = norm_words(&r.collection);
            let same_album = !al_norm.is_empty() && (r_al == al_norm || r_al.contains(&al_norm) || al_norm.contains(&r_al));
            if !titles_match(&base_t, &r.track) && !same_album {
                continue;
            }
            let canon = canonical_album_url(&r.collection_url).to_string();
            if !seen_canon.insert(canon) {
                continue;
            }
            let col_low = r.collection.to_lowercase();
            let trk_low = r.track.to_lowercase();
            let mut score = 0i32;
            if same_album {
                score += 100;
            }
            if norm_words(&r.track) == ct_norm {
                score += 40;
            }
            if !col_low.contains(" - single") && !col_low.contains(" - ep") {
                score += 25;
            }
            if !col_low.contains("soundtrack") && !col_low.contains("greatest hits") && !col_low.contains("karaoke") {
                score += 15;
            }
            if !trk_low.contains("live") && !col_low.contains("live") {
                score += 10;
            }
            if !trk_low.contains("remix") && !col_low.contains("remix") {
                score += 10;
            }
            candidates.push((score, r));
        }
        if candidates.len() >= 8 {
            break;
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));

    let mut master_url = None;
    for (_, cand) in candidates.into_iter().take(6) {
        let Some(html_bytes) = http_get(&cand.collection_url) else {
            continue;
        };
        let html = String::from_utf8_lossy(&html_bytes);
        if let Some(m) = extract_mvod_m3u8(&html) {
            master_url = Some(m);
            break;
        }
    }
    let master_url = master_url?;

    let master_bytes = http_get(&master_url)?;
    let master = String::from_utf8_lossy(&master_bytes);
    let sub_url = ["960x960.m3u8", "1080x1080.m3u8", "486x486.m3u8", ".m3u8"]
        .iter()
        .find_map(|pat| {
            master
                .lines()
                .map(|l| l.trim())
                .find(|l| !l.starts_with('#') && l.contains(pat) && !l.contains("iframes"))
                .map(|l| {
                    if l.starts_with("http") {
                        l.to_string()
                    } else if let Some(slash) = master_url.rfind('/') {
                        format!("{}{}", &master_url[..=slash], l)
                    } else {
                        l.to_string()
                    }
                })
        })?;

    let sub_bytes = http_get(&sub_url)?;
    let sub = String::from_utf8_lossy(&sub_bytes);
    let mp4_rel = sub
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.starts_with('#') && l.contains(".mp4"))?;
    let mp4_url = if mp4_rel.starts_with("http") {
        mp4_rel.to_string()
    } else if let Some(slash) = sub_url.rfind('/') {
        format!("{}{}", &sub_url[..=slash], mp4_rel)
    } else {
        mp4_rel.to_string()
    };

    let cache_dir = std::env::var_os("LOCALAPPDATA")
        .map(|p| std::path::PathBuf::from(p).join("WacOS").join("cache"))?;
    let _ = std::fs::create_dir_all(&cache_dir);
    let h = hash_art(format!("{}|{}|{}", clean_t.to_lowercase(), primary.to_lowercase(), clean_al.to_lowercase()).as_bytes());
    let dest = cache_dir.join(format!("anim_{h:016x}.mp4"));
    if let Ok(md) = std::fs::metadata(&dest) {
        if md.len() > 50_000 {
            crate::bloqueio_midia::set_anim_progress(2, 100);
            return Some(dest.to_string_lossy().into_owned());
        }
    }

    crate::bloqueio_midia::set_anim_progress(1, 2);
    let total_bytes = http_content_length(&mp4_url);
    let tmp = cache_dir.join(format!("anim_{h:016x}.tmp"));
    if !http_get_to_file_progress(&mp4_url, &tmp, 45, total_bytes, |pct| {
        crate::bloqueio_midia::set_anim_progress(1, pct);
    }) {
        let _ = std::fs::remove_file(&tmp);
        crate::bloqueio_midia::set_anim_progress(3, 0);
        return None;
    }
    if std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0) < 50_000 {
        let _ = std::fs::remove_file(&tmp);
        crate::bloqueio_midia::set_anim_progress(3, 0);
        return None;
    }
    let _ = std::fs::rename(&tmp, &dest);
    crate::bloqueio_midia::set_anim_progress(2, 100);

    if let Ok(rd) = std::fs::read_dir(&cache_dir) {
        let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let p = e.path();
                let name = p.file_name()?.to_string_lossy();
                if name.starts_with("anim_") && name.ends_with(".mp4") {
                    let mt = e.metadata().ok()?.modified().ok()?;
                    Some((mt, p))
                } else {
                    None
                }
            })
            .collect();
        if files.len() > 6 {
            files.sort_by_key(|(mt, _)| *mt);
            for (_, old) in &files[..files.len() - 6] {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    Some(dest.to_string_lossy().into_owned())
}
fn capa_da_internet(titulo: &str, artista: &str) -> Option<(u32, u32, Vec<u8>)> {
    let (clean_t, base_t, clean_a, primary, _) = clean_track_artist_for_lookup(titulo, artista, "");
    if !primary.is_empty() {
        if let Some(res) = query_itunes_art(&format!("{primary} {clean_t}"), &primary) {
            return Some(res);
        }
        if base_t != clean_t && !base_t.is_empty() {
            if let Some(res) = query_itunes_art(&format!("{primary} {base_t}"), &primary) {
                return Some(res);
            }
        }
    }
    if norm_words(&clean_a) != norm_words(&primary) && !clean_a.is_empty() {
        if let Some(res) = query_itunes_art(&format!("{clean_a} {clean_t}"), &primary) {
            return Some(res);
        }
    }
    query_itunes_art(clean_t.trim(), &primary)
}
/// GitHub #197: espera um pedido WinRT da mídia no máximo `ms`. O .get() esperava para sempre por um app que não
/// responde (a thread da mídia parava e a ilha ficava presa no estado antigo); passado o prazo, o pedido é cancelado
fn espera<T: RuntimeType + 'static>(op: Result<comum::windows::Foundation::IAsyncOperation<T>>, ms: u64) -> Result<T> {
    use comum::windows::Foundation::AsyncStatus;
    let op = op?;
    let t0 = unsafe { GetTickCount64() };
    while op.Status()? == AsyncStatus::Started {
        if unsafe { GetTickCount64() } - t0 >= ms {
            let _ = op.Cancel();
            return Err(Error::from(E_ABORT));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    op.GetResults()
}
fn read_session(ses: &GlobalSystemMediaTransportControlsSession, cmds: Vec<(i32, f64)>, last_key: &mut String, ret: &mut Retentar) -> Result<()> {
    let (old_app, old_start) = with_m(|m| (m.md.aumid.clone(), m.md.start));
    let same_app = ses.SourceAppUserModelId().map(|id| id.to_string() == old_app).unwrap_or(false);
    let start_now = ses.GetTimelineProperties().and_then(|tl| tl.StartTime()).map(|t| t.Duration as f64 / 1e7).unwrap_or(old_start);
    let mut accepted_seek = None;
    for (c, v) in cmds {
        // A session change must not send a pending command to another player.
        if !same_app || (c == 5 && (!v.is_finite() || v < 0.0)) { continue; }
        if c == 5 && simpmusic::clock(&old_app, Some(v)).is_some() { continue; }
        let result = match c {
            1 => ses.TryTogglePlayPauseAsync().and_then(|a| a.get()),
            2 => ses.TrySkipNextAsync().and_then(|a| a.get()),
            3 => ses.TrySkipPreviousAsync().and_then(|a| a.get()),
            4 => ses.TryChangeShuffleActiveAsync(v != 0.0).and_then(|a| a.get()),
            6 => ses.TryChangeAutoRepeatModeAsync(comum::windows::Media::MediaPlaybackAutoRepeatMode(v as i32)).and_then(|a| a.get()),
            5 => ses.TryChangePlaybackPositionAsync(((v + start_now) * 1e7) as i64).and_then(|a| a.get()),
            _ => continue,
        };
        if matches!(c, 2 | 3) && matches!(result, Ok(false)) {
            crate::central::skip_fallback(c == 2);
        }
        if c == 5 {
            if !matches!(result, Ok(true)) { log!("ilha: media session rejected seek"); }
            else { accepted_seek = Some(v); std::thread::sleep(std::time::Duration::from_millis(120)); }
        }
    }
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as PS;
    let pi = ses.GetPlaybackInfo()?;
    let st = pi.PlaybackStatus()?;
    let mut out = Media {
        has: matches!(st, PS::Playing | PS::Paused | PS::Changing | PS::Stopped),
        playing: st == PS::Playing,
        ..Default::default()
    };
    if let Ok(c) = pi.Controls() {
        out.can_shuffle = c.IsShuffleEnabled().unwrap_or(false);
        out.can_seek = c.IsPlaybackPositionEnabled().unwrap_or(false);
        out.can_repeat = c.IsRepeatEnabled().unwrap_or(false);
    }
    if let Ok(rp) = pi.AutoRepeatMode() {
        out.repeat = rp.Value().map(|m| m.0).unwrap_or(0);
    }
    if let Ok(sh) = pi.IsShuffleActive() {
        out.shuffle = sh.Value().unwrap_or(false);
    }
    out.aumid = ses.SourceAppUserModelId()?.to_string();
    let p = espera(ses.TryGetMediaPropertiesAsync(), 3000)?;
    out.title = p.Title()?.to_string();
    out.artist = p.Artist()?.to_string();
    out.album = p.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
    let native_duration = simpmusic::refresh_native_track(&out.title, &out.artist, out.aumid.to_ascii_lowercase().contains("simpmusic"));
    if out.title.is_empty() {
        out.has = false; // aba do navegador parada
    }
    let tl = ses.GetTimelineProperties()?;
    let (start, end, mut pos) = (tl.StartTime()?.Duration as f64 / 1e7, tl.EndTime()?.Duration as f64 / 1e7, tl.Position()?.Duration as f64 / 1e7);
    out.start = start;
    let seek_end = tl.MaxSeekTime().map(|t| t.Duration as f64 / 1e7).unwrap_or(start);
    let seek_start = tl.MinSeekTime().map(|t| t.Duration as f64 / 1e7).unwrap_or(start);
    out.seek_min = (seek_start - start).max(0.0);
    out.seek_max = (seek_end - start).max(0.0);
    out.range_only = end <= start && out.seek_max > 1.0;
    out.len = if end > start { end - start } else if out.range_only { out.seek_max } else { 0.0 };
    if native_duration > 1.0 && (out.len <= 1.0 || out.range_only) {
        out.len = native_duration;
        out.range_only = false;
    }
    pos -= start;
    // Some players publish a duration but refresh a zero position every second.
    out.position_estimated = pos <= 0.0;
    if out.has && (out.len <= 1.0 || out.range_only) { request_media_duration(&out.title, &out.artist); }
    if out.playing && !out.position_estimated {
        // o app avisa a posição de vez em quando: soma o tempo desde o aviso
        let age = (ticks_now() - tl.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if age > 0.0 && age < 6.0 * 3600.0 {
            pos += age;
        }
    }
    let key = format!("{}\x1f{}\x1f{}", out.title, out.artist, out.aumid);
    let new_track = key != *last_key;
    let agora = anim::now();
    // Keep an explicitly estimated clock only when Windows has no timeline.
    // Rebase it on a successful seek, and on any real position received later.
    static EST: Global<(String, f64, f64, bool)> = Global::new((String::new(), 0.0, 0.0, false));
    let e = EST.get();
    if key != e.0 { *e = (key.clone(), 0.0, agora, false); }
    if let Some((position, duration)) = simpmusic::clock(&out.aumid, None) {
        pos = position;
        out.len = duration;
        out.range_only = false;
        out.position_estimated = false;
        out.can_seek = true;
        out.seek_min = 0.0;
        out.seek_max = duration;
    } else if out.position_estimated {
        pos = estimated_position(e.1, agora - e.2, e.3, out.len, accepted_seek);
    }
    e.1 = pos.max(0.0);
    e.2 = agora;
    e.3 = out.playing;
    out.pos = if pos < 0.0 { 0.0 } else if out.len > 1.0 && !out.range_only { pos.min(out.len) } else { pos };
    out.at = agora;
    let (art_empty, cur_hash) = with_m(|m| (m.md.art.is_empty(), m.art_hash));
    let need_art = new_track || art_empty;
    let mut settled = !need_art; // a capa desta faixa já está valendo
    let mut new_hash = 0u64;
    let mut hi_upgrade: Option<(String, String, u64, u32, u32)> = None;
    if out.has && need_art {
        let dec = p.Thumbnail().ok().and_then(|t| espera(t.OpenReadAsync(), 3000).ok()).and_then(|st| central::decode_thumb(&st));
        match dec {
            Some((w, h, px)) => {
                let mut img = ui::Img { w, h, px };
                ui::downscale(&mut img, 600); // capa em alta resolução (até 600px) para expandir nítida na tela de bloqueio
                new_hash = hash_art(&img.px);
                if new_track && !art_empty && new_hash == cur_hash && ret.vezes < 8 {
                    // a faixa mudou mas o app ainda manda a capa da anterior (Apple Music, issue #218): não grava essa
                    // nem trava a faixa; tenta de novo em ~700 ms (ou no próximo aviso)
                    ret.vezes += 1;
                    ret.logo = true;
                } else {
                    if (img.w < 360 || img.h < 360) && CAPA_BUSCA.load(Ordering::Relaxed) && !out.title.trim().is_empty() {
                        hi_upgrade = Some((out.title.clone(), out.artist.clone(), new_hash, img.w, img.h));
                    }
                    out.tint = art_tint(&img.px);
                    (out.aw, out.ah, out.art) = (img.w, img.h, img.px);
                    settled = true;
                    ret.vezes = 0;
                }
            }
            None if new_track && p.Thumbnail().is_err() && ret.vezes < 5 => {
                // o Spotify às vezes manda o título antes da capa: espera mais um pouco (5 x 0,7 s) antes de desistir
                ret.vezes += 1;
                ret.logo = true;
            }
            None => {
                let net = if new_track && CAPA_BUSCA.load(Ordering::Relaxed) { capa_da_internet(&out.title, &out.artist) } else { None };
                match net {
                    Some((w, h, px)) => {
                        let mut img = ui::Img { w, h, px };
                        ui::downscale(&mut img, 600);
                        new_hash = hash_art(&img.px);
                        out.tint = art_tint(&img.px);
                        (out.aw, out.ah, out.art) = (img.w, img.h, img.px);
                        log!("ilha: '{}' sem capa do app; capa da internet", out.title);
                    }
                    None if new_track => log!("ilha: '{}' sem capa", out.title),
                    None => {}
                }
                settled = true;
                ret.vezes = 0;
            }
        }
    }
    let mut anim_track_changed = false;
    with_m(|m| {
        if out.has && settled && need_art {
            // faixa nova (ou a capa chegou depois)
            m.md.art = std::mem::take(&mut out.art);
            (m.md.aw, m.md.ah, m.md.tint) = (out.aw, out.ah, out.tint);
            m.md.art_gen = m.md.art_gen.wrapping_add(1);
            m.art_hash = new_hash; // 0 quando a faixa nova não tem capa: a da anterior não vale mais
        }
        if m.md.title != out.title
            || m.md.artist != out.artist
            || m.md.album != out.album
            || (!out.has && !m.md.anim_mp4.is_empty())
        {
            anim_track_changed = out.has && !out.title.trim().is_empty();
            if !m.md.anim_mp4.is_empty() {
                m.md.anim_mp4.clear();
                m.md.anim_gen = m.md.anim_gen.wrapping_add(1);
            }
        } else if out.has
            && !out.title.trim().is_empty()
            && m.md.anim_mp4.is_empty()
            && CAPA_BUSCA.load(Ordering::Relaxed)
            && crate::bloqueio_midia::anim_enabled()
            && crate::bloqueio_midia::anim_is_idle()
        {
            anim_track_changed = true;
        }
        if !new_track && out.playing && out.has && m.md.has && m.md.playing {
            let expected = live_playback_pos(m.md.pos, m.md.at, m.md.len, true, true, agora);
            if out.pos < expected && (expected - out.pos) < 1.8 {
                out.pos = expected;
            }
        }
        let (art, aw, ah, tint, gen, anim_mp4, anim_gen) = (
            std::mem::take(&mut m.md.art),
            m.md.aw,
            m.md.ah,
            m.md.tint,
            m.md.art_gen,
            std::mem::take(&mut m.md.anim_mp4),
            m.md.anim_gen,
        );
        m.md = Media { art, aw, ah, tint, art_gen: gen, anim_mp4, anim_gen, ..out.clone() };
    });
    if anim_track_changed {
        if !CAPA_BUSCA.load(Ordering::Relaxed) || !crate::bloqueio_midia::anim_enabled() {
            crate::bloqueio_midia::set_anim_progress(0, 0);
        } else {
            let at = out.title.clone();
            let aa = out.artist.clone();
            let aal = out.album.clone();
            std::thread::spawn(move || {
                static ANIM_CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Option<String>>>> = std::sync::OnceLock::new();
                let ck = format!("{}|{}|{}", at.trim().to_lowercase(), aa.trim().to_lowercase(), aal.trim().to_lowercase());
                let cached = ANIM_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new())).lock().unwrap().get(&ck).cloned();
                let res = match cached {
                    Some(v) => {
                        match &v {
                            Some(_) => crate::bloqueio_midia::set_anim_progress(2, 100),
                            None => crate::bloqueio_midia::set_anim_progress(3, 0),
                        }
                        v
                    }
                    None => {
                        crate::bloqueio_midia::set_anim_progress(0, 0);
                        let fetched = fetch_apple_motion_mp4(&at, &aa, &aal);
                        if fetched.is_none() {
                            crate::bloqueio_midia::set_anim_progress(3, 0);
                        }
                        ANIM_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new())).lock().unwrap().insert(ck, fetched.clone());
                        fetched
                    }
                };
                if let Some(mp4) = res {
                    let mut ok = false;
                    with_m(|m| {
                        if m.md.has && m.md.title == at && m.md.artist == aa {
                            m.md.anim_mp4 = mp4;
                            m.md.anim_gen = m.md.anim_gen.wrapping_add(1);
                            ok = true;
                        }
                    });
                    if ok {
                        sync_auth_media();
                    }
                }
            });
        }
    }
    if out.has && settled {
        *last_key = key; // só trava a faixa com a capa resolvida
        if let Some((ht, ha, orig_hash, orig_w, orig_h)) = hi_upgrade {
            std::thread::spawn(move || {
                if let Some((nw, nh, npx)) = capa_da_internet(&ht, &ha) {
                    if nw > orig_w || nh > orig_h {
                        let mut hi = ui::Img { w: nw, h: nh, px: npx };
                        ui::downscale(&mut hi, 600);
                        let hi_hash = hash_art(&hi.px);
                        let hi_tint = art_tint(&hi.px);
                        let mut upgraded = false;
                        with_m(|m| {
                            if m.md.has && m.md.title == ht && m.md.artist == ha && m.art_hash == orig_hash {
                                m.md.tint = hi_tint;
                                m.md.aw = hi.w;
                                m.md.ah = hi.h;
                                m.md.art = hi.px;
                                m.md.art_gen = m.md.art_gen.wrapping_add(1);
                                m.art_hash = hi_hash;
                                crate::central::media_changed();
                                upgraded = true;
                            }
                        });
                        if upgraded {
                            sync_auth_media();
                        }
                    }
                }
            });
        }
    }
    Ok(())
}
fn media_thread() {
    let Ok(mgr) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.get()) else {
        log!("ilha: sem acesso aos controles de mídia do Windows");
        return;
    };
    let _ = mgr.CurrentSessionChanged(&wake_handler(true));
    let _ = mgr.SessionsChanged(&wake_handler(true));
    let mut ses: Option<GlobalSystemMediaTransportControlsSession> = None;
    let mut toks: (EventRegistrationToken, EventRegistrationToken, EventRegistrationToken) = Default::default();
    let mut last_key = String::new();
    let mut ret = Retentar::default();
    let mut rajada: VecDeque<u64> = VecDeque::new();
    let mut avisou_rajada = false;
    loop {
        let poll_timeline = LETRA_ATIVA.load(Ordering::Relaxed) && crate::letra::tem();
        let (rebind, cmds, timeline_only) = {
            sync_auth_media();
            let mut g = MMX.lock().unwrap();
            let playing = g.as_ref().is_some_and(|m| m.md.playing);
            let mut timeline_only = false;
            if playing && ret.logo {
                // capa atrasada (issue #218): acorda em ~700 ms para tentar de novo
                ret.logo = false;
                g = MCV.wait_timeout_while(g, std::time::Duration::from_millis(700), |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap().0;
            } else if poll_timeline {
                // Só verifica a posição enquanto letras estão ativas: 4 Hz tocando, 1 Hz pausada.
                // Eventos normais continuam usando o caminho existente e juntando rajadas.
                let intervalo = if playing { std::time::Duration::from_millis(250) } else { std::time::Duration::from_secs(1) };
                let (g2, to) = MCV.wait_timeout_while(g, intervalo, |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap();
                g = g2;
                timeline_only = to.timed_out();
            } else if playing {
                g = MCV.wait_timeout_while(g, std::time::Duration::from_secs(2), |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap().0;
            } else {
                // nada tocando: olha de novo a cada 2 s (outro app pode ter começado sem virar a sessão "atual")
                let (g2, to) = MCV.wait_timeout_while(g, std::time::Duration::from_secs(2), |m| !m.as_ref().is_some_and(|m| m.wake)).unwrap();
                g = g2;
                if to.timed_out() {
                    if let Some(m) = g.as_mut() {
                        m.rebind = true;
                    }
                }
            }
            let m = g.get_or_insert_with(|| MediaShared { md: Media::default(), wake: false, rebind: true, cmds: Vec::new(), art_hash: 0 });
            m.wake = false;
            let r = m.rebind;
            m.rebind = false;
            if timeline_only && !r && m.cmds.is_empty() {
                (false, Vec::new(), true)
            } else {
                (r, std::mem::take(&mut m.cmds), false)
            }
        };
        if timeline_only {
            if let Some(x) = &ses {
                if refresh_timeline(x).unwrap_or(false) {
                    // Recalcula a letra de imediato na Ilha e na barra de menus após saltos para frente ou para trás.
                    let _ = post(WM_IL_MEDIA, 2, 0);
                }
            }
            continue;
        }
        let lido_at = unsafe { GetTickCount64() };
        if rebind {
            let pick = pick_session(&mgr);
            let same = match (&pick, &ses) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            if !same {
                if let Some(o) = &ses {
                    let _ = o.RemoveMediaPropertiesChanged(toks.0);
                    let _ = o.RemovePlaybackInfoChanged(toks.1);
                    let _ = o.RemoveTimelinePropertiesChanged(toks.2);
                }
                ses = pick;
                if let Some(n) = &ses {
                    toks = (n.MediaPropertiesChanged(&wake_handler(false)).unwrap_or_default(), n.PlaybackInfoChanged(&wake_handler(false)).unwrap_or_default(), n.TimelinePropertiesChanged(&wake_handler(false)).unwrap_or_default());
                }
            }
        }
        let ok = match &ses {
            Some(x) => read_session(x, cmds, &mut last_key, &mut ret).is_ok(),
            None => {
                if !cmds.is_empty() {
                    log!("ilha: nenhuma sessão de mídia para o comando {}", cmds[0].0);
                }
                false
            }
        };
        if !ok && ses.is_none() && !with_m(|m| m.md.has) {
            // An unchanged empty session needs no widget or notch repaint.
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        if !ok {
            // sem sessão, ou ela fechando (o Windows devolve objetos nulos)
            with_m(|m| {
                m.md.has = false;
                m.md.playing = false;
            });
        }
        // GitHub #197: um WM_IL_MEDIA na fila por vez (cada um repinta o painel inteiro). Uma rajada de eventos do app
        // (alguns mandam dezenas ao pausar) enchia a fila da ilha mais rápido do que ela pintava, e o Shell parava de
        // responder ao mouse ("Não respondendo")
        if !MEDIA_NA_FILA.swap(true, Ordering::AcqRel) && !post(WM_IL_MEDIA, 0, 0) {
            MEDIA_NA_FILA.store(false, Ordering::Release);
        }
        crate::widgets::musica_mudou();
        crate::central::media_changed();
        // e no máximo ~20 leituras por segundo: os eventos que chegarem neste meio tempo viram uma leitura só
        let gasto = unsafe { GetTickCount64() } - lido_at;
        if gasto < 50 {
            std::thread::sleep(std::time::Duration::from_millis(50 - gasto));
        }
        rajada.push_back(lido_at);
        while rajada.front().is_some_and(|&t| lido_at - t > 5000) {
            rajada.pop_front();
        }
        if rajada.len() >= 60 && !avisou_rajada {
            avisou_rajada = true;
            log!("ilha: o app de mídia mandou {} eventos em 5 s (leituras juntadas)", rajada.len());
        }
    }
}
/// o que está tocando, para o widget da mesa
#[derive(Default)]
pub struct Tocando {
    pub has: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub aumid: String,
    pub art: Vec<u8>,
    pub aw: u32,
    pub ah: u32,
    pub art_gen: u32,
}
/// atualiza `t`; true se algo que aparece mudou (a posição da faixa não conta). A capa só é copiada quando é outra
pub fn tocando(t: &mut Tocando) -> bool {
    with_m(|m| {
        let d = &m.md;
        if t.has == d.has && t.playing == d.playing && t.art_gen == d.art_gen && t.title == d.title && t.artist == d.artist && t.aumid == d.aumid {
            return false;
        }
        if t.art_gen != d.art_gen {
            (t.art, t.aw, t.ah, t.art_gen) = (d.art.clone(), d.aw, d.ah, d.art_gen);
        }
        (t.has, t.playing) = (d.has, d.playing);
        (t.title, t.artist, t.aumid) = (d.title.clone(), d.artist.clone(), d.aumid.clone());
        true
    })
}
pub fn media_start() {
    if shell::foto() || M_THREAD.swap(true, Ordering::Relaxed) {
        return;
    }
    with_m(|m| {
        m.wake = true;
        m.rebind = true;
    });
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        media_thread();
    });
}
/// 1 tocar/pausar, 2 próxima, 3 anterior, 4 aleatório, outro: ir para o segundo `v`
pub fn media_cmd(c: i32, v: f64) {
    with_m(|m| {
        m.cmds.push((c, v));
        m.wake = true;
    });
    MCV.notify_all();
}

// ================= microfone e câmera em uso (o registro que o Windows usa para o ícone da bandeja): em uso enquanto
// LastUsedTimeStart > 0 e LastUsedTimeStop = 0 ou menor; avisado por RegNotifyChangeKeyValue
/// (outros apps, o próprio WacOS) usando agora. Os apps não empacotados ficam em NonPackaged com o caminho do .exe no
/// nome da chave (as barras viram '#'): o Shell e os ajudantes de voz (whisper-server, Piper) moram em pastas "WacOS"
/// (Programs\WacOS, %LOCALAPPDATA%\WacOS), então o nome com "wacos" separa o uso do WacOS (privacidade_sem_wacos)
fn in_use(k: HKEY) -> (bool, bool) {
    let (mut outros, mut wacos) = (false, false);
    unsafe {
        for i in 0.. {
            let mut name = [0u16; 512];
            let mut n = 512u32;
            if RegEnumKeyExW(k, i, PWSTR(name.as_mut_ptr()), &mut n, None, PWSTR::null(), None, None).is_err() {
                break;
            }
            let mut sk = HKEY::default();
            if RegOpenKeyExW(k, PCWSTR(name.as_ptr()), 0, KEY_READ, &mut sk).is_err() {
                continue;
            }
            let nome = String::from_utf16_lossy(&name[..n as usize]);
            if nome.eq_ignore_ascii_case("NonPackaged") {
                let (o, w_) = in_use(sk);
                outros |= o;
                wacos |= w_;
            } else {
                let q = |v: PCWSTR| {
                    let mut x = 0u64;
                    let mut cb = 8u32;
                    let _ = RegQueryValueExW(sk, v, None, None, Some(&mut x as *mut u64 as *mut u8), Some(&mut cb));
                    x
                };
                let (a, b) = (q(w!("LastUsedTimeStart")), q(w!("LastUsedTimeStop")));
                if a != 0 && (b == 0 || b < a) {
                    if nome.to_lowercase().contains("wacos") {
                        wacos = true;
                    } else {
                        outros = true;
                    }
                }
            }
            let _ = RegCloseKey(sk);
            // outro app usando já decide a bolinha; o uso do WacOS ainda deixa procurar os outros
            if outros {
                break;
            }
        }
    }
    (outros, wacos)
}
fn privacy_thread() {
    unsafe {
        let base = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\";
        let mut k = [HKEY::default(); 2];
        let mut ev = [HANDLE::default(); 2];
        for i in 0..2 {
            let p = wz(&format!("{base}{}", if i == 1 { "webcam" } else { "microphone" }));
            let _ = RegOpenKeyExW(HKEY_CURRENT_USER, pc(&p), 0, KEY_READ | KEY_NOTIFY, &mut k[i]);
            ev[i] = CreateEventW(None, false, false, None).unwrap_or_default();
        }
        if k[0].is_invalid() && k[1].is_invalid() {
            return;
        }
        let mut last = -1;
        loop {
            let mut bits = 0;
            for i in 0..2 {
                if k[i].is_invalid() {
                    continue;
                }
                let _ = RegNotifyChangeKeyValue(k[i], true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, ev[i], true);
                let (outros, wacos) = in_use(k[i]);
                if i == 1 {
                    // câmera: o WacOS não usa; qualquer uso conta
                    if outros || wacos {
                        bits |= 2;
                    }
                } else if outros {
                    bits |= 1;
                } else if wacos {
                    bits |= 4; // só o WacOS (a escuta do nome): o priv_efetivo decide se acende
                }
            }
            if bits != last {
                last = bits;
                post(WM_IL_PRIV, bits as usize, 0);
            }
            WaitForMultipleObjects(&ev, false, INFINITE);
            std::thread::sleep(std::time::Duration::from_millis(150)); // o app grava início/fim em seguida
        }
    }
}
/// a vigia começa uma vez só: pela ilha (ligada) ou pela barra de menus
fn start_privacy() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if s().wnd.0.is_null() || shell::foto() || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(privacy_thread);
}

// ================= downloads concluídos (pasta Downloads, ReadDirectoryChangesW)
fn downloads_thread() {
    let dir = menubar::known_folder(&FOLDERID_Downloads);
    if dir.is_empty() {
        return;
    }
    unsafe {
        let Ok(h) = CreateFileW(pc(&wz(&dir)), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) else { return };
        let mut buf = vec![0u32; 4096];
        loop {
            let mut got = 0u32;
            if ReadDirectoryChangesW(h, buf.as_mut_ptr() as *mut _, 16384, false, FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut got), None, None).is_err() {
                break;
            }
            if got == 0 {
                continue;
            }
            let mut off = 0usize;
            loop {
                let fi = &*((buf.as_ptr() as *const u8).add(off) as *const FILE_NOTIFY_INFORMATION);
                if fi.Action == FILE_ACTION_ADDED || fi.Action == FILE_ACTION_RENAMED_NEW_NAME {
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(fi.FileName.as_ptr(), fi.FileNameLength as usize / 2));
                    let low = name.to_lowercase();
                    // arquivos parciais dos navegadores e temporários: espera virar o arquivo final
                    let partial = [".crdownload", ".part", ".tmp", ".partial", ".download", ".opdownload"].iter().any(|e| low.ends_with(e))
                        || low.starts_with("unconfirmed ")
                        || low.starts_with('~')
                        || low.starts_with('.')
                        || name.contains('\\');
                    if !partial {
                        let full = format!("{dir}\\{name}");
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            let Ok(md) = std::fs::metadata(&full) else { return };
                            if md.is_dir() || md.len() == 0 {
                                return;
                            }
                            let b = Box::into_raw(Box::new(full));
                            if !post(WM_IL_DOWN, 0, b as isize) {
                                drop(Box::from_raw(b));
                            }
                        });
                    }
                }
                if fi.NextEntryOffset == 0 {
                    break;
                }
                off += fi.NextEntryOffset as usize;
            }
        }
        let _ = CloseHandle(h);
    }
}

// ================= barrinhas (nível de pico da saída padrão)
fn peak() -> f32 {
    let st = s();
    let now = anim::now();
    if st.meter.is_none() && now - st.meter_at > 3000.0 {
        st.meter_at = now;
        unsafe {
            if let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                if let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
                    st.meter = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
                }
            }
        }
    }
    match &st.meter {
        Some(m) => match unsafe { m.GetPeakValue() } {
            Ok(p) => p,
            Err(_) => {
                st.meter = None;
                0.0
            }
        },
        None => 0.0,
    }
}
fn step_bars(now: f64, interval_ms: u32) {
    let st = s();
    if anim::reduce_motion() {
        st.bars = [0.18; 4];
        return;
    }
    if now - st.eq_frame < f64::from(interval_ms) - 1.0 {
        return;
    }
    let dt = (now - st.eq_frame).clamp(1.0, 100.0) as f32;
    st.eq_frame = now;
    let t = (now / 1000.0) as f32;
    const FREQ: [f32; 4] = [7.3, 9.1, 5.7, 8.3];
    const PH: [f32; 4] = [0.3, 1.9, 3.1, 4.4];
    let mut lvl = 0.18;
    if st.m.playing {
        // Interpolate every frame, but do not increase audio driver traffic with display Hz.
        static SAMPLE: Global<(f64, f32)> = Global::new((0.0, 0.0));
        let sample = SAMPLE.get();
        if st.foto.is_none() && now - sample.0 >= 32.0 { *sample = (now, peak()); }
        let p = if st.foto.is_some() { 0.0 } else { sample.1 };
        lvl = if p > 0.002 { (0.45 + p.sqrt() * 0.8).clamp(0.0, 1.0) } else { 0.8 }; // sem medida: balanço calmo
    }
    for i in 0..4 {
        let target = if st.m.playing { lvl * (0.4 + 0.6 * (t * FREQ[i] + PH[i]).sin().abs()) } else { 0.18 };
        st.bars[i] += (target - st.bars[i]) * (1.0 - (-dt / 70.0).exp());
    }
}

// ================= Sistema
fn sample_stats() {
    let st = s();
    st.stats_at = anim::now();
    unsafe {
        let (mut fi, mut fk, mut fu) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if GetSystemTimes(Some(&mut fi), Some(&mut fk), Some(&mut fu)).is_ok() {
            let q = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
            let (i, k, u) = (q(fi), q(fk), q(fu));
            if st.last_kern != 0 {
                let di = i - st.last_idle;
                let dt = (k - st.last_kern) + (u - st.last_user);
                st.st.cpu_now = if dt != 0 { (1.0 - di as f32 / dt as f32).clamp(0.0, 1.0) } else { 0.0 };
                st.st.cpu.push_back(st.st.cpu_now);
            }
            (st.last_idle, st.last_kern, st.last_user) = (i, k, u);
        }
        let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            st.st.mem_now = ms.dwMemoryLoad as f32 / 100.0;
            st.st.mem.push_back(st.st.mem_now);
        }
        // o GetIfTable clássico, contadores de 32 bits (a diferença em u32 já trata a virada)
        let mut sz = 0u32;
        let _ = GetIfTable(None, &mut sz, false);
        if sz > 0 {
            let mut buf = vec![0u8; sz as usize];
            let t = buf.as_mut_ptr() as *mut MIB_IFTABLE;
            if GetIfTable(Some(t), &mut sz, false) == 0 {
                let n = (*t).dwNumEntries as usize;
                let rows = std::slice::from_raw_parts((*t).table.as_ptr(), n);
                let (mut din, mut dout) = (0u64, 0u64);
                for r in rows {
                    if r.dwType == MIB_IF_TYPE_LOOPBACK || r.dwOperStatus != INTERNAL_IF_OPER_STATUS(5) {
                        continue;
                    }
                    if r.dwType != MIB_IF_TYPE_ETHERNET && r.dwType != IF_TYPE_IEEE80211 {
                        continue;
                    }
                    if let Some(&(i0, o0)) = st.net_last.get(&r.dwIndex) {
                        din += r.dwInOctets.wrapping_sub(i0) as u64;
                        dout += r.dwOutOctets.wrapping_sub(o0) as u64;
                    }
                    st.net_last.insert(r.dwIndex, (r.dwInOctets, r.dwOutOctets));
                }
                let now = anim::now();
                if st.last_net_at > 0.0 && now > st.last_net_at {
                    let secs = (now - st.last_net_at) / 1000.0;
                    st.st.down = din as f64 / secs;
                    st.st.up = dout as f64 / secs;
                    st.st.net.push_back((st.st.down + st.st.up) as f32);
                }
                st.last_net_at = now;
            }
        }
    }
    for d in [&mut st.st.cpu, &mut st.st.mem, &mut st.st.net] {
        while d.len() > 40 {
            d.pop_front();
        }
    }
}
fn rate(bps: f64) -> String {
    if bps >= 1e6 {
        format!("{:.1} MB/s", bps / 1e6)
    } else {
        format!("{:.0} KB/s", bps / 1e3)
    }
}

// ================= Estante (%APPDATA%\Shell\estante.txt)
fn shelf_file() -> String {
    menubar::known_folder(&FOLDERID_RoamingAppData) + "\\Shell\\estante.txt"
}
// Selection is keyed by path, not by a shifting grid index.
static BORING_SHELF_SELECTION: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn shelf_save() {
    BORING_SHELF_SELECTION.lock().unwrap().retain(|p| s().shelf.contains(p));
    if shell::foto() {
        return;
    }
    let txt: String = s().shelf.iter().map(|p| format!("{p}\r\n")).collect();
    let f = shelf_file();
    let tmp = format!("{f}.tmp");
    // atômico: o Shell encerrado no meio deixava a prateleira vazia
    if std::fs::write(&tmp, format!("\u{FEFF}{txt}").as_bytes()).is_ok() && std::fs::rename(&tmp, &f).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
fn shelf_load() {
    BORING_SHELF_SELECTION.lock().unwrap().clear();
    let st = s();
    st.shelf.clear();
    let Ok(b) = std::fs::read(shelf_file()) else { return };
    let t = String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).into_owned();
    st.shelf = t.lines().map(|l| l.trim_end().to_string()).filter(|p| !p.is_empty() && std::path::Path::new(p).exists()).collect();
}
fn shelf_add(p: &str) {
    let st = s();
    if st.shelf.iter().any(|x| x == p) {
        return;
    }
    st.shelf.push(p.into());
    if st.shelf.len() > 24 {
        st.shelf.remove(0);
    }
    shelf_save();
}
fn shelf_icon(rt: &ID2D1RenderTarget, p: &str) -> Option<ID2D1Bitmap> {
    let st = s();
    if let Some(b) = st.shelf_icons.get(p) {
        return b.clone();
    }
    let b = ui::file_image(p, 64).and_then(|i| ui::bitmap(rt, i.w, i.h, &i.px));
    st.shelf_icons.insert(p.into(), b.clone());
    b
}
/// arrastar de volta para fora: o objeto de dados do próprio Windows para o arquivo
#[implement(IDropSource)]
struct Fonte;
impl IDropSource_Impl for Fonte_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if esc.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & 1 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
fn shelf_drag_out(i: usize) {
    let st = s();
    let Some(p) = st.shelf.get(i).cloned() else { return };
    unsafe {
        let Ok(it) = SHCreateItemFromParsingName::<_, _, IShellItem>(pc(&wz(&p)), None) else { return };
        let Ok(d) = it.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return };
        let src: IDropSource = Fonte.into();
        let mut eff = DROPEFFECT(0);
        crate::mesa::arrastando(true);
        let hr = DoDragDrop(&d, &src, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut eff);
        crate::mesa::arrastando(false);
        if hr == DRAGDROP_S_DROP && (eff.0 & DROPEFFECT_MOVE.0 != 0 || !std::path::Path::new(&p).exists()) {
            st.shelf.retain(|x| *x != p);
            shelf_save();
        }
    }
}
/// arrastar arquivos para a ilha (ou para a faixa invisível com ela desligada): abre na Estante
#[implement(IDropTarget)]
struct Alvo {
    faixa: bool,
    files: std::cell::Cell<bool>,
}
fn has_files(d: Option<&IDataObject>) -> bool {
    let fe = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    d.is_some_and(|d| unsafe { d.QueryGetData(&fe) } == S_OK)
}
fn drag_enter_ilha() {
    let st = s();
    st.drag_in = true;
    unsafe {
        let _ = KillTimer(st.wnd, TM_LEAVE);
    }
    if st.tab != TAB_SHELF {
        st.tab_dir = if TAB_SHELF > st.tab { 1.0 } else { -1.0 };
        st.tab = TAB_SHELF;
        st.tab_at = anim::now();
    }
    st.open_on = true;
    update();
}
impl IDropTarget_Impl for Alvo_Impl {
    fn DragEnter(&self, d: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let files = has_files(d);
        self.files.set(files);
        unsafe { *e = if files { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        let st = s();
        if files && self.faixa {
            // a faixa: desligada ou no estilo "Só quando houver algo"
            if !st.on || st.style == Style::Aviso {
                if !st.on {
                    st.temp = true;
                }
                unsafe {
                    let _ = KillTimer(st.wnd, TM_TEMPOFF);
                    let _ = ShowWindow(st.faixa, SW_HIDE);
                }
                log!("ilha: arquivo arrastado até o topo com a Ilha desligada: abre a Estante");
                drag_enter_ilha();
            }
        } else if files {
            drag_enter_ilha();
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let ok = if self.faixa { s().temp } else { self.files.get() };
        unsafe { *e = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if !self.faixa {
            s().drag_in = false;
            unsafe { SetTimer(s().wnd, TM_LEAVE, 400, None) };
        }
        Ok(())
    }
    fn Drop(&self, d: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let st = s();
        st.drag_in = false;
        let files = crate::dock::files_of(d);
        if !self.faixa && notch() && st.mode == Mode::Open && st.tab == TAB_SHELF && !files.is_empty() {
            let mut q = POINT { x: p.x, y: p.y };
            unsafe { let _ = comum::windows::Win32::Graphics::Gdi::ScreenToClient(st.wnd, &mut q); }
            if hit_at(pt(q.x as f32 / sc(), q.y as f32 / sc())).is_some_and(|x| x.id == HitId::BoringShelfShare) {
                let paths = files.iter().cloned().collect::<Vec<_>>();
                match ilha_share::show(st.wnd, paths) {
                    Ok(()) => unsafe { *e = DROPEFFECT_COPY; },
                    Err(err) => { log!("ilha: compartilhamento indisponível: {err}"); unsafe { *e = DROPEFFECT_NONE; } }
                }
                return Ok(());
            }
        }
        for f in &files {
            shelf_add(f);
        }
        if !files.is_empty() {
            log!("ilha: {} arquivo(s) na Estante", files.len());
            update();
        }
        unsafe {
            *e = if files.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
            SetTimer(st.wnd, TM_LEAVE, 1500, None);
        }
        if !st.running {
            paint();
        }
        Ok(())
    }
}
/// a faixa do arrasto fica no lugar do notch, no topo do monitor principal
fn poe_faixa() {
    if crate::mydockfinder::launchpad_on(mon_ilha()).is_some() {
        return;
    }
    let st = s();
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // o monitor da ilha (o principal, ou o do ponteiro com ilha_monitor=todos)
        if st.faixa.0.is_null() || !GetMonitorInfoW(mon_ilha(), &mut mi).as_bool() {
            return;
        }
        let k = ui::scale(st.faixa);
        let (w, h) = ((320.0 * k).round() as i32, (40.0 * k).round() as i32);
        let cx = (mi.rcMonitor.left + mi.rcMonitor.right) / 2;
        let _ = SetWindowPos(st.faixa, HWND_TOPMOST, cx - w / 2, mi.rcMonitor.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

// ================= Transferência: os últimos 20, num arquivo cifrado para este usuário (DPAPI). O que gerenciadores de
// senha marcam para ficar fora de históricos continua fora
fn clips_path() -> String {
    menubar::known_folder(&FOLDERID_RoamingAppData) + "\\Shell\\ilha-copias.bin"
}
static GRAVANDO: Mutex<u32> = Mutex::new(0);
static GERACAO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn save_clips() {
    if shell::foto() {
        return;
    }
    let mut all: Vec<u16> = Vec::new();
    for c in &s().clips {
        all.extend(c.encode_utf16());
        all.push(0);
    }
    let path = clips_path();
    // uma gravação por vez e só a mais nova
    let minha = GERACAO.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || unsafe {
        let _g = GRAVANDO.lock().unwrap();
        if minha != GERACAO.load(Ordering::Relaxed) {
            return;
        }
        if all.is_empty() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        let inb = CRYPT_INTEGER_BLOB { cbData: (all.len() * 2) as u32, pbData: all.as_mut_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptProtectData(&inb, w!("WacOS"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_err() {
            return;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(out.pbData as *mut _));
        let tmp = format!("{path}.tmp");
        if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    });
}
fn load_clips() {
    let Ok(mut buf) = std::fs::read(clips_path()) else { return };
    if buf.is_empty() || buf.len() >= 8 * 1024 * 1024 {
        return;
    }
    unsafe {
        let inb = CRYPT_INTEGER_BLOB { cbData: buf.len() as u32, pbData: buf.as_mut_ptr() };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptUnprotectData(&inb, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_err() {
            return;
        }
        let w = std::slice::from_raw_parts(out.pbData as *const u16, out.cbData as usize / 2);
        for part in w.split(|&c| c == 0).filter(|p| !p.is_empty()).take(CLIP_MAX) {
            s().clips.push_back(String::from_utf16_lossy(part));
        }
        let _ = LocalFree(HLOCAL(out.pbData as *mut _));
    }
}
fn read_clipboard() {
    let st = s();
    unsafe {
        let exclude = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if IsClipboardFormatAvailable(exclude).is_ok() {
            return;
        }
        let arqs = IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok();
        if !arqs && IsClipboardFormatAvailable(13).is_err() {
            return;
        }
        // quem copiou ainda segura: volta por timer, por até ~2,5 s (issue #26)
        if OpenClipboard(st.wnd).is_err() {
            st.clip_tentou += 1;
            if st.clip_tentou <= 20 {
                SetTimer(st.wnd, TM_CLIP, 120, None);
            } else {
                log!("ilha: a área de transferência ficou presa por outro app; cópia fora do histórico");
            }
            return;
        }
        let _ = KillTimer(st.wnd, TM_CLIP);
        let mut t = String::new();
        let mut skip = false;
        if let Ok(hh) = GetClipboardData(history) {
            let v = GlobalLock(HGLOBAL(hh.0)) as *const u32;
            if !v.is_null() {
                skip = *v == 0;
                let _ = GlobalUnlock(HGLOBAL(hh.0));
            }
        }
        if !skip && arqs {
            if let Ok(hd) = GetClipboardData(CF_HDROP.0 as u32) {
                let hd = HDROP(hd.0);
                let n = DragQueryFileW(hd, 0xFFFF_FFFF, None);
                if n > 0 && n <= 200 {
                    t.push(CLIP_ARQS);
                    for k in 0..n {
                        let mut f = vec![0u16; DragQueryFileW(hd, k, None) as usize + 1];
                        DragQueryFileW(hd, k, Some(&mut f));
                        if k > 0 {
                            t.push('\n');
                        }
                        t += &from_w(&f);
                    }
                }
            }
        }
        if !skip && t.is_empty() {
            if let Ok(h) = GetClipboardData(13) {
                let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
                if !p.is_null() {
                    let mut n = 0;
                    while n < 20000 && *p.add(n) != 0 {
                        n += 1;
                    }
                    t = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                    let _ = GlobalUnlock(HGLOBAL(h.0));
                }
            }
        }
        let _ = CloseClipboard();
        let t = t.trim_matches(|c| matches!(c, ' ' | '\t' | '\r' | '\n')).to_string();
        if skip || t.is_empty() || t == CLIP_ARQS.to_string() {
            return;
        }
        st.clips.retain(|x| *x != t);
        st.clips.push_front(t);
        st.clips.truncate(CLIP_MAX);
        st.clip_top = 0;
        save_clips();
    }
}
fn copy_text(t: &str) {
    let st = s();
    unsafe {
        if OpenClipboard(st.wnd).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Some(lista) = t.strip_prefix(CLIP_ARQS) {
            // arquivos: voltam como arquivos (colar no Finder copia de verdade)
            let mut w: Vec<u16> = lista.encode_utf16().map(|c| if c == '\n' as u16 { 0 } else { c }).collect();
            w.extend([0, 0]);
            let head = std::mem::size_of::<DROPFILES>();
            if let Ok(h) = GlobalAlloc(GHND, head + w.len() * 2) {
                let p = GlobalLock(h) as *mut u8;
                let df = p as *mut DROPFILES;
                (*df).pFiles = head as u32;
                (*df).fWide = true.into();
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, p.add(head), w.len() * 2);
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(CF_HDROP.0 as u32, HANDLE(h.0));
            }
        } else {
            let w: Vec<u16> = t.encode_utf16().chain(std::iter::once(0)).collect();
            if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
                std::ptr::copy_nonoverlapping(w.as_ptr(), GlobalLock(h) as *mut u16, w.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(13, HANDLE(h.0));
            }
        }
        let _ = CloseClipboard();
    }
    st.self_copy = true;
}

// ================= o que a ilha mostra
fn shows_media() -> bool {
    let st = s();
    st.m.has && (st.m.playing || st.pause_hold || (notch() && st.music_compact_on))
}
fn notch() -> bool {
    s().style == Style::Notch
}
/// cabeçalho das abas (no notch, a própria altura da barra)
fn head_h() -> f32 {
    if notch() {
        s().bar_pt
    } else {
        28.0
    }
}
fn top_off() -> f32 {
    let sobe = s().sobe.x;
    if notch() {
        -sobe * (s().bar_pt + 6.0)
    } else {
        let st = s();
        let base = ((st.bar_pt - PILL_H) / 2.0).max(0.0);
        // o painel grande no estilo Ilha desce para baixo da barra de menus (01/12/2026: em cima dela, a barra roubava os
        // cliques do trilho de ícones); a descida anda com a mola do painel
        let alvo = if ia().grande && st.mode == Mode::Open { st.bar_pt + 6.0 } else { base };
        mola_k(K_TOPO, alvo, 0.42, 0.75, 0.05, None) - sobe * (base + PILL_H + 6.0)
    }
}
const K_TOPO: u64 = 0xA100_0000_0000_0040;
fn t3_active_prompt() -> Option<t3code::PendingPrompt> {
    let st = s();
    st.t3
        .pending_prompts
        .iter()
        .find(|p| p.request_id != st.t3_prompt_hidden)
        .cloned()
}
fn send_t3_prompt(p: &t3code::PendingPrompt, answer: &str, approval: bool) {
    if s().t3_sending.is_some() {
        return;
    }
    s().t3_sending = Some(p.request_id.clone());
    s().t3_reply_error = None;
    let done = |ok| { post(WM_IL_T3_REPLY, usize::from(ok), 0); };
    if approval {
        t3code::respond_approval(&p.thread_id, &p.request_id, answer, done);
    } else {
        t3code::respond_user_input(&p.thread_id, &p.request_id, &p.question_id, answer, done);
    }
    paint();
}
fn t3_measure_h(t: &str, tf: &IDWriteTextFormat, max_w: f32) -> f32 {
    if t.trim().is_empty() {
        return 0.0;
    }
    unsafe {
        let Ok(tl) = ui::dw().CreateTextLayout(&w(t), tf, max_w.max(60.0), 400.0) else {
            return 18.0;
        };
        let mut tm = DWRITE_TEXT_METRICS::default();
        if tl.GetMetrics(&mut tm).is_ok() {
            tm.height.ceil()
        } else {
            18.0
        }
    }
}
fn t3_prompt_body_h(p: &t3code::PendingPrompt) -> f32 {
    let tf = fonte_painel(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let _ = unsafe { tf.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP) };
    let q_h = t3_measure_h(&p.question, &tf, 366.0).clamp(18.0, 130.0);
    let mut h = 24.0 + q_h + 14.0;
    if p.kind == "approval" {
        h += 42.0;
    } else {
        for opt in p.options.iter().take(4) {
            h += if opt.description.is_empty() { 30.0 } else { 42.0 };
        }
        h += 42.0; // campo de respuesta + Enviar
    }
    h + 12.0
}
fn t3_reply_focus_set(on: bool) {
    let st = s();
    if st.t3_reply_focus == on {
        return;
    }
    st.t3_reply_focus = on;
    unsafe {
        let ex = GetWindowLongPtrW(st.wnd, GWL_EXSTYLE);
        if on {
            SetWindowLongPtrW(st.wnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
            let _ = SetForegroundWindow(st.wnd);
            let _ = SetFocus(st.wnd);
        } else {
            SetWindowLongPtrW(st.wnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
        }
    }
}
fn t3_active() -> bool {
    let t3 = &s().t3;
    t3.server_alive && (t3.active_runs > 0 || t3.running_subagents > 0 || t3.pending_requests > 0)
}
fn t3_badge_count() -> usize {
    let t3 = &s().t3;
    if t3.pending_requests > 0 {
        t3.pending_requests
    } else {
        t3.active_runs.max(t3.running_subagents).max(t3.threads.len())
    }
}
fn notch_text(pt: &str, en: &str, es: &str) -> String {
    if comum::idioma::code() == "es" { es.to_owned() } else { tr_pick(pt, en) }
}

struct CaptureTools {
    clip: bool,
    kind: i32,
    selected: i32,
    picker: bool,
    mic: bool,
    system_audio: bool,
}

static CAPTURE_TOOLS: Global<CaptureTools> = Global::new(CaptureTools { clip: false, kind: 4, selected: 2, picker: false, mic: false, system_audio: false });
static CAPTURE_TOOLS_OPEN: AtomicBool = AtomicBool::new(false);
// Prazo mínimo para o seletor nativo assumir o foco ou a captura congelar a tela.
static CAPTURE_PAUSE: Global<u64> = Global::new(0);

pub(crate) fn capture_recording_changed(status: u8, elapsed_seconds: u32) {
    if !(1..=6).contains(&status) {
        return;
    }
    let recording = CAPTURE_RECORDING.get();
    let now = unsafe { GetTickCount64() };
    if recording.status == 1 {
        recording.elapsed_ms = recording.elapsed_ms.saturating_add(now.saturating_sub(recording.changed_at));
    } else if recording.status != 2 {
        recording.elapsed_ms = 0;
    }
    if matches!(status, 1 | 2) && elapsed_seconds > 0 {
        recording.elapsed_ms = u64::from(elapsed_seconds) * 1000;
    }
    recording.status = status;
    recording.changed_at = now;
    CAPTURE_TOOLS_OPEN.store(false, Ordering::Relaxed);
    *CAPTURE_PAUSE.get() = 0;
    unsafe {
        let w = s().wnd;
        let affinity = if status <= 2 { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        let _ = SetWindowDisplayAffinity(w, affinity);
        let back = vidro().back;
        if !back.is_invalid() {
            let _ = SetWindowDisplayAffinity(back, affinity);
        }
        SetTimer(w, TM_CAPTURE_TOOLS, 200, None);
    }
    update();
    paint();
}

fn capture_selection_kind(kind: i32, selected: i32) -> i32 {
    if selected != 5 {
        return kind;
    }
    match kind {
        6 => 14,
        3 => 15,
        _ => 13,
    }
}

pub(crate) fn capture_toolbar_active() -> bool {
    CAPTURE_TOOLS_OPEN.load(Ordering::Relaxed)
}

pub(crate) fn can_redirect_native_snip() -> bool {
    let st = s();
    st.on && notch() && st.foto.is_none() && !st.wnd.is_invalid() && CAPTURE_RECORDING.get().status == 0 && !crate::bloqueio::active()
}

pub(crate) fn recover_capture_toolbar() {
    if can_redirect_native_snip() && !capture_toolbar_active() {
        capture_toolbar(false, false);
    }
}

pub(crate) fn capture_toolbar(clip: bool, video: bool) -> bool {
    let st = s();
    if CAPTURE_RECORDING.get().status != 0 {
        return true;
    }
    if st.wnd.is_invalid() || !st.on || st.full || !notch() || *CAPTURE_PAUSE.get() != 0 {
        return false;
    }
    if CAPTURE_TOOLS_OPEN.swap(true, Ordering::Relaxed) {
        if video { capture_tool_click(5); } else { close_capture_toolbar(); }
        return true;
    }
    *CAPTURE_TOOLS.get() = CaptureTools { clip, kind: 4, selected: if video { 5 } else { 2 }, picker: false, mic: false, system_audio: false };
    st.open_on = false;
    st.peek_on = false;
    pause_capture_toolbar();
    crate::principal::screenshot(10, clip);
    true
}

fn pause_capture_toolbar() {
    unsafe {
        *CAPTURE_PAUSE.get() = GetTickCount64() + 6000;
        let _ = ShowWindow(s().wnd, SW_HIDE);
        vidro_segue();
        let _ = comum::windows::Win32::Graphics::Dwm::DwmFlush();
        SetTimer(s().wnd, TM_CAPTURE_TOOLS, 200, None);
    }
}

pub(crate) fn capture_overlay_changed(ready: bool) {
    if !capture_toolbar_active() {
        if ready {
            crate::principal::screenshot(12, false);

        }
        return;
    }
    CAPTURE_TOOLS_OPEN.store(ready, Ordering::Relaxed);
    *CAPTURE_PAUSE.get() = 0;
    unsafe {
        let w = s().wnd;
        let _ = KillTimer(w, TM_CAPTURE_TOOLS);
        update();
        if s().mode != Mode::Hidden {
            let _ = SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        if ready {
            if CAPTURE_TOOLS.get().selected == 5 {
                crate::principal::capture_request(13, 0);
            }
            SetTimer(w, TM_CAPTURE_TOOLS, 120, None);
        }
    }
}

pub(crate) fn close_capture_toolbar() {
    if capture_toolbar_active() {
        crate::principal::screenshot(12, false);
        capture_overlay_changed(false);
    }
}

fn capture_tool_click(action: i32) {
    let tools = CAPTURE_TOOLS.get();
    match action {
        0 => close_capture_toolbar(),
        1 => { tools.picker = !tools.picker; update(); paint(); }
        2 | 3 | 4 | 5 | 6 | 7 | 8 | 19 | 20 => {
            if matches!(action, 3 | 4 | 6) {
                tools.kind = action;
            } else if action == 19 {
                tools.mic = !tools.mic;
            } else if action == 20 {
                tools.system_audio = !tools.system_audio;
            } else {
                tools.selected = action;
            }
            tools.picker = false;
            let mode = if matches!(tools.selected, 7 | 8) { tools.selected }
                else { capture_selection_kind(tools.kind, tools.selected) };
            let flags = (tools.clip as isize) | ((tools.mic as isize) << 1) | ((tools.system_audio as isize) << 2);
            crate::principal::capture_request(mode, flags);
            update();
            paint();
        }
        16..=18 => crate::principal::screenshot(action, false),
        _ => {}
    }
}

fn want() -> Mode {
    let st = s();
    if st.overview || crate::isla_bridge::should_yield_notch() {
        return Mode::Hidden;
    }
    if *CAPTURE_PAUSE.get() != 0 {
        return st.mode;
    }
    if (CAPTURE_RECORDING.get().status != 0 || capture_toolbar_active())
        && st.on && !st.full && notch() && t3_active_prompt().is_none()
    {
        return Mode::CaptureTools;
    }
    if ia().fase != IaFase::Nada && !st.full && !(ia().no_painel && st.open_on && st.on) {
        return Mode::Ia; // a IA aparece mesmo com a ilha desligada (só enquanto conversa)
    }
    if !st.on && st.temp && !st.full {
        return if st.open_on { Mode::Open } else { Mode::Hidden };
    }
    if !st.on || st.full {
        Mode::Hidden
    } else if !st.open_on && t3_active_prompt().is_some() {
        Mode::T3Prompt
    } else if st.flow.live.state != flow::LiveState::Idle && !st.open_on {
        Mode::FlowLive
    } else if st.peek_on {
        Mode::Peek
    } else if st.hud_on && !(notch() && st.open_on && matches!(st.hud, Hud::Vol | Hud::Bri)) {
        Mode::Hud
    } else if st.open_on {
        Mode::Open
    } else if shows_media() {
        Mode::Media
    } else if st.t_run {
        Mode::Timer
    } else if claude_ativo() {
        Mode::Claude
    } else if st.style == Style::Aviso && st.priv_ == 0 && !ia().mascote && !topo_revela() && !t3_active() {
        Mode::Hidden
    } else {
        Mode::Idle
    }
}
#[derive(Clone, Copy)]
struct Size {
    w: f32,
    h: f32,
    rt: f32,
    rb: f32,
}
fn sz(w: f32, h: f32, rt: f32, rb: f32) -> Size {
    Size { w, h, rt, rb }
}
/// larguras com atividade (issue #8: "alarga demais"): no PC não há entalhe escondendo o meio, então a ilha cresce só uns pontos
fn ia_corpo() -> f32 {
    let a = ia();
    IA_ROW + if a.fase == IaFase::Resposta && a.resp_h > 0.0 { a.resp_h + 12.0 } else { 0.0 }
}
fn size_of(m: Mode) -> Size {
    let st = s();
    let pv = if st.priv_ != 0 { 16.0 } else { 0.0 };
    let t3w = if t3_active() { 36.0 } else { 0.0 };
    let pv = pv + if m == Mode::Idle && notch() && crate::cafeina::ligada() { 20.0 } else { 0.0 };
    if m == Mode::Hud && st.hud == Hud::Peripheral {
        return if notch() { sz(304.0, st.bar_pt + 58.0, 10.0, 20.0) } else { sz(304.0, 60.0, 22.0, 22.0) };
    }
    if m == Mode::Open && ia().grande {
        if notch() {
            let body = expanded_layout().viewport_h;
            let (base, camera) = boring_larg();
            let width = base + if st.tab == TAB_HOME && ilha_mirror::active() { camera } else { 0.0 };
            return sz(width, boring_header_h() + body + 12.0, 19.0, 24.0);
        }
        let (pw, ph) = (panel_w(), expanded_layout().viewport_h * panel_z() * panel_h_scale() + 6.0);
        let panel = if !notch() {
            let r = if liquid::golden() { 30.0 } else if liquid::leopard() { 12.0 } else { 24.0 };
            sz(pw, 28.0 + ph, r, r)
        } else if liquid::leopard() {
            sz(pw, st.bar_pt + ph, 0.0, 10.0)
        } else {
            sz(pw + 38.0, st.bar_pt + ph, 19.0, 24.0)
        };
        return panel;
    }
    if m == Mode::CaptureTools {
        let tools = CAPTURE_TOOLS.get();
        let extra = (if tools.picker { 84.0 } else { 0.0 })
            + (if tools.selected == 5 && CAPTURE_RECORDING.get().status == 0 { 30.0 } else { 0.0 });
        return sz(352.0, st.bar_pt + 42.0 + extra, 10.0, 20.0);
    }
    if m == Mode::T3Prompt {
        let body_h = t3_active_prompt().map(|p| t3_prompt_body_h(&p)).unwrap_or(110.0);
        return if !notch() {
            sz(410.0, 30.0 + body_h, 22.0, 22.0)
        } else {
            sz(434.0, st.bar_pt + body_h, 19.0, 24.0)
        };
    }
    if m == Mode::FlowLive {
        let extra_w = if notch() && !liquid::leopard() { 24.0 } else { 0.0 };
        let (width, body_h) = flow_live_size(&st.flow.live.preview, extra_w);
        return if !notch() {
            sz(width, body_h, 24.0, 24.0)
        } else if liquid::leopard() {
            sz(width, st.bar_pt + body_h, 0.0, 10.0)
        } else {
            sz(width, st.bar_pt + body_h, 12.0, 22.0)
        };
    }
    if m == Mode::Open && ia().medio {
        let h = MEDIO_H + if st.tab == TAB_HOME { letra_h() } else { 0.0 };
        return if !notch() {
            let r = if liquid::golden() { 30.0 } else if liquid::leopard() { 12.0 } else { 26.0 };
            sz(MEDIO_W, h, r, r)
        } else if liquid::leopard() {
            sz(MEDIO_W, h, 0.0, 10.0)
        } else {
            sz(MEDIO_W + 38.0, h, 19.0, 26.0)
        };
    }
    if m == Mode::Ia {
        return if !notch() {
            sz(IA_W, ia_corpo(), 20.0, 20.0)
        } else if liquid::leopard() {
            sz(IA_W, st.bar_pt + ia_corpo(), 0.0, 10.0)
        } else {
            sz(IA_W + 24.0, st.bar_pt + ia_corpo(), 12.0, 20.0)
        };
    }
    if notch() {
        let h = st.bar_pt;
        if m == Mode::Idle {
            let left_wing = if t3_active() { 162.0 } else { idle_slot_width(true) };
            let wings = left_wing + idle_slot_width(false);
            return sz(NOTCH_W + wings + pv + t3w, h, 6.0, 14.0);
        }
        if m == Mode::Media {
            return sz(NOTCH_W + 2.0 * (h - 12.0).max(0.0) + 20.0 + pv + t3w, h, 6.0, 14.0);
        }
        if m == Mode::Hud && matches!(st.hud, Hud::Vol | Hud::Bri) {
            return sz(410.0, h, 6.0, 14.0);
        }
        if liquid::leopard() {
            // o HUD do 10.5 pendurado reto da barra, cantos de painel 6/10
            return match m {
                Mode::Idle => sz(NOTCH_W + pv + t3w, h, 0.0, 6.0),
                Mode::Media | Mode::Timer | Mode::Claude => sz(NOTCH_W + 2.0 * WING_ACT + pv + t3w, h, 0.0, 6.0),
                Mode::Hud => sz(NOTCH_W + 2.0 * WING_HUD, h, 0.0, 6.0),
                Mode::Peek => sz(320.0, h + 50.0, 0.0, 10.0),
                Mode::Open => sz(OPEN_W, h + BODY_H + letra_h(), 0.0, 10.0),
                Mode::Hidden | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools => sz(NOTCH_W * 0.7, h * 0.5, 0.0, 4.0),
            };
        }
        return match m {
            Mode::Idle => sz(NOTCH_W + pv + t3w, h, 6.0, 9.0),
            Mode::Media | Mode::Timer | Mode::Claude => sz(NOTCH_W + 2.0 * WING_ACT + pv + t3w, h, 6.0, 9.0),
            Mode::Hud => sz(NOTCH_W + 2.0 * WING_HUD, h, 6.0, 9.0),
            Mode::Peek => sz(320.0 + 24.0, h + 50.0, 12.0, 20.0),
            Mode::Open => sz(OPEN_W + 38.0, h + BODY_H + letra_h(), 19.0, if visual_ilha() == 0 { 16.0 } else { 24.0 }), // com as orelhas
            Mode::Hidden | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools => sz(NOTCH_W * 0.7, h * 0.5, 4.0, 6.0),
        };
    }
    match m {
        Mode::Idle => sz(112.0 + pv + t3w, PILL_H, 11.0, 11.0),
        Mode::Media | Mode::Timer | Mode::Claude => sz(150.0 + pv + t3w, PILL_H, 11.0, 11.0),
        Mode::Hud => sz(176.0, PILL_H, 11.0, 11.0),
        Mode::Peek => sz(320.0, 54.0, 20.0, 20.0),
        Mode::Open => {
            let r = if visual_ilha() == 0 {
                16.0
            } else if liquid::golden() {
                30.0
            } else if liquid::leopard() {
                12.0
            } else {
                24.0
            };
            sz(OPEN_W, 28.0 + BODY_H + letra_h(), r, r)
        }
        Mode::Hidden | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools => sz(90.0, 14.0, 7.0, 7.0),
    }
}
/// o TM_STATS está armado (GitLab #27: armar uma vez só)
static STATS_ARMADO: AtomicBool = AtomicBool::new(false);
/// o período armado do TM_IA (0 = desligado)
static RITMO_IA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn expanded_music_frames() -> bool {
    let st = s();
    st.shown && st.mode == Mode::Open && st.tab == TAB_HOME && notch() && st.m.has
        && !anim::reduce_motion() && !crate::leve::tela_apagada()
        && (st.m.playing || (!st.hub_music && px_fundo_animado() && !crate::leve::economia()))
}

fn media_bar_interval() -> u32 {
    if crate::leve::economia() || crate::leve::ativo() { 100 } else { 33 }
}

fn media_timer_interval() -> u32 {
    let st = s();
    let home = st.mode == Mode::Open && st.tab == TAB_HOME;
    let assistant = st.mode == Mode::Open && ia().grande && st.tab == TAB_IA && ia().sub == SUB_INICIO;
    if !st.shown || !st.m.has || !(st.mode == Mode::Media || home || assistant) || crate::leve::tela_apagada() || expanded_music_frames() {
        return 0;
    }
    if anim::reduce_motion() {
        // Keep elapsed time and synchronized lyric changes visible with motion reduced.
        return if st.m.playing && (home || assistant) { 250 } else { 0 };
    }
    if st.m.playing || st.bars.iter().any(|b| (b - 0.18).abs() > 0.01) { media_bar_interval() } else { 0 }
}

fn set_media_timer(interval_ms: u32) {
    let st = s();
    if st.eq_timer_ms == interval_ms {
        return;
    }
    unsafe {
        if interval_ms == 0 {
            let _ = KillTimer(st.wnd, TM_EQ);
        } else if SetTimer(st.wnd, TM_EQ, interval_ms, None) == 0 {
            return;
        }
    }
    st.eq_timer_ms = interval_ms;
}

fn update_timers() {
    claude_timers();
    let st = s();
    if st.foto.is_some() {
        return;
    }
    if anim::reduce_motion() {
        st.bars = [0.18; 4];
    }
    set_media_timer(media_timer_interval());
    if expanded_music_frames() {
        start_frames();
    }
    unsafe {
        if st.t_run && !st.t_paused {
            SetTimer(st.wnd, TM_TICK, 250, None); // corre mesmo escondido: precisa avisar ao acabar
        } else {
            let _ = KillTimer(st.wnd, TM_TICK);
        }
        // GitLab #27: o update_timers roda a cada quadro do TM_IA/TM_EQ (66/33 ms); re-armar o TM_STATS a cada chamada
        // adiava o relógio para sempre (CPU 0%, memória e rede paradas). Arma só quando liga; e, se o WM_TIMER atrasar
        // (a fila cheia de quadros), a amostra vence aqui mesmo depois de 1 s
        if st.shown && st.mode == Mode::Open && st.tab == TAB_STATS {
            if (st.st.cpu.is_empty() && st.last_kern == 0) || anim::now() - st.stats_at >= 1000.0 {
                sample_stats();
            }
            if !STATS_ARMADO.swap(true, Ordering::Relaxed) {
                SetTimer(st.wnd, TM_STATS, 1000, None);
            }
        } else if STATS_ARMADO.swap(false, Ordering::Relaxed) {
            let _ = KillTimer(st.wnd, TM_STATS);
        }
        // a IA: barrinhas e pontinhos a 30 q/s só enquanto ouve, pensa ou fala
        let a = ia();
        let mut tick = st.shown && st.mode == Mode::Ia && (matches!(a.fase, IaFase::Ouvindo | IaFase::Pensando) || (a.fase == IaFase::Resposta && (!a.fim_marcado || a.mascote)));
        tick = tick || (st.shown && st.mode == Mode::FlowLive && st.flow.live.state != flow::LiveState::Idle);
        // a prévia das expressões, o cursor piscando e a conversa no painel
        tick = tick || (st.shown && st.mode == Mode::Open && st.tab == TAB_IA && a.mascote && a.sub == SUB_PERSONALIZAR);
        tick = tick || (st.shown && st.mode == Mode::Open && (a.digitando || (a.no_painel && a.fase != IaFase::Nada)));
        // o painel: a memória viva, o anel do timer correndo, a resposta letra a letra e o Início (o mascote respira)
        // o painel: o fundo de manchas anda em todas as páginas (ilha_fundo_animado); sem ele, só a memória viva, o anel do
        // timer correndo, a resposta letra a letra e o Início (o mascote e o tempo animados)
        tick = tick || (st.shown && st.mode == Mode::Open && a.grande && ((st.tab == TAB_IA && matches!(a.sub, SUB_MEMORIA | SUB_INICIO | 0)) || (st.tab == TAB_TIMER && st.t_run && !st.t_paused)));
        tick = tick || (st.shown && st.mode == Mode::Open && a.medio && st.tab == TAB_TIMER && st.t_run && !st.t_paused);
        // só o fundo de manchas anda (~0,1 rad/s): 15 quadros por segundo bastam, metade do trabalho de repintar o painel
        let so_fundo = !notch() && !tick && st.shown && st.mode == Mode::Open && a.grande && px_fundo_animado();
        crate::espectro::liga(st.shown && st.mode == Mode::Open && a.grande && (st.tab == TAB_HOME || (st.tab == TAB_IA && a.sub == SUB_INICIO)) && st.m.has && st.m.playing);
        // Rearm only when the interval changes so other updates cannot defer the next tick.
        if (tick || so_fundo) && !crate::leve::tela_apagada() {
            let ms = if so_fundo { if crate::leve::economia() { 132 } else { 66 } } else if crate::leve::economia() { 66 } else { 33 };
            if RITMO_IA.swap(ms, Ordering::Relaxed) != ms {
                SetTimer(st.wnd, TM_IA, ms, None);
            }
        } else {
            RITMO_IA.store(0, Ordering::Relaxed);
            let _ = KillTimer(st.wnd, TM_IA);
        }
        let t3_anim = st.shown
            && !anim::reduce_motion()
            && !crate::leve::tela_apagada()
            && t3_active()
            && (matches!(st.mode, Mode::Idle | Mode::Media | Mode::Timer)
                || (st.mode == Mode::Open
                    && (st.tab == TAB_T3 || (a.grande && st.tab == TAB_IA && a.sub == SUB_INICIO))));
        // Frequent updates must not reset an outstanding animation deadline.
        static T3_INTERVAL: AtomicI32 = AtomicI32::new(0);
        let interval = if !t3_anim { 0 } else if crate::leve::economia() { 100 } else { 50 };
        if T3_INTERVAL.swap(interval, Ordering::Relaxed) != interval {
            if interval == 0 { let _ = KillTimer(st.wnd, TM_T3); }
            else if SetTimer(st.wnd, TM_T3, interval as u32, None) == 0 { T3_INTERVAL.store(0, Ordering::Relaxed); }
        }
    }
    claude_timers();
}
fn place() {
    let st = s();
    if st.foto.is_some() {
        return;
    }
    unsafe {
        // o principal ou, com ilha_monitor=todos, o do ponteiro (mon_ilha)
        let mon = mon_ilha();
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let mb = menubar::hwnd();
        // a escala daquele monitor (outro monitor pode ter outra); se o Windows não disser, a da barra de menus
        let (mut dx, mut dy) = (0u32, 0u32);
        let k0 = if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            dx as f32 / 96.0
        } else if mb.0.is_null() {
            1.0
        } else {
            GetDpiForWindow(mb) as f32 / 96.0
        };
        // ilha_escala: o pt da ilha vale k0 * escala pixels; a altura da barra (bar_pt) fica na mesma unidade, então o notch
        // continua exatamente da altura da barra de menus
        let k = k0 * escala_ilha();
        st.bar_pt = (menubar::height_on(mon) as f32 / k).max(18.0);
        TELA_W.store(((mi.rcMonitor.right - mi.rcMonitor.left) as f32 / k) as i32, Ordering::Relaxed);
        let (w, h) = ((wmax() * k).round() as i32, (hmax() * k).round() as i32);
        let x = mi.rcMonitor.left + (mi.rcMonitor.right - mi.rcMonitor.left - w) / 2;
        // Discord (Grizzly, 04/12/2026): a ilha ficava atrás da barra do monitor dele; ilha_desvio_y desce a ilha (em pt;
        // 0 = grudada no topo, como sempre foi)
        let y = mi.rcMonitor.top + (DESVIO_Y.load(Ordering::Relaxed) as f32 * k0).round() as i32;
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | if st.shown { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOREDRAW });
    }
}
/// ilha_desvio_y em pt (0-200), lido no reload(): o place() roda a cada vez que ela aparece, sem reler o ajuste
static DESVIO_Y: AtomicI32 = AtomicI32::new(0);
/// Discord (Hades, 04/12/2026): no estilo "Só quando houver algo" com a barra de menus oculta, a ilha some de vez e não
/// dá para usar a Estante, o timer etc. Com ilha_no_topo=1 (desligado por padrão), ela aparece parada junto com a barra
/// quando o ponteiro encosta no topo e some quando a barra some
static NO_TOPO: AtomicBool = AtomicBool::new(false);
/// a barra de menus oculta está à mostra agora (avisado pelo menubar::revela)
static BARRA_REVELADA: AtomicBool = AtomicBool::new(false);
fn topo_revela() -> bool {
    NO_TOPO.load(Ordering::Relaxed) && BARRA_REVELADA.load(Ordering::Relaxed)
}
/// a barra de menus oculta (barra_ocultar=1) apareceu ou sumiu; só muda algo com ilha_no_topo ligado
pub fn barra_revelada(on: bool) {
    if BARRA_REVELADA.swap(on, Ordering::Relaxed) == on || !NO_TOPO.load(Ordering::Relaxed) {
        return;
    }
    let st = s();
    if st.wnd.0.is_null() || st.foto.is_some() || !st.on {
        return;
    }
    update();
}
fn point_in_top_span(px: i32, py: i32, left: i32, right: i32, top: i32, bottom: i32, margin: i32) -> bool {
    px >= left - margin && px <= right + margin && py >= top - 2 && py <= bottom
}
/// true quando o ponteiro está na faixa superior ocupada pela Ilha visível (evita revelar a barra de menus antes da Ilha)
pub fn ponto_no_topo(p: POINT) -> bool {
    let st = s();
    if !st.on || !st.shown || st.wnd.0.is_null() || st.foto.is_some() || st.mode == Mode::Hidden {
        return false;
    }
    if matches!(st.mode, Mode::Open | Mode::Peek | Mode::Ia) {
        return true;
    }
    unsafe {
        let mut wr = RECT::default();
        if GetWindowRect(st.wnd, &mut wr).is_err() {
            return false;
        }
        let k = sc();
        let b = box_of(st.mode);
        let left = wr.left + (b.left * k).floor() as i32;
        let right = wr.left + (b.right * k).ceil() as i32;
        let bottom = wr.top + (b.bottom * k).ceil() as i32;
        let margin = (8.0 * k).round() as i32;
        point_in_top_span(p.x, p.y, left, right, wr.top, bottom, margin)
    }
}

#[cfg(test)]
mod top_hitbox_tests {
    use super::point_in_top_span;

    #[test]
    fn inside_island_top_span_suppresses_menubar_reveal() {
        assert!(point_in_top_span(960, 0, 860, 1060, 0, 32, 8));
        assert!(point_in_top_span(852, 1, 860, 1060, 0, 32, 8));
        assert!(point_in_top_span(1068, 0, 860, 1060, 0, 32, 8));
    }

    #[test]
    fn outside_island_top_span_allows_menubar_reveal() {
        assert!(!point_in_top_span(400, 0, 860, 1060, 0, 32, 8));
        assert!(!point_in_top_span(1500, 0, 860, 1060, 0, 32, 8));
        assert!(!point_in_top_span(960, 40, 860, 1060, 0, 32, 8));
    }
}
fn start_frames() {
    let st = s();
    if st.running || st.foto.is_some() {
        return;
    }
    st.running = true;
    st.frame_at = anim::now();
    ui::frame_clock(st.wnd, WM_IL_FRAME, true);
}
/// aberta: liga o relógio que espera o clique fora (uma vez só; o SetTimer repetido adiaria o disparo)
fn fora_vigia() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static LIGADO: AtomicBool = AtomicBool::new(false);
    let st = s();
    if st.foto.is_some() {
        return;
    }
    if st.open_on != LIGADO.swap(st.open_on, Ordering::Relaxed) {
        unsafe {
            if st.open_on {
                // o bit "apertado desde a última vez" do clique que abriu não conta
                for k in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON] {
                    let _ = GetAsyncKeyState(k.0 as i32);
                }
                SetTimer(st.wnd, TM_FORA, 50, None);
            } else {
                let _ = KillTimer(st.wnd, TM_FORA);
            }
        }
    }
}
fn update() {
    let st = s();
    if st.wnd.0.is_null() && st.foto.is_none() {
        return;
    }
    if st.foto.is_none() && crate::mydockfinder::launchpad_on(mon_ilha()).is_some() {
        st.full = true;
        hide_now();
        return;
    }
    fora_vigia();
    let mut m = want();
    // ia aparecer do nada: confere antes se não há algo em tela cheia
    if m != Mode::Hidden && !st.shown && st.foto.is_none() {
        if let Some(j) = janela_cheia() {
            st.full = true;
            log!("ilha: tela cheia, continua escondida ({})", shell::class_name(j));
            m = Mode::Hidden;
        }
    }
    let now = anim::now();
    if m != st.mode {
        let big = matches!(m, Mode::Open | Mode::Peek | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools);
        let was_big = matches!(st.mode, Mode::Open | Mode::Peek | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools);
        st.spring_kind = if big {
            1
        } else if was_big {
            2
        } else {
            0
        };
        if now - st.mode_at >= 90.0 {
            st.prev = st.mode;
        }
        st.mode = m;
        if m != Mode::T3Prompt && st.t3_reply_focus { t3_reply_focus_set(false); }
        if m != Mode::Open && ilha_mirror::active() { stop_boring_mirror(); }
        if m == Mode::Open {
            st.music_compact_on = false;
            BORING_BATTERY_DETAILS.store(false, Ordering::Relaxed);
            BORING_DAY.store(0, Ordering::Relaxed);
            BORING_AGENDA_SCROLL.store(0, Ordering::Relaxed);
        }
        unsafe {
            let _ = KillTimer(st.wnd, TM_BORING_STATUS);
            if notch() && matches!(m, Mode::Open | Mode::Idle) && st.foto.is_none() {
                if m == Mode::Open {
                    central::refresh_bluetooth_batteries();
                }
                SetTimer(st.wnd, TM_BORING_STATUS, if m == Mode::Open { 2000 } else { 15000 }, None);
            }
        }
        if m != Mode::Open {
            st.expanded_content_override_h = 0.0;
        }
        st.mode_at = now;
        st.hits.clear();
        if m != Mode::Open {
            st.hover_hit = HitId::None;
            st.press_hit = HitId::None;
        }
        log!("ilha: {:?} -> {:?}", st.prev, m);
        if st.foto.is_none() { menubar::notch_status_changed(); }
    }
    let z = size_of(m);
    let a = if m == Mode::Hidden { 0.0 } else { 1.0 };
    let retarget = z.w != st.w.t || z.h != st.h.t || z.rt != st.rt.t || z.rb != st.rb.t || a != st.a.t;
    (st.w.t, st.h.t, st.rt.t, st.rb.t, st.a.t) = (z.w, z.h, z.rt, z.rb, a);
    if m != Mode::Hidden && !st.shown {
        // vem do nada: nasce menor e transparente e cresce com a mola
        let z0 = size_of(Mode::Hidden);
        st.w = Spr { x: z0.w, v: 0.0, t: z.w };
        st.h = Spr { x: z0.h, v: 0.0, t: z.h };
        st.rt = Spr { x: z0.rt, v: 0.0, t: z.rt };
        st.rb = Spr { x: z0.rb, v: 0.0, t: z.rb };
        st.a = Spr { x: 0.0, v: 0.0, t: 1.0 };
        st.vid = Spr::default();
        st.prev = Mode::Hidden;
        place();
        st.shown = true;
        if st.foto.is_none() {
            paint();
            unsafe {
                let _ = ShowWindow(st.wnd, SW_SHOWNOACTIVATE);
            }
        }
    }
    if st.shown && st.foto.is_none() {
        unsafe {
            let _ = SetWindowPos(st.wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // acima da barra
        }
    }
    if retarget || now - st.mode_at < 1.0 {
        start_frames();
    }
    update_timers();
}
fn show_peek(p: Peek, ms: u32) {
    if !p.ola {
        let (icon, accent) = match p.glyph {
            0xE896 => ("download", "#0A84FF"),
            0xE916 => ("timer", "#FF9F0A"),
            _ => ("bell", "#0A84FF"),
        };
        crate::isla_bridge::push_peek(&p.title, &p.sub, icon, accent, (ms / 1000).max(5) as u64);
    }
    let st = s();
    st.peek = p;
    let again = st.peek_on && st.mode == Mode::Peek;
    st.peek_on = true;
    st.hud_on = false;
    unsafe {
        let _ = KillTimer(st.wnd, TM_HUD);
        SetTimer(st.wnd, TM_PEEK, ms, None);
    }
    if again {
        // outra espiada: só o conteúdo troca
        st.mode_at = anim::now() - 90.0;
        st.prev = Mode::Peek;
        start_frames();
    }
    update();
}
fn show_hud(k: Hud, ms: u32) {
    let st = s();
    st.hud = k;
    st.hud_on = true;
    unsafe { SetTimer(st.wnd, TM_HUD, ms, None) };
    if st.mode == Mode::Hud || (notch() && st.mode == Mode::Open && matches!(k, Hud::Vol | Hud::Bri)) {
        if !st.running { paint(); }
    } else {
        update();
    }
}
// ---- timer
fn timer_left() -> f64 {
    let st = s();
    if !st.t_run {
        0.0
    } else if st.t_paused {
        st.t_left
    } else {
        (st.t_end - anim::now()).max(0.0)
    }
}
pub(crate) fn focus_session(minutes: u64) {
    crate::central::pause_banners(minutes);
    let st = s();
    if st.on && !st.wnd.0.is_null() && !st.t_run && !st.t_paused {
        timer_start(minutes as f64);
    }
    aviso(&format!("{} · {minutes} min", tr("Foco")));
}
/// Pomodoro: 25 min de foco e 5 de pausa, 15 depois de cada quarto foco; as fases seguem sozinhas até Cancelar
const POMO_FOCO: f64 = 25.0;
/// 0 = sem Pomodoro; ímpar = foco, par = pausa (1 é o primeiro foco)
static POMODORO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn pomodoro_minutos(fase: u32) -> f64 {
    if fase % 2 == 1 {
        POMO_FOCO
    } else if fase % 8 == 0 {
        15.0
    } else {
        5.0
    }
}
fn pomodoro_nome(fase: u32) -> String {
    if fase % 2 == 1 {
        format!("{} {}/4", tr("Foco"), (fase / 2) % 4 + 1)
    } else {
        notch_text("Pausa", "Break", "Descanso")
    }
}
fn pomodoro_fase(fase: u32) {
    let min = pomodoro_minutos(fase);
    timer_start(min);
    POMODORO.store(fase, Ordering::Relaxed);
    POMO_AVISOS_SOLTOS.store(false, Ordering::Relaxed);
    pomodoro_silencio_ajusta();
    start_frames();
}
/// até quando (s, Unix) o foco do Pomodoro silencia os avisos; separado da pausa que o usuário liga na Central
static POMO_SILENCIO_ATE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// o usuário reativou os avisos nesta fase: pausar e retomar não os silencia de novo
static POMO_AVISOS_SOLTOS: AtomicBool = AtomicBool::new(false);
fn silencio_do_foco(fase: u32, suspenso: bool, agora: u64, falta_ms: f64) -> u64 {
    if fase % 2 == 1 && !suspenso { agora + (falta_ms / 1000.0).ceil() as u64 + 1 } else { 0 }
}
/// o silêncio acompanha a contagem: fase nova, pausa, retomada, ±1 min e fim
fn pomodoro_silencio_ajusta() {
    let ate = silencio_do_foco(POMODORO.load(Ordering::Relaxed), s().t_paused || POMO_AVISOS_SOLTOS.load(Ordering::Relaxed), crate::central::unix_seconds(), timer_left());
    POMO_SILENCIO_ATE.store(ate, Ordering::Relaxed);
    crate::central::foco_atualiza();
}
pub(crate) fn pomodoro_silencia() -> bool {
    crate::central::unix_seconds() < POMO_SILENCIO_ATE.load(Ordering::Relaxed)
}
/// o usuário reativou os avisos no meio do foco
pub(crate) fn pomodoro_solta_silencio() {
    POMO_AVISOS_SOLTOS.store(true, Ordering::Relaxed);
    POMO_SILENCIO_ATE.store(0, Ordering::Relaxed);
}
pub(crate) fn pomodoro_comeca() {
    if !pomodoro_disponivel() {
        return;
    }
    if s().t_run {
        aviso(&notch_text("Já há um timer em andamento", "A timer is already running", "Ya hay un temporizador en marcha"));
        return;
    }
    pomodoro_fase(1);
    aviso("Pomodoro · 25 min");
}
pub(crate) fn pomodoro_disponivel() -> bool {
    s().on && !s().wnd.0.is_null()
}
/// a sessão de manter acordado mudou (`acabou`: o tempo ou a bateria chegaram ao fim)
pub(crate) fn cafeina_mudou(acabou: bool) {
    let st = s();
    if acabou {
        aviso(&notch_text("O PC já pode dormir", "Your PC can sleep again", "El PC ya puede suspenderse"));
    }
    update();
    if st.shown && !st.running {
        paint();
    }
}
fn timer_start(minutes: f64) {
    let st = s();
    let pomodoro = POMODORO.swap(0, Ordering::Relaxed) != 0;
    st.t_total = minutes * 60000.0;
    crate::isla_bridge::push_timer(&tr("Timer"), &clock(st.t_total / 1000.0), 1.0, false);
    st.t_end = anim::now() + st.t_total;
    st.t_run = true;
    st.t_paused = false;
    if pomodoro {
        pomodoro_silencio_ajusta();
    }
    log!("ilha: timer de {minutes:.0} min");
    crate::isla_bridge::push_timer(&tr("Timer"), &clock(st.t_total / 1000.0), 1.0, false);
    update();
}
fn timer_stop() {
    let st = s();
    if POMODORO.swap(0, Ordering::Relaxed) != 0 {
        pomodoro_silencio_ajusta();
    }
    crate::isla_bridge::dismiss_timer();
    st.t_run = false;
    st.t_paused = false;
    crate::isla_bridge::dismiss_timer();
    update();
}
fn hms(t: i64) -> String {
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
fn clock(secs: f64) -> String {
    hms((secs - 0.001).ceil().max(0.0) as i64)
}
fn clock_floor(secs: f64) -> String {
    hms(secs.max(0.0) as i64)
}

// ================= a IA da Ilha (ajuste ilha_ia, desligado por padrão; pedido de 01/12/2026, "estilo Jarvis")
// Win+J, o microfone do cabeçalho, a bolinha da ilha ou a palavra de ativação (ilha_ia_palavra) abrem a escuta. A frase
// vai pelo serviço de IA da Siri (siri::pergunta_ilha), a resposta aparece na ilha e é lida em voz alta (voz::falar).
// A IA só pede ações de uma lista fechada (comandos @ no começo da resposta, `ia_executa`): abrir app ou site, pesquisar,
// música, volume e timer. A conversa (últimas 6 trocas) fica só na memória e some em 5 min.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum IaFase {
    #[default]
    Nada,
    Ouvindo,
    Pensando,
    Resposta,
}
const IA_W: f32 = 360.0;
const IA_ROW: f32 = 40.0;
#[derive(Default)]
struct Ia {
    on: bool,
    voz: bool,
    palavra: bool,
    nome: String,
    voz_nome: String,
    motor: String,
    pal_atual: String,
    fase: IaFase,
    ouvido: String,
    resp: String,
    feito: String,
    erro: bool,
    fim_marcado: bool,
    num: i32,
    fase_at: f64,
    resp_h: f32,
    bars: [f32; 5],
    bars_at: f64,
    hist: VecDeque<(String, String)>,
    hist_at: u64,
    musica: String,
    mic: Option<IAudioMeterInformation>,
    mic_at: f64,
    tf_resp: Option<IDWriteTextFormat>,
    /// a aba Assistente: a lista escolhida (Conversa, Tarefas, Lembretes, Hábitos, Memória, Início, Rotinas, Personalizar)
    /// e a rolagem de cada uma
    sub: usize,
    rol: [usize; 14],
    /// linhas à vista nas listas (no painel, mais; 0 = IA_LINHAS)
    linhas: usize,
    /// o humor extra da resposta (rindo de uma piada, carinho com um obrigado, bravo com xingamento)
    emocao: Option<Humor>,
    /// ilha_tamanho=medio/grande: a ilha aberta vira o painel do assistente
    grande: bool,
    panel_z: f32,
    /// ilha_tamanho=compacto: ilha compacta larga com visualizador integrado e menu de abas desfocado
    medio: bool,
    /// menu de seleção de abas aberto na ilha compacta com visualizador
    medio_menu: bool,
    /// a conversa começou no painel (escrevendo ou no microfone dele): fica nele, sem a barra da IA
    no_painel: bool,
    /// o campo de escrever do painel tem o teclado
    digitando: bool,
    escrito: String,
    escrito_at: f64,
    /// Personalizar: a expressão escolhida para ver no mascote grande
    prev_humor: usize,
    /// o visual do mascote: cor, olhos, acessório e personagem (índices de MASC_*)
    m_cor: usize,
    m_olhos: usize,
    m_acess: usize,
    m_tipo: usize,
    /// a escala do que está sendo desenhado no painel (os cliques vão junto)
    hitxf: Option<comum::windows::Foundation::Numerics::Matrix3x2>,
    /// o mascote (ajuste ilha_mascote): mora na ilha parada e no lugar da bolinha da IA
    mascote: bool,
    pisca_at: f64,
    /// o adereço do mascote na resposta (o que ela acabou de fazer) e a cena do repouso
    adereco: Adereco,
    cena: Cena,
    cena_at: f64,
}
#[derive(Default)]
struct IaFim {
    texto: String,
    bruto: String,
    erro: bool,
    acoes: Vec<(String, String)>,
}
static IA_ST: Global<Option<Ia>> = Global::new(None);
fn ia() -> &'static mut Ia {
    IA_ST.get().get_or_insert_with(|| Ia { voz: true, nome: "Hey Siri".into(), motor: "windows".into(), pisca_at: -1e9, cena_at: -1e9, sub: SUB_INICIO, ..Default::default() })
}
fn mic_peak() -> f32 {
    let a = ia();
    let now = anim::now();
    if a.mic.is_none() && now - a.mic_at > 3000.0 {
        a.mic_at = now;
        unsafe {
            if let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                if let Ok(dev) = en.GetDefaultAudioEndpoint(eCapture, eConsole) {
                    a.mic = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
                }
            }
        }
    }
    match &a.mic {
        Some(m) => match unsafe { m.GetPeakValue() } {
            Ok(p) => p,
            Err(_) => {
                a.mic = None;
                0.0
            }
        },
        None => 0.0,
    }
}
fn step_ia_bars() {
    let now = anim::now();
    let fase = ia().fase;
    let lvl = if fase == IaFase::Ouvindo {
        (mic_peak().sqrt() * 1.7).clamp(0.12, 1.0)
    } else if fase == IaFase::Resposta && crate::voz::falando() {
        let p = peak();
        if p > 0.002 { (0.35 + p.sqrt() * 0.9).clamp(0.0, 1.0) } else { 0.6 }
    } else {
        0.12
    };
    let a = ia();
    let dt = (now - a.bars_at).clamp(1.0, 100.0) as f32;
    a.bars_at = now;
    let t = (now / 1000.0) as f32;
    const FREQ: [f32; 5] = [8.1, 6.3, 9.7, 7.2, 5.9];
    const PH: [f32; 5] = [0.4, 2.1, 1.2, 3.3, 4.6];
    for i in 0..5 {
        let target = lvl * (0.35 + 0.65 * (t * FREQ[i] + PH[i]).sin().abs());
        a.bars[i] += (target - a.bars[i]) * (1.0 - (-dt / 60.0).exp());
    }
}
/// a escuta do nome (ilha_ia_palavra): só com a IA ligada e parada; muda só quando o pedido muda
fn ia_palavra_liga() {
    let a = ia();
    let quer = if a.on && a.palavra && a.fase == IaFase::Nada { a.nome.clone() } else { String::new() };
    if quer == a.pal_atual {
        return;
    }
    a.pal_atual = quer.clone();
    if quer.is_empty() {
        crate::voz::palavra_parar();
    } else {
        crate::voz::palavra(s().wnd, WM_IL_PALAVRA, &quer);
    }
}
fn ia_fecha() {
    let a = ia();
    if a.fase == IaFase::Nada {
        return;
    }
    a.num += 1;
    crate::voz::parar();
    crate::voz::calar();
    a.fase = IaFase::Nada;
    a.no_painel = false;
    px_liga_acabou(); // fechar a IA encerra a ligação
    CONTINUO.store(false, Ordering::SeqCst); // e a conversa contínua
    unsafe {
        let _ = KillTimer(s().wnd, TM_CONT);
    }
    unsafe {
        let _ = KillTimer(s().wnd, TM_IA);
        RITMO_IA.store(0, Ordering::Relaxed);
        let _ = KillTimer(s().wnd, TM_IAFIM);
    }
    log!("ilha: IA fechou");
    crate::isla_bridge::dismiss_ia();
    update();
    ia_palavra_liga();
}
fn ia_comeca() {
    let st = s();
    let a = ia();
    if !a.on {
        return;
    }
    if st.full {
        log!("ilha: IA chamada com tela cheia; ignorada");
        return;
    }
    if a.fase == IaFase::Ouvindo {
        ia_fecha(); // o atalho de novo enquanto ouve: desiste
        return;
    }
    // uma conversa nova (não a volta da contínua): vale o ajuste da conversa contínua
    if !REOUVIR.swap(false, Ordering::SeqCst) {
        CONTINUO.store(continuo_ligado() && !px().liga, Ordering::SeqCst);
    }
    a.num += 1;
    crate::voz::calar();
    crate::voz::palavra_parar(); // o nome não é ouvido enquanto conversa (nem na voz da própria resposta)
    a.pal_atual.clear();
    media_start(); // os comandos de música precisam da sessão de mídia, mesmo com a ilha desligada
    a.fase = IaFase::Ouvindo;
    a.fase_at = anim::now();
    a.ouvido.clear();
    a.resp.clear();
    a.feito.clear();
    a.erro = false;
    a.fim_marcado = false;
    a.resp_h = 0.0;
    a.emocao = None;
    unsafe {
        let _ = KillTimer(st.wnd, TM_IAFIM);
        if !a.no_painel {
            st.open_on = false;
            let _ = KillTimer(st.wnd, TM_HOVER);
        }
    }
    // interrompida falando por cima: a gravação já está acontecendo (voz::vigia_interrupcao), só a interface muda
    if SEM_OUVIR.swap(false, Ordering::SeqCst) {
        log!("ilha: IA ouvindo (interrompeu a fala)");
        update();
        start_frames();
        return;
    }
    // o som de "estou ouvindo" (02/12/2026: "falta o sonzinho de quando o Jarvis está escutando"): toca sempre que
    // começa a ouvir, também na conversa contínua e na ligação (antes ficava mudo nelas)
    shell::sound("Tink");
    crate::voz::ouvir(st.wnd, WM_IL_VOZ);
    crate::siri::claude_prepara(); // o Claude Code já abre enquanto a pessoa fala
    log!("ilha: IA ouvindo");
    crate::isla_bridge::push_ia(&tr("Ouvindo"), "");
    update();
    start_frames();
}
/// o campo de escrever do painel (pedido de 01/12/2026: "falta escrever ao invés de só falar"): a ilha não pega o
/// teclado (WS_EX_NOACTIVATE); clicando no campo, ela vira ativável e recebe o foco até Enter, Esc ou clicar fora
fn escrita_fim() {
    let a = ia();
    if !a.digitando {
        return;
    }
    a.digitando = false;
    vz_busca_solta(); // o campo da busca de vozes usava o editor
    let st = s();
    unsafe {
        let ex = GetWindowLongPtrW(st.wnd, GWL_EXSTYLE);
        SetWindowLongPtrW(st.wnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE.0 as isize);
        if !st.hover_in && st.open_on {
            SetTimer(st.wnd, TM_LEAVE, 400, None);
        }
    }
    update_timers();
}
fn escrita_comeca() {
    let a = ia();
    if a.digitando || !a.on {
        return;
    }
    a.digitando = true;
    a.escrito_at = anim::now();
    (px().cur, px().ancora) = (usize::MAX, None); // o cursor no fim
    let st = s();
    unsafe {
        let ex = GetWindowLongPtrW(st.wnd, GWL_EXSTYLE);
        SetWindowLongPtrW(st.wnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
        let _ = SetForegroundWindow(st.wnd);
        let _ = SetFocus(st.wnd);
    }
    update_timers();
}
/// a pergunta escrita: a resposta aparece no próprio painel (e é falada)
fn ia_escreve(q: String) {
    let a = ia();
    if q.is_empty() || !a.on {
        return;
    }
    crate::voz::parar();
    crate::voz::calar();
    crate::voz::palavra_parar();
    a.pal_atual.clear();
    media_start();
    a.feito.clear();
    a.resp.clear();
    a.erro = false;
    a.fim_marcado = false;
    a.resp_h = 0.0;
    a.emocao = None;
    unsafe {
        let _ = KillTimer(s().wnd, TM_IAFIM);
    }
    a.no_painel = true;
    log!("ilha: IA pergunta escrita ({} letras)", q.chars().count());
    ia_pergunta(q);
    update_timers();
}
fn ia_mede(t: &str) -> f32 {
    let a = ia();
    let Some(tf) = a.tf_resp.as_ref() else { return 0.0 };
    if t.is_empty() {
        return 0.0;
    }
    let mut h = 0.0;
    unsafe {
        if let Ok(lay) = ui::dw().CreateTextLayout(&w(t), tf, IA_W - 32.0, 1000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() {
                h = m.height;
            }
        }
    }
    let max = HMAX0 - 8.0 - if notch() { s().bar_pt } else { 0.0 } - IA_ROW - 12.0;
    h.ceil().clamp(14.0, max)
}
fn ia_resposta(texto: String, erro: bool, falar: bool) {
    if !erro {
        px_toca("ReceivedMessage"); // ilha_sons: a resposta chegou
    }
    let a = ia();
    a.fase = IaFase::Resposta;
    a.fase_at = anim::now();
    // as fontes (links) não aparecem na Ilha pequena nem são faladas (02/12/2026); no painel viram cartões
    let texto = fontes(&texto).0;
    a.resp_h = ia_mede(&texto);
    a.resp = texto.clone();
    a.erro = erro;
    crate::isla_bridge::push_ia(&ia().nome, &texto);
    let wnd = s().wnd;
    unsafe {
        let _ = KillTimer(wnd, TM_IAFIM);
    }
    if falar && !texto.is_empty() {
        a.fim_marcado = false;
        // já falada enquanto era escrita (fala em partes): não fala de novo
        if !crate::voz::fluxo_tomou() {
            crate::voz::falar(&texto, &a.motor, &a.voz_nome);
        }
        // falar por cima interrompe (o microfone fica atento enquanto ela fala)
        crate::voz::vigia_interrupcao(s().wnd, WM_IL_VOZ, WM_IL_INTERROMPE, &texto);
    } else {
        // sem voz: o tempo de ler
        a.fim_marcado = true;
        let ms = if erro { 7000 } else { (2500 + texto.chars().count() as u32 * 55).clamp(4000, 16000) };
        unsafe { SetTimer(wnd, TM_IAFIM, ms, None) };
    }
    update();
    start_frames();
}
/// o que a IA precisa saber (em inglês, como as instruções da Siri): quem ela é, como responder e os comandos permitidos
fn ia_sistema() -> String {
    let st = s();
    let a = ia();
    // "Hey Siri" -> Siri: como a IA se apresenta
    let mut quem = a.nome.as_str();
    for pre in ["Hey ", "hey ", "Ei ", "ei ", "Ok ", "OK ", "ok ", "Oi ", "oi "] {
        if let Some(r) = quem.strip_prefix(pre) {
            if !r.is_empty() {
                quem = r;
                break;
            }
        }
    }
    let mut t = format!(
        "You are {}, a voice assistant that lives in the Dynamic Island at the top of the screen of WacOS (a macOS-style desktop for Windows), \
         in the spirit of JARVIS from Iron Man: quick, warm, a little witty, always helpful. Your reply is read aloud: answer in the same language \
         the user spoke, in one to three short sentences, as plain text without Markdown, lists, emoji or links. You can act on this PC. When the \
         user asks for something you can do, write each command on its own line at the very beginning of your reply, exactly in this form, and \
         then the short spoken confirmation:\n\
         @open <app name>   (opens an installed app, e.g. @open Spotify)\n\
         @web <https URL>   (opens a website, e.g. @web https://www.youtube.com)\n\
         @search <words>    (searches Google)\n\
         @music play | pause | next | previous\n\
         @volume <0-100> | up | down | mute | unmute\n\
         @timer <minutes>\n\
         @music search <song or artist>   (opens the search for it in Spotify, or YouTube Music; it does not start playing by itself, so say you searched for it, not that it is playing)\n\
         To play a YouTube video, write @web with the exact watch URL only if your web search returned it; otherwise use @web https://www.youtube.com/results?search_query=<words> and say you searched for it.\n\
         @folder documents|downloads|desktop|pictures|music|videos|home   (opens it in Finder)\n\
         @system lock|sleep|screenshot|dark|light\n\
         @close <open app name>   |   @copy <text to put in the clipboard>\n\
         @end   (ends this voice conversation or call: use it when the user asks to stop, end or hang up the call or conversation, or says goodbye)\n{}\
         Use only these commands, never invent others, and never say you did something without its command. If you cannot do it, say so \
         briefly. The user's words come from speech recognition and may have small mistakes: understand the intent. \
         When the user only greets you (\"olá\", \"oi\", \"hey\", \"bom dia\"...), reply with just a short greeting using their \
         first name and ask how you can help (for example \"Olá, Alex! Em que posso ajudar?\"); do not mention the weather, \
         the time, music, the calendar or anything else from the context below unless they ask. Use that context only when it \
         answers the question.",
        quem,
        crate::assistente::COMANDOS
    );
    // o modo agente (02/12/2026): com ele, o Claude Code/Codex faz o resto com as próprias ferramentas
    let cli = matches!(shell::setting("siri_provedor", "0").as_str(), "11" | "12");
    if cli && shell::setting("ilha_ia_agente", "0") == "1" {
        t += " AGENT MODE IS ON: besides the @ commands above, you can do anything else the user asks on this PC yourself, with your own tools (run PowerShell or other commands, read and edit files, control apps and windows, for example close a Chrome tab or change a setting). Do it instead of saying you can't; keep the @ commands for the simple things they cover. Before anything destructive or hard to undo, ask first.";
    } else if crate::siri::agente_api_ativo() {
        // GitLab #2: Groq, OpenAI e os outros por chave com a ferramenta run_powershell (siri_agente_api.rs)
        t += " AGENT MODE IS ON: besides the @ commands above, you can do other things the user asks on this PC yourself with the run_powershell tool. Do it instead of saying you can't; keep the @ commands for the simple things they cover. Before anything destructive or hard to undo, ask first.";
    } else if shell::setting("ilha_ia_agente", "0") == "1" {
        // GitLab #5: o modo agente ligado com Groq/Gemini/... (só o Claude Code e o Codex têm ferramentas próprias); antes
        // o texto mandava ligar um modo que já estava ligado
        t += " The agent mode is turned on, but it only works when the AI is Claude Code or Codex, and you are not one of them. If the user asks for something these commands can't do (editing files, closing a browser tab, changing a setting...), say briefly that you can't, and that for that the AI in Apple Intelligence & Siri settings must be Claude Code or Codex, or, with Groq, OpenAI and other services that use an API key (not Gemini), the option \"Agent mode with API services\" in the Island settings must be on.";
    } else {
        t += " If the user asks for something these commands can't do (editing files, closing a browser tab, changing a setting...), say briefly that it needs the agent mode, which can be turned on in the Island settings (with Claude Code or Codex as the AI).";
    }
    if st.m.has && !st.m.title.is_empty() {
        let por = if st.m.artist.is_empty() { String::new() } else { format!(" by {}", st.m.artist) };
        t += &format!(" Music on the PC now: \"{}\"{por} ({}).", st.m.title, if st.m.playing { "playing" } else { "paused" });
    }
    if st.t_run {
        t += &format!(" A timer is running in the island with {} minutes left.", (timer_left() / 60000.0) as i64);
    }
    t += &crate::assistente::contexto();
    // os apps abertos (para "fecha o Chrome") e, só quando a pergunta fala disso, a área de transferência e o estado do PC
    let abertos: Vec<String> = apps::list().iter().filter(|ap| !ap.wins.is_empty() && !ap.finder).map(|ap| ap.name.clone()).collect();
    if !abertos.is_empty() {
        t += &format!("\nApps open now: {}.", abertos.join(", "));
    }
    let q = simples(&a.ouvido);
    let fala = |l: &[&str]| l.iter().any(|w| q.contains(w));
    if fala(&["copi", "clipboard", "transfer", "colei", "colar"]) && !st.clips.is_empty() {
        t += "\nWhat the user copied recently (newest first):";
        for c in st.clips.iter().take(3) {
            let mut c = c.clone();
            if c.starts_with(CLIP_ARQS) {
                c = format!("(files) {}", &c[CLIP_ARQS.len_utf8()..]);
            }
            if c.chars().count() > 300 {
                c = format!("{}...", c.chars().take(300).collect::<String>());
            }
            t += &format!("\n- {c}");
        }
    }
    if fala(&["pc", "computador", "memoria ram", "ram", "bateria", "disco", "cpu", "processador", "armazenamento", "espaco", "battery", "computer", "disk"]) {
        t += &format!("\n{}", crate::assistente::estado_do_pc());
    }
    t
}
/// minúsculas, sem acento, só letras, números e espaço (comparar nomes de app)
fn simples(t: &str) -> String {
    const DE: &str = "áàâãäéèêëíìîïóòôõöúùûüçñ";
    const PARA: &str = "aaaaaeeeeiiiiooooouuuucn";
    let mut o = String::new();
    for c in t.chars().flat_map(|c| c.to_lowercase()) {
        let c = match DE.chars().position(|x| x == c) {
            Some(i) => PARA.chars().nth(i).unwrap_or(c),
            None => c,
        };
        if c.is_alphanumeric() {
            o.push(c);
        } else if !o.is_empty() && !o.ends_with(' ') {
            o.push(' ');
        }
    }
    o.trim_end().to_string()
}
/// o app instalado de nome mais parecido (a pasta Aplicativos do Windows: Menu Iniciar e Loja). Roda na thread da pergunta
fn acha_app(pedido: &str) -> Option<(String, String)> {
    let q = simples(pedido);
    if q.chars().count() < 2 {
        return None;
    }
    let mut best = 0;
    let mut achado: Option<(String, String)> = None;
    unsafe {
        let pasta: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None).ok()?;
        let en: IEnumShellItems = pasta.BindToHandler(None, &BHID_EnumItems).ok()?;
        loop {
            let mut it = [None];
            let mut n = 0u32;
            if en.Next(&mut it, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(it) = it[0].take() else { break };
            let (Ok(dn), Ok(pn)) = (it.GetDisplayName(SIGDN_NORMALDISPLAY), it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) else { continue };
            let nome = dn.to_string().unwrap_or_default();
            let alvo = pn.to_string().unwrap_or_default();
            CoTaskMemFree(Some(dn.0 as *const _));
            CoTaskMemFree(Some(pn.0 as *const _));
            let n = simples(&nome);
            let mut sc = if n == q {
                4
            } else if n.starts_with(&format!("{q} ")) {
                3
            } else if format!(" {n} ").contains(&format!(" {q} ")) {
                2
            } else if n.contains(&q) {
                1
            } else {
                0
            };
            if n.contains("uninstall") || n.contains("desinstal") {
                sc = 0;
            }
            let menor = achado.as_ref().map(|(_, a)| nome.chars().count() < a.chars().count()).unwrap_or(true);
            if sc > best || (sc > 0 && sc == best && menor) {
                best = sc;
                achado = Some((alvo, nome));
            }
        }
    }
    achado
}
/// separa os comandos @ do texto falado; "open" já vem com o app achado (alvo \n nome) ou "open?" com o pedido
fn ia_separa(f: &mut IaFim) {
    let mut fala = String::new();
    for linha in f.texto.lines() {
        let l = linha.trim();
        if l.len() > 1 && l.starts_with('@') {
            let (cmd, arg) = match l[1..].split_once(|c: char| c == ' ' || c == '\t') {
                Some((c, a)) => (c.to_lowercase(), a.trim().to_string()),
                None => (l[1..].to_lowercase(), String::new()),
            };
            if cmd == "open" {
                match acha_app(&arg) {
                    Some((alvo, nome)) => f.acoes.push(("open".into(), format!("{alvo}\n{nome}"))),
                    None => f.acoes.push(("open?".into(), arg)),
                }
            } else if f.acoes.len() < 10 {
                f.acoes.push((cmd, arg));
            }
            continue;
        }
        if !l.is_empty() {
            if !fala.is_empty() {
                fala.push(' ');
            }
            fala += l;
        }
    }
    f.texto = fala;
}
/// GitLab #4 (B) e #5 (04/12/2026): @remember, @forget e @routine mudam a memória que vai em toda pergunta seguinte;
/// só valem quando as palavras da própria pessoa pediram isso. Sem isso o modelo guardava a própria resposta, e um
/// texto lido na web podia gravar uma "rotina" permanente. O resto dos comandos (abrir, música...) segue igual.
fn pedido_de_memoria(cmd: &str, q: &str) -> bool {
    let q = format!(" {} ", simples(q));
    let tem = |l: &[&str]| l.iter().any(|w| q.contains(w));
    match cmd {
        "remember" => tem(&[
            "lembr", "remember", "memor", "anot", "guard", "salv", " save", " note", "nao esquec", "don t forget", "dont forget", "keep in mind", "hatirla", "hatırla", "aklinda", "aklında", "kaydet",
            "not al", "unutma", "recuerd", "record", "apunt", "souvien", "retien", "merk", "ricord", "запомн", "記住", "覚え",
        ]),
        "forget" => tem(&["esquec", "forget", "apag", "delet", "remov", "tira", "unut", "sil", "olvid", "borr", "oubli", "efface", "vergiss", "losch", "dimentic", "забуд", "удал"]),
        "routine" => tem(&["rotin", "routine", "when i say", "whenever i say", "quando eu disser", "quando eu falar", "rutin", "dedigimde", "dediğimde", "cuando diga", "quand je dis", "wenn ich sage", "quando dico"]),
        _ => true,
    }
}
fn ia_so_memoria_pedida(f: &mut IaFim, q: &str) {
    let antes = f.acoes.len();
    f.acoes.retain(|(c, _)| pedido_de_memoria(c, q));
    if f.acoes.len() != antes {
        log!("ilha: IA tentou mudar a memória sem a pessoa pedir ({} comando(s) ignorados)", antes - f.acoes.len());
    }
}
fn url_codifica(t: &str) -> String {
    let mut o = String::new();
    for b in t.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else if b == b' ' {
            o.push('+');
        } else {
            o += &format!("%{b:02X}");
        }
    }
    o
}
fn ia_musica(c: &str) {
    let playing = s().m.playing;
    match c {
        "play" if !playing => media_cmd(1, 0.0),
        "pause" | "stop" if playing => media_cmd(1, 0.0),
        "next" => media_cmd(2, 0.0),
        "previous" | "prev" => media_cmd(3, 0.0),
        _ => {}
    }
}
fn ia_volume(a: &str) -> bool {
    let st = s();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return false };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else { return false };
        let Ok(ev) = dev.Activate::<comum::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume>(CLSCTX_ALL, None) else { return false };
        let v = ev.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        let ok = match a {
            "mute" => ev.SetMute(true, std::ptr::null()).is_ok(),
            "unmute" => ev.SetMute(false, std::ptr::null()).is_ok(),
            _ => {
                let nv = match a {
                    "up" => Some(v + 0.1),
                    "down" => Some(v - 0.1),
                    _ => a.parse::<f32>().ok().map(|x| x / 100.0),
                };
                match nv {
                    Some(nv) => {
                        let ok = ev.SetMasterVolumeLevelScalar(nv.clamp(0.0, 1.0), std::ptr::null()).is_ok();
                        if ok {
                            let _ = ev.SetMute(false, std::ptr::null());
                        }
                        ok
                    }
                    None => false,
                }
            }
        };
        if ok {
            st.vol = ev.GetMasterVolumeLevelScalar().unwrap_or(v);
            st.mute = ev.GetMute().map(|m| m.as_bool()).unwrap_or(false);
        }
        ok
    }
}
/// as ações pedidas (só as da lista); devolve o resumo para a linha de cima ("Abrindo Spotify · Volume 30%")
/// o adereço do mascote para cada ação (a primeira que tiver um)
fn adereco_de(c: &str, a: &str) -> Adereco {
    match c {
        "search" => Adereco::Lupa,
        "open" | "web" | "open?" => Adereco::Abrir,
        "music" if a.trim().starts_with("search") => Adereco::Lupa,
        "music" => Adereco::Musica,
        "volume" => Adereco::Volume,
        "timer" => Adereco::Relogio,
        "task" => Adereco::Prancheta,
        "remind" => Adereco::Sino,
        "habit" => Adereco::Fogo,
        "remember" | "forget" | "routine" => Adereco::Caderno,
        "event" => Adereco::Calendario,
        "folder" | "system" | "close" | "copy" => Adereco::Pc,
        _ => Adereco::Nada,
    }
}
/// Meu PC: pastas conhecidas no Finder, travar, suspender, captura, modo escuro/claro, fechar app, copiar texto
fn ia_pc(c: &str, a: &str) -> String {
    let m = simples(a);
    match c {
        "folder" => {
            use comum::windows::Win32::UI::Shell::*;
            let id = match m.as_str() {
                "documents" | "documentos" => &FOLDERID_Documents,
                "downloads" => &FOLDERID_Downloads,
                "desktop" | "mesa" | "area de trabalho" => &FOLDERID_Desktop,
                "pictures" | "imagens" | "fotos" => &FOLDERID_Pictures,
                "music" | "musicas" => &FOLDERID_Music,
                "videos" => &FOLDERID_Videos,
                "home" | "inicio" => &FOLDERID_Profile,
                _ => return String::new(),
            };
            let Ok(p) = (unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }) else { return String::new() };
            let dir = unsafe { p.to_string().unwrap_or_default() };
            unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
            apps::espera_abrir();
            shell::abrir_finder(&format!("\"{dir}\""));
            format!("{} {}", tr("Abrindo"), dir.rsplit('\\').next().unwrap_or(&dir))
        }
        "system" => match m.as_str() {
            "lock" => {
                crate::bloqueio::lock();
                tr("Tela bloqueada")
            }
            "sleep" => {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(2500));
                    crate::bloqueio::repousar();
                });
                tr("Suspendendo")
            }
            "screenshot" => {
                unsafe {
                    let msg = RegisterWindowMessageW(w!("SequoiaCaptura"));
                    match FindWindowW(w!("SequoiaCapturaMsg"), PCWSTR::null()) {
                        Ok(hw) if !hw.0.is_null() => {
                            let _ = PostMessageW(hw, msg, WPARAM(3), LPARAM(0));
                        }
                        _ => shell::abrir(Some("open"), &format!("{}\\{}", shell::dir(), comum::nomes::EXE_SCREENSHOT), "/3", "", SW_SHOWNORMAL),
                    }
                }
                tr("Captura de tela")
            }
            "dark" | "light" => {
                let claro: u32 = if m == "light" { 1 } else { 0 };
                unsafe {
                    let mut k = HKEY::default();
                    if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), 0, KEY_SET_VALUE, &mut k).is_ok() {
                        let b = claro.to_le_bytes();
                        let _ = RegSetValueExW(k, w!("AppsUseLightTheme"), 0, REG_DWORD, Some(&b));
                        let _ = RegSetValueExW(k, w!("SystemUsesLightTheme"), 0, REG_DWORD, Some(&b));
                        let _ = RegCloseKey(k);
                    }
                }
                shell::set_setting("tema", "auto");
                std::thread::spawn(|| unsafe {
                    let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize), SMTO_ABORTIFHUNG, 200, None);
                });
                tr(if claro == 1 { "Modo claro" } else { "Modo escuro" })
            }
            _ => String::new(),
        },
        "close" if !m.is_empty() => {
            let alvo = apps::list().iter().position(|ap| !ap.wins.is_empty() && !ap.finder && simples(&ap.name).contains(&m));
            match alvo {
                Some(i) => {
                    let n = apps::list()[i].name.clone();
                    apps::quit(&mut apps::list()[i]);
                    format!("{} {n}", tr("Fechando"))
                }
                None => String::new(),
            }
        }
        "copy" if !a.is_empty() => {
            copy_text(a);
            tr("Copiado")
        }
        _ => String::new(),
    }
}
fn ia_executa(f: &IaFim) -> String {
    let mut feito = String::new();
    let mut abriu = false;
    ia().adereco = f.acoes.iter().map(|(c, a)| adereco_de(c, a)).find(|x| *x != Adereco::Nada).unwrap_or(Adereco::Nada);
    let mut junta = |t: String| {
        if !feito.is_empty() {
            feito += " · ";
        }
        feito += &t;
    };
    for (c, a) in &f.acoes {
        match c.as_str() {
            "open" => {
                let (alvo, nome) = a.split_once('\n').unwrap_or((a.as_str(), a.as_str()));
                let alvo = format!("shell:AppsFolder\\{alvo}");
                apps::espera_abrir();
                if !a.contains('!') || !apps::activate_packaged(&alvo, "") {
                    shell::abrir(Some("open"), &alvo, "", "", SW_SHOWNORMAL);
                }
                junta(format!("{} {nome}", tr("Abrindo")));
                abriu = true;
            }
            "open?" => junta(format!("{} {a}", tr("Não achei o app"))),
            "web" => {
                let l = a.to_lowercase();
                if !(l.starts_with("https://") || l.starts_with("http://")) || a.contains([' ', '"', '<', '>']) {
                    continue; // só sites
                }
                apps::espera_abrir();
                shell::abrir(Some("open"), a, "", "", SW_SHOWNORMAL);
                let host = a.split("//").nth(1).unwrap_or("").split('/').next().unwrap_or("");
                junta(format!("{} {}", tr("Abrindo"), host.strip_prefix("www.").unwrap_or(host)));
            }
            "search" if !a.is_empty() => {
                apps::espera_abrir();
                shell::abrir(Some("open"), &format!("https://www.google.com/search?q={}", url_codifica(a)), "", "", SW_SHOWNORMAL);
                junta(format!("{} {a}", tr("Pesquisando")));
            }
            "music" if a.trim().starts_with("search ") => {
                // procurar uma música: Spotify, se houver; senão o YouTube Music
                let q = a.trim()[7..].trim().to_string();
                let spotify = unsafe {
                    let mut k = HKEY::default();
                    let ok = RegOpenKeyExW(HKEY_CLASSES_ROOT, w!("spotify"), 0, KEY_READ, &mut k).is_ok();
                    if ok {
                        let _ = RegCloseKey(k);
                    }
                    ok
                };
                apps::espera_abrir();
                let url = if spotify { format!("spotify:search:{}", url_codifica(&q)) } else { format!("https://music.youtube.com/search?q={}", url_codifica(&q)) };
                shell::abrir(Some("open"), &url, "", "", SW_SHOWNORMAL);
                junta(format!("{} {q}", tr("Procurando")));
            }
            "folder" | "system" | "close" | "copy" => {
                let r = ia_pc(c, a);
                if !r.is_empty() {
                    junta(r);
                }
            }
            "music" => {
                let m = simples(a);
                if abriu {
                    // o app acabou de abrir: espera a sessão dele
                    ia().musica = m.clone();
                    unsafe { SetTimer(s().wnd, TM_IAMUSICA, 4000, None) };
                } else {
                    ia_musica(&m);
                }
                junta(match m.as_str() {
                    "pause" | "stop" => tr("Música pausada"),
                    "next" => tr("Próxima música"),
                    "previous" => tr("Música anterior"),
                    _ => tr("Tocando"),
                });
            }
            "volume" => {
                let v = simples(a);
                if ia_volume(&v) {
                    junta(if v == "mute" { tr("Sem som") } else { format!("{} {}%", tr("Volume"), (s().vol * 100.0).round() as i32) });
                }
            }
            c if crate::assistente::eh_comando(c) => {
                // tarefas, lembretes, hábitos, memória e rotinas
                let r = crate::assistente::executa(c, a);
                if !r.is_empty() {
                    junta(r);
                }
                if c == "remind" {
                    unsafe { SetTimer(s().wnd, TM_IALEMBRA, 20000, None) };
                }
            }
            "end" => {
                // a IA entendeu que a pessoa quer encerrar a conversa/ligação (02/12/2026)
                conversa_encerra();
                log!("ilha: IA pediu para encerrar a conversa");
            }
            "timer" => {
                let min = a.trim().parse::<f64>().unwrap_or(0.0);
                if min > 0.0 && min <= 24.0 * 60.0 {
                    timer_start(min);
                    junta(format!("{} {}", tr("Timer de"), clock(min * 60.0)));
                }
            }
            _ => {}
        }
        log!("ilha: IA ação {c}");
    }
    feito
}
fn ia_pergunta(q: String) {
    if (CONTINUO.load(Ordering::SeqCst) || px().liga) && e_pedido_de_parar(&q) {
        log!("ilha: conversa encerrada pela pessoa");
        conversa_encerra();
        ia().ouvido = q;
        ia_resposta(tr("Até mais!"), false, true);
        return;
    }
    let a = ia();
    a.fase = IaFase::Pensando;
    a.fase_at = anim::now();
    a.ouvido = q.clone();
    a.num += 1;
    let num = a.num;
    let agora = unsafe { GetTickCount64() };
    if agora.saturating_sub(a.hist_at) > 5 * 60 * 1000 {
        a.hist.clear(); // conversa velha: começa de novo
    }
    let mut prompt = String::new();
    if !a.hist.is_empty() {
        prompt += "Conversation so far:\n";
        for (u, r) in &a.hist {
            prompt += &format!("User: {u}\nAssistant: {r}\n");
        }
        prompt += "\nUser now says: ";
    }
    prompt += &q;
    let sistema = ia_sistema();
    let to = s().wnd.0 as isize;
    // com a voz ligada, a resposta já sai falada enquanto é escrita (Claude Code; os outros falam no fim)
    crate::siri::fala_enquanto_escreve(if a.voz { Some((a.motor.clone(), a.voz_nome.clone())) } else { None });
    log!("ilha: IA pergunta ({} letras, {} trocas antes)", q.chars().count(), a.hist.len());
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (r, erro) = crate::siri::pergunta_ilha(&sistema, &prompt);
        let mut f = IaFim { texto: r.clone(), bruto: r, erro, acoes: Vec::new() };
        if !erro {
            ia_separa(&mut f);
            ia_so_memoria_pedida(&mut f, &q);
        }
        let p = Box::into_raw(Box::new(f));
        unsafe {
            if PostMessageW(HWND(to as *mut _), WM_IL_IARESP, WPARAM(num as usize), LPARAM(p as isize)).is_err() {
                drop(Box::from_raw(p));
            }
            CoUninitialize();
        }
    });
    update();
    start_frames();
}

// ================= desenho
fn fonts() -> Fonts {
    s().fonts.clone().unwrap()
}
fn is_sobrio() -> bool {
    matches!(s().painel_estilo.as_str(), "sobrio" | "flow")
}
const NOTCH_PANEL_SURFACE: u32 = 0x111417;
const NOTCH_CONTROL_SELECTED: u32 = 0x252c31;
const NOTCH_CONTROL_HOVER: u32 = 0x20262b;
const NOTCH_CONTROL_PRESSED: u32 = 0x303940;
const NOTCH_TEXT_SECONDARY: u32 = 0xaeb8be;

fn painel_wacos_aberto() -> bool {
    !notch() && s().mode == Mode::Open && visual_ilha() == 0
}
fn acento_wacos() -> Cor {
    hexcor(0xb9e957, 1.0)
}
unsafe fn text(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, t: &str, tf: &IDWriteTextFormat, r: RectF, c: Cor) {
    if t.is_empty() {
        return;
    }
    br.SetColor(&tinta(&c));
    dc.DrawText(&w(t), tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}
unsafe fn glyph(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, g: u16, tf: &IDWriteTextFormat, r: RectF, c: Cor) {
    br.SetColor(&tinta(&c));
    dc.DrawText(&[g], tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
}
unsafe fn draw_flow_logo(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF) {
    const BARS: [(f32, f32, f32); 5] = [
        (24.0, 64.0, 136.0),
        (70.0, 124.0, 76.0),
        (116.0, 88.0, 112.0),
        (162.0, 124.0, 76.0),
        (208.0, 64.0, 136.0),
    ];
    let s = (r.right - r.left).min(r.bottom - r.top);
    let ox = (r.left + r.right - s) / 2.0;
    let oy = (r.top + r.bottom - s) / 2.0;
    let sc = s / 256.0;
    let w = (24.0 * sc).max(1.2);
    let rx = w / 2.0;
    for (x, y, h) in BARS {
        let rr = rf(ox + x * sc, oy + y * sc, ox + x * sc + w, oy + (y + h) * sc);
        dc.FillRoundedRectangle(&comum::rr(rr, rx, rx), br);
    }
}
unsafe fn sym(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, name: &str, r: RectF, c: Cor) {
    if name == "claude.spark" {
        // a estrela do Claude (não é um símbolo SF): desenhada parada
        claude_spark(dc, br, pt((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0), (r.right - r.left).min(r.bottom - r.top) / 2.0, c, None);
        return;
    }
    br.SetColor(&tinta(&c));
    if name == "flow.logo" {
        draw_flow_logo(dc, br, r);
        return;
    }
    if name.starts_with("tabler.") {
        let fallback = if name == "tabler.keyboard" { 0xE765 } else { 0xE702 };
        central::sym(dc, br, name, fallback, r, tinta(&c));
        return;
    }
    let rt = dc.cast().unwrap();
    let brush = br.cast().unwrap();
    if simbolo::draw(&rt, name, r, &brush) {
        return;
    }
    let (alias, glyph) = match name {
        "backward.fill" => ("", 0xE892),
        "shuffle" => ("", 0xE8B1),
        "repeat" => ("", 0xE8EE),
        "repeat.1" => ("", 0xE8ED),
        "music.note.list" => ("list.bullet", 0xE8FD),
        "macwindow" => ("macwindow.on.rectangle", 0xE8A7),
        "crop" => ("", 0xE7A8),
        "mic.fill" => ("microphone.fill", 0xE720),
        "chevron.compact.up" => ("", 0xE70E),
        "gobackward.15" | "goforward.15" => {
            // Segoe has numbered skip glyphs for different durations. Keep the actual 15-second label.
            let glyph = if name == "gobackward.15" { 0xE7A7 } else { 0xE7A6 };
            let cx = (r.left + r.right) / 2.0;
            let size = (r.right - r.left).min(r.bottom - r.top);
            central::sym(dc, br, "", glyph, around(cx, r.top + size * 0.30, size * 0.64, size * 0.64), tinta(&c));
            static FORMAT: Global<Option<IDWriteTextFormat>> = Global::new(None);
            let format = FORMAT.get().get_or_insert_with(|| fmt(7.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, false));
            text(dc, br, "15", format, rf(r.left, r.top + size * 0.48, r.right, r.bottom + 1.0), c);
            return;
        }
        _ => return,
    };
    central::sym(dc, br, alias, glyph, r, tinta(&c));
}
fn around(cx: f32, cy: f32, w: f32, h: f32) -> RectF {
    rf(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0)
}
/// a área visível de uma página com rolagem: o que sai dela não recebe clique (02/12/2026, Ajustes da Ilha)
static HIT_CLIP: Global<Option<RectF>> = Global::new(None);
fn hit_space_rect(r: RectF) -> RectF {
    match ia().hitxf {
        Some(m) => {
            let t = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
            let (a, b) = (t(r.left, r.top), t(r.right, r.bottom));
            rf(a.0, a.1, b.0, b.1)
        }
        None => r,
    }
}
fn clip_hit_rect(r: RectF, c: RectF) -> RectF {
    rf(r.left.max(c.left), r.top.max(c.top), r.right.min(c.right), r.bottom.min(c.bottom))
}
fn add_hit(id: HitId, r: RectF, arg: i32) {
    // Apply the same transform as the drawing first; HIT_CLIP is stored in this hit-test space.
    let r = hit_space_rect(r);
    let r = match *HIT_CLIP.get() {
        Some(c) => {
            let i = clip_hit_rect(r, c);
            if i.right <= i.left || i.bottom <= i.top {
                return;
            }
            i
        }
        None => r,
    };
    s().hits.push(Hit { id, r, arg });
}
fn hover(id: HitId, arg: i32) -> bool {
    let st = s();
    if matches!(id, HitId::CaptureTool | HitId::LyricJump) { return st.hover_hit == id && st.hover_arg == arg; }
    st.hover_hit == id && (st.hover_arg == arg || !matches!(id, HitId::Clip | HitId::Shelf | HitId::Tab | HitId::Preset | HitId::IaSub | HitId::IaItem | HitId::Painel | HitId::MCor | HitId::MOlhos | HitId::MAcess | HitId::MHumor | HitId::MTipo | HitId::Sugestao | HitId::Roda | HitId::TRecente | HitId::Tarefa | HitId::Quick | HitId::ChatMsg | HitId::AjToggle | HitId::AjPagina | HitId::AjCc | HitId::AjSlider | HitId::ConvItem | HitId::ConvApaga | HitId::IaMenu | HitId::VzSo | HitId::VzLinguaItem | HitId::VzPlay | HitId::VzApaga | HitId::VzAcao | HitId::VzLinha | HitId::ChatOuvir | HitId::TemaIlha | HitId::VzPagina | HitId::GuiaPonto | HitId::Fonte | HitId::AjOuvir | HitId::AjWModelo | HitId::T3Thread | HitId::T3View | HitId::T3ActivityRow | HitId::T3ActivityPage | HitId::T3TaskRow | HitId::T3TaskPage | HitId::T3CopyDetail | HitId::T3CurrentStep | HitId::T3PromptOpt | HitId::T3PromptApprove | HitId::BoringCalendarDay | HitId::BoringMeetingJoin | HitId::BoringShelfPreview | HitId::BoringShelfSelect | HitId::BoringShelfRemove | HitId::BoringMediaSkip))
}
fn layer_op(dc: &ID2D1DeviceContext, op: f32, mask: Option<ID2D1Geometry>, opb: Option<ID2D1Brush>, bounds: RectF) {
    layer_op_with_transform(dc, op, mask, opb, bounds, mat::ident());
}
fn layer_op_with_transform(dc: &ID2D1DeviceContext, op: f32, mask: Option<ID2D1Geometry>, opb: Option<ID2D1Brush>, bounds: RectF, transform: comum::windows::Foundation::Numerics::Matrix3x2) {
    let lp = D2D1_LAYER_PARAMETERS1 { contentBounds: bounds, geometricMask: std::mem::ManuallyDrop::new(mask), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: transform, opacity: op, opacityBrush: std::mem::ManuallyDrop::new(opb), layerOptions: D2D1_LAYER_OPTIONS1_NONE };
    unsafe { dc.PushLayer(&lp, None) };
    // o D2D guarda a própria referência: sem soltar, a máscara e o pincel de cada quadro ficavam para sempre
    drop(std::mem::ManuallyDrop::into_inner(lp.geometricMask));
    drop(std::mem::ManuallyDrop::into_inner(lp.opacityBrush));
}
const INF: RectF = RectF { left: -1e7, top: -1e7, right: 1e7, bottom: 1e7 };
unsafe fn draw_art(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, rad: f32) {
    if let Some(a) = s().art.clone() {
        let bs = a.GetSize();
        let side = bs.width.min(bs.height);
        let src = rf((bs.width - side) / 2.0, (bs.height - side) / 2.0, (bs.width + side) / 2.0, (bs.height + side) / 2.0);
        // A moving cover only needs a translation of its existing shape.
        type CoverMask = ([f32; 3], ID2D1Geometry);
        static MASK: Global<Option<CoverMask>> = Global::new(None);
        let key = [r.right-r.left, r.bottom-r.top, rad];
        let cached = MASK.get();
        if cached.as_ref().is_none_or(|item| item.0 != key) {
            *cached = ui::d2d().CreateRoundedRectangleGeometry(&comum::rr(rf(0.,0.,key[0],key[1]),rad,rad))
                .and_then(|shape| shape.cast()).ok().map(|shape| (key,shape));
        }
        let has = cached.is_some();
        if let Some((_,mask)) = cached.as_ref() {
            layer_op_with_transform(dc,1.0,Some(mask.clone()),None,r,mat::trans(r.left,r.top));
        }
        dc.DrawBitmap(&a, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&src), None);
        if has {
            dc.PopLayer();
        }
        return;
    }
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.14)));
    dc.FillRoundedRectangle(&comum::rr(r, rad, rad), br);
    let k = r.right - r.left;
    sym(dc, br, "music.note", rf(r.left + k * 0.28, r.top + k * 0.25, r.right - k * 0.28, r.bottom - k * 0.25), col(1.0, 1.0, 1.0, 0.6));
}
/// 4 barrinhas encostadas à direita de r
unsafe fn draw_bars(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF) {
    let st = s();
    let (bw, gap) = (3.0, 2.2);
    let mut x = r.right - (4.0 * bw + 3.0 * gap);
    let (cy, hmax) = ((r.top + r.bottom) / 2.0, r.bottom - r.top);
    br.SetColor(&tinta(&st.m.tint));
    for b in st.bars {
        let h = (b * hmax).max(bw);
        dc.FillRoundedRectangle(&comum::rr(rf(x, cy - h / 2.0, x + bw, cy + h / 2.0), bw / 2.0, bw / 2.0), br);
        x += bw + gap;
    }
}
unsafe fn draw_priv_dot(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let p = s().priv_;
    if p == 0 {
        return;
    }
    mark_menu_status(if p & 2 != 0 { STATUS_PRIV_CAMERA } else { STATUS_PRIV_MIC });
    br.SetColor(&tinta(&if p & 2 != 0 { GREEN } else { ORANGE })); // câmera ganha (verde); só o microfone, laranja
    dc.FillEllipse(&ell(pt(b.right - 13.0, (b.top + b.bottom) / 2.0), 3.2, 3.2), br);
}
/// caixa do conteúdo: tamanho final do modo, centrada no topo da janela
fn box_of(m: Mode) -> RectF {
    let z = size_of(m);
    let top = top_off();
    rf((wmax() - z.w) / 2.0, top, (wmax() + z.w) / 2.0, top + z.h)
}
fn theme_now() -> Theme {
    if liquid::leopard() {
        Theme::Leopard
    } else if liquid::golden() {
        Theme::Golden
    } else if liquid::on() {
        Theme::Tahoe
    } else {
        Theme::Sequoia
    }
}
fn glassy() -> bool {
    matches!(s().theme, Theme::Tahoe | Theme::Golden)
}
fn chip_r(h: f32) -> f32 {
    match s().theme {
        Theme::Leopard => 5.0,
        Theme::Golden | Theme::Tahoe => h / 2.0,
        Theme::Sequoia => 9.0,
    }
}
fn accent() -> Cor {
    if s().theme == Theme::Leopard {
        return col(0.33, 0.6, 1.0, 1.0);
    }
    if glassy() {
        let a = ui::accent();
        return col(a.r * 0.7 + 0.3, a.g * 0.7 + 0.3, a.b * 0.7 + 0.3, 1.0);
    }
    WHITE
}
/// ficha/botão de fundo: level 0 repouso, 1 ponteiro, 2 apertado
unsafe fn chip(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, rad: f32, level: f32) {
    if notch() && s().mode == Mode::Open {
        let rr = rad.min((r.bottom - r.top) / 2.0).max(0.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if level >= 2.0 { 0.22 } else if level >= 1.0 { 0.14 } else { 0.07 })));
        dc.FillRoundedRectangle(&comum::rr(r, rr, rr), br);
        return;
    }
    if painel_wacos_aberto() {
        let rr = rad.min(6.0).min((r.bottom - r.top) / 2.0);
        let fill = if level >= 2.0 { 0x30373c } else if level >= 1.0 { 0x22282d } else { 0x171c20 };
        br.SetColor(&tinta(&hexcor(fill, 1.0)));
        dc.FillRoundedRectangle(&comum::rr(r, rr, rr), br);
        if level >= 1.0 {
            br.SetColor(&tinta(&hexcor(0x41494f, 1.0)));
            dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rr, rr), br, 0.8, None);
        }
        return;
    }
    let a = if level >= 2.0 {
        0.22
    } else if level >= 1.0 {
        0.15
    } else {
        0.09
    };
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, a)));
    dc.FillRoundedRectangle(&comum::rr(r, rad, rad), br);
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    if glassy() {
        liquid::rim(&rt, r, rad, true, if s().theme == Theme::Golden { 0.9 } else { 0.6 }, if level >= 1.0 { 1.0 } else { 0.0 }, -1.0, -1.0);
    } else if s().theme == Theme::Leopard {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.10)));
        let r1 = (rad - 1.0).max(0.0);
        dc.FillRoundedRectangle(&comum::rr(rf(r.left + 1.0, r.top + 1.0, r.right - 1.0, (r.top + r.bottom) / 2.0), r1, r1), br);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.28)));
        dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rad, rad), br, 1.0, None);
    }
}
unsafe fn draw_progress(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, tr: RectF, f: f32) {
    let r = (tr.bottom - tr.top) / 2.0;
    let fill = rf(tr.left, tr.top, tr.left + (2.0 * r).max(f * (tr.right - tr.left)), tr.bottom);
    if s().theme != Theme::Leopard {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.2)));
        dc.FillRoundedRectangle(&comum::rr(tr, r, r), br);
        if f > 0.001 {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.92)));
            dc.FillRoundedRectangle(&comum::rr(fill, r, r), br);
        }
        return;
    }
    // Leopard: trilho escuro afundado e o gel azul com o verniz
    br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.55)));
    dc.FillRoundedRectangle(&comum::rr(tr, r, r), br);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.22)));
    dc.DrawRoundedRectangle(&comum::rr(tr, r, r), br, 0.75, None);
    if f > 0.001 {
        br.SetColor(&tinta(&col(0.2, 0.48, 0.95, 1.0)));
        dc.FillRoundedRectangle(&comum::rr(fill, r, r), br);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.35)));
        dc.FillRoundedRectangle(&comum::rr(rf(fill.left, fill.top, fill.right, (fill.top + fill.bottom) / 2.0), r / 2.0, r / 2.0), br);
    }
}
const TAB_GLYPH: [u16; TAB_N] = [0xE80F, 0xE916, 0xE77F, 0xE7B8, 0xE9D9, 0xE99A, 0xE720, 0xE945, 0xE722, 0xE945, 0xE9D9];
/// b = o corpo (no notch, sem as orelhas); o cabeçalho fica na faixa da barra de menus
unsafe fn draw_header(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    draw_header_com(dc, br, b, true);
}
unsafe fn draw_header_com(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, abas: bool) {
    let st = s();
    let f = fonts();
    let wacos = painel_wacos_aberto();
    let cy = b.top + head_h() / 2.0 + if notch() { 0.0 } else { 2.0 };
    let mut x = b.left + 12.0;
    for (i, g) in TAB_GLYPH.iter().enumerate() {
        if !abas {
            break;
        }
        if (i == TAB_IA && !ia().on) || (i == TAB_CLAUDE && !claude_on()) {
            continue;
        }
        if i == TAB_FLOW && !st.flow.available && !st.flow.running && st.tab != TAB_FLOW {
            continue;
        }
        if i == TAB_CLAUDE && !claude_on() { continue; }
        if i == TAB_QUOTA && !ia_uso_on() && st.tab != TAB_QUOTA { continue; }
        if i == TAB_T3 && !st.t3.server_alive && st.t3.threads.is_empty() && st.tab != TAB_T3 {
            continue;
        }
        let r = rf(x, cy - 9.0, x + 24.0, cy + 9.0);
        let on = st.tab == i;
        if wacos {
            if on {
                br.SetColor(&tinta(&hexcor(0x20262b, 1.0)));
                dc.FillRoundedRectangle(&comum::rr(r, 5.0, 5.0), br);
                br.SetColor(&tinta(&acento_wacos()));
                dc.FillRectangle(&rf(r.left + 4.0, r.bottom - 2.0, r.right - 4.0, r.bottom), br);
            } else if hover(HitId::Tab, i as i32) {
                br.SetColor(&tinta(&hexcor(0x1b2024, 1.0)));
                dc.FillRoundedRectangle(&comum::rr(r, 5.0, 5.0), br);
            }
        } else if on && st.theme == Theme::Leopard && !notch() {
            // o segmento escolhido em gel azul Aqua
            br.SetColor(&tinta(&col(0.16, 0.42, 0.92, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(r, 5.0, 5.0), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.30)));
            dc.FillRoundedRectangle(&comum::rr(rf(r.left + 1.0, r.top + 1.0, r.right - 1.0, (r.top + r.bottom) / 2.0), 4.0, 4.0), br);
            br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.5)));
            dc.DrawRoundedRectangle(&comum::rr(r, 5.0, 5.0), br, 0.75, None);
        } else if on || hover(HitId::Tab, i as i32) {
            chip(dc, br, r, chip_r(18.0), if on { 1.0 } else { 0.0 });
        }
        // os símbolos SF das abas (01/12/2026: no lugar dos glifos da fonte do Windows); o glifo fica de reserva
        const TAB_SYM: [&str; TAB_N] = ["music.note", "timer", "paperclip", "folder.fill", "chart.bar.fill", "sparkles", "flow.logo", "bolt.fill", "record.circle", "claude.spark", "gauge.with.dots.needle.67percent"];
        let icon_color = if on && wacos { acento_wacos() } else if on { WHITE } else { GRAY };
        br.SetColor(&tinta(&icon_color));
        let sym_r = around((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, 12.0, 11.0);
        if TAB_SYM[i] == "flow.logo" {
            draw_flow_logo(dc, br, sym_r);
        } else if !simbolo::draw(&dc.cast().unwrap(), TAB_SYM[i], sym_r, &br.cast().unwrap()) {
            glyph(dc, br, *g, &f.icon_s, r, icon_color);
        }
        if i == TAB_FLOW && st.flow.recording {
            br.SetColor(&tinta(&hexcor(0xff7464, 1.0)));
            dc.FillEllipse(&ell(pt(r.right - 4.0, r.top + 3.5), 2.5, 2.5), br);
        }
        if i == TAB_T3 && t3_active() {
            let dc_dot = if st.t3.pending_requests > 0 { ORANGE } else { col(0.32, 0.74, 1.0, 1.0) };
            br.SetColor(&tinta(&dc_dot));
            dc.FillEllipse(&ell(pt(r.right - 4.0, r.top + 3.5), 2.3, 2.3), br);
        }
        add_hit(HitId::Tab, r, i as i32);
        x += 27.0;
    }
    let gr = rf(b.right - 34.0, cy - 9.0, b.right - 12.0, cy + 9.0);
    if hover(HitId::Gear, 0) {
        chip(dc, br, gr, chip_r(18.0), 1.0);
    }
    sym(dc, br, "gearshape.fill", around((gr.left + gr.right) / 2.0, (gr.top + gr.bottom) / 2.0, 12.0, 12.0), GRAY);
    add_hit(HitId::Gear, gr, 0);
    if notch() && st.tab == TAB_HOME && st.mode == Mode::Open {
        let mx = gr.left - if ia().on { 40.0 } else { 14.0 };
        let rr = around(mx, cy, 24.0, 22.0);
        sym(dc, br, "web.camera", around(mx, cy, 14.0, 14.0), if ilha_mirror::active() || hover(HitId::BoringMirror, 0) { WHITE } else { GRAY });
        add_hit(HitId::BoringMirror, rr, 0);
        if st.has_battery && (0..=100).contains(&st.bat_pct) {
            let bx = mx - 45.0;
            let battery = around(bx, cy, 60.0, 22.0);
            let tint = if st.bat_ac || st.bat_pct == 100 { GREEN } else if st.bat_pct <= 20 { RED } else { WHITE };
            sym(dc, br, if st.bat_ac { "battery.100percent.bolt" } else { "battery.50percent" }, around(bx - 16.0, cy, 20.0, 12.0), tint);
            text(dc, br, &format!("{}%", st.bat_pct), &f.small, rf(bx - 2.0, cy - 8.0, bx + 30.0, cy + 8.0), tint);
            add_hit(HitId::BoringBatteryDetails, battery, 0);
        }
    }
    if ia().on {
        // a IA: o microfone ao lado da engrenagem
        let mr = rf(gr.left - 26.0, gr.top, gr.left - 4.0, gr.bottom);
        if hover(HitId::IaMic, 0) {
            chip(dc, br, mr, chip_r(18.0), 1.0);
        }
        sym(dc, br, "microphone.fill", rf(mr.left + 7.0, mr.top + 4.0, mr.right - 7.0, mr.bottom - 4.0), GRAY);
        add_hit(HitId::IaMic, mr, 0);
    }
    if wacos {
        br.SetColor(&tinta(&hexcor(0x30373d, 1.0)));
        dc.FillRectangle(&rf(b.left + 10.0, b.top + head_h() - 1.0, b.right - 10.0, b.top + head_h()), br);
    }
}

/// o player do Atoll (modo minimalista): capa 40 a 14 da borda, título 12,5 / artista 11, barrinhas à direita;
/// linha do tempo de 3 com o restante na cor da capa; 5 botões a 50 um do outro
unsafe fn draw_home(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 14.0, b.right - 16.0);
    let art = rf(l, y0, l + 40.0, y0 + 40.0);
    draw_art(dc, br, art, match st.theme {
        Theme::Leopard => 4.0,
        Theme::Golden => 11.0,
        _ => 9.0,
    });
    if st.theme == Theme::Leopard {
        // o reflexo do Cover Flow embaixo da capa: espelhada, sumindo em 10
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: col(0.0, 0.0, 0.0, 0.35) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(0.0, 0.0, 0.0, 0.0) }];
        let rt: ID2D1RenderTarget = dc.cast().unwrap();
        if let Ok(gs) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            if let Ok(mask) = rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, art.bottom + 1.0), endPoint: pt(0.0, art.bottom + 11.0) }, None, &gs) {
                let mut old = Default::default();
                dc.GetTransform(&mut old);
                layer_op(dc, 1.0, None, Some(mask.cast().unwrap()), rf(art.left, art.bottom + 1.0, art.right, art.bottom + 11.0));
                dc.SetTransform(&mat::mul(&mat::scale(1.0, -1.0, 0.0, art.bottom + 0.5), &old));
                draw_art(dc, br, art, 4.0);
                dc.SetTransform(&old);
                dc.PopLayer();
            }
        }
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.25)));
        dc.DrawRoundedRectangle(&comum::rr(rf(art.left + 0.5, art.top + 0.5, art.right - 0.5, art.bottom - 0.5), 3.5, 3.5), br, 1.0, None);
    }
    add_hit(HitId::Art, art, 0);
    let has = st.m.has;
    let title = if has { st.m.title.clone() } else { tr("Nada tocando") };
    text(dc, br, &title, &f.title, rf(art.right + 9.0, y0 + 3.0, r - 24.0, y0 + 20.0), WHITE);
    if has {
        text(dc, br, &st.m.artist.clone(), &f.sub, rf(art.right + 9.0, y0 + 20.0, r - 24.0, y0 + 35.0), GRAY);
        draw_bars(dc, br, rf(r - 16.0, y0 + 6.0, r, y0 + 18.0));
    }
    let ty = y0 + 54.0;
    // #342: apps como o KuGou nunca informam o tempo da faixa: a duração que a letra conhece entra no lugar
    let len = if st.m.len > 1.0 { st.m.len } else { crate::letra::duracao() };
    let tl = has && len > 1.0;
    let pos = if has { boring_media_pos().min(len.max(0.0)) } else { 0.0 };
    let trk = rf(l + 36.0, ty - 1.5, r - 38.0, ty + 1.5);
    if tl {
        text(dc, br, &clock_floor(pos), &f.small, rf(l, ty - 7.0, trk.left - 4.0, ty + 7.0), WHITE);
        text(dc, br, &format!("-{}", clock_floor(len - pos)), &f.small_r, rf(trk.right + 4.0, ty - 7.0, r, ty + 7.0), if st.theme == Theme::Leopard { accent() } else { st.m.tint });
    }
    draw_progress(dc, br, if hover(HitId::Seek, 0) { rf(trk.left, ty - 2.5, trk.right, ty + 2.5) } else { trk }, if tl { (pos / len) as f32 } else { 0.0 });
    if tl {
        add_hit(HitId::Seek, rf(trk.left, ty - 7.0, trk.right, ty + 7.0), 0);
    }
    let (cy, cx) = (y0 + 82.0, (b.left + b.right) / 2.0);
    let ink = if has { WHITE } else { GRAY2 };
    if letra_h() > 0.0 {
        // #342: a linha da letra embaixo dos botões (na introdução já mostra a primeira frase)
        let lc = if st.theme == Theme::Leopard { accent() } else { WHITE };
        text(dc, br, &crate::letra::texto(pos), &f.letra, rf(l + 4.0, cy + 19.0, r - 4.0, cy + 51.0), D2D1_COLOR_F { a: 0.95, ..lc });
    }
    // o aleatório e o repetir entram só quando o app deixa trocar algum deles: 7 botões a 40 um do outro (o que o app não
    // deixa fica apagado); senão, os 5 de sempre a 50
    let modos = has && (st.m.can_shuffle || st.m.can_repeat);
    let botoes: &[(HitId, f32)] = if modos {
        &[(HitId::Shuf, -120.0), (HitId::Embaralha, -80.0), (HitId::Prev, -40.0), (HitId::Play, 0.0), (HitId::Next, 40.0), (HitId::Repete, 80.0), (HitId::Out, 120.0)]
    } else {
        &[(HitId::Shuf, -100.0), (HitId::Prev, -50.0), (HitId::Play, 0.0), (HitId::Next, 50.0), (HitId::Out, 100.0)]
    };
    for &(id, dx) in botoes {
        let x = cx + dx;
        let k = if id == HitId::Play { 32.0 } else { 28.0 };
        let rr_ = around(x, cy, k, k);
        let live = match id {
            HitId::Out => true,
            HitId::Embaralha => has && st.m.can_shuffle,
            HitId::Repete => has && st.m.can_repeat,
            _ => has,
        };
        if live && (hover(id, 0) || st.press_hit == id) {
            chip(dc, br, rr_, k / 2.0, if st.press_hit == id { 2.0 } else { 1.0 });
        }
        match id {
            HitId::Shuf => {
                // #342: no lugar do "aleatório" (vários apps não deixam trocar o modo por fora), o botão da letra,
                // aceso quando a letra desta faixa está carregada
                let c = if has && st.letra_on && crate::letra::tem() {
                    if st.theme == Theme::Sequoia {
                        st.m.tint
                    } else {
                        accent()
                    }
                } else if has {
                    WHITE
                } else {
                    GRAY2
                };
                br.SetColor(&tinta(&c));
                if !simbolo::draw(&dc.cast().unwrap(), "captions.bubble.fill", around((rr_.left + rr_.right) / 2.0, (rr_.top + rr_.bottom) / 2.0, 13.0, 12.0), &br.cast().unwrap()) {
                    glyph(dc, br, 0xE8D2, &f.icon_s, rr_, c);
                }
            }
            HitId::Out => sym(dc, br, "airplay.audio", around((rr_.left + rr_.right) / 2.0, (rr_.top + rr_.bottom) / 2.0, 13.0, 13.0), WHITE), // a saída de som (o menu Som)
            HitId::Embaralha | HitId::Repete => {
                let aceso = if id == HitId::Embaralha { st.m.shuffle } else { st.m.repeat != 0 };
                let c = if !live {
                    GRAY2
                } else if aceso {
                    if st.theme == Theme::Sequoia {
                        st.m.tint
                    } else {
                        accent()
                    }
                } else {
                    WHITE
                };
                modo_simbolo(dc, br, id, st.m.repeat == 1, pt(x, cy), 14.0, c);
            }
            HitId::Play => {
                if st.m.playing {
                    sym(dc, br, "pause.fill", around(x, cy, 13.0, 17.0), ink);
                } else {
                    sym(dc, br, "play.fill", around(x + 1.5, cy, 15.0, 17.0), ink);
                }
            }
            _ => {
                let sr = around(x, cy, 21.0, 12.0);
                if id == HitId::Prev {
                    // não há "backward.fill" no pacote: o "forward.fill" espelhado
                    let mut old = Default::default();
                    dc.GetTransform(&mut old);
                    dc.SetTransform(&mat::mul(&mat::scale(-1.0, 1.0, x, cy), &old));
                    sym(dc, br, "forward.fill", sr, ink);
                    dc.SetTransform(&old);
                } else {
                    sym(dc, br, "forward.fill", sr, ink);
                }
            }
        }
        if live {
            add_hit(id, rr_, 0);
        }
    }
}
/// o símbolo do aleatório (shuffle) ou do repetir (repeat / repeat.1, com o "1" no meio quando repete a faixa),
/// desenhado em traço: o pacote de símbolos SF não tem nenhum dos dois. `s` é a largura
unsafe fn modo_simbolo(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, id: HitId, um: bool, c: Ponto, s: f32, cor: Cor) {
    let Ok(g) = ui::d2d().CreatePathGeometry() else { return };
    let Ok(sk) = g.Open() else { return };
    let (w, h) = (s / 2.0, s * 0.34);
    let (x0, x1, y0, y1) = (c.x - w, c.x + w, c.y - h, c.y + h);
    let qb = |a: Ponto, b: Ponto| D2D1_QUADRATIC_BEZIER_SEGMENT { point1: a, point2: b };
    let ponta = s * 0.2; // o tamanho da cabeça da seta
    let mut setas: Vec<(Ponto, f32)> = Vec::new(); // a ponta e o sentido (1 = direita, -1 = esquerda)
    if id == HitId::Repete {
        let rad = h * 0.9;
        sk.BeginFigure(pt(x0, c.y + h * 0.2), D2D1_FIGURE_BEGIN_HOLLOW);
        sk.AddLine(pt(x0, y0 + rad));
        sk.AddQuadraticBezier(&qb(pt(x0, y0), pt(x0 + rad, y0)));
        sk.AddLine(pt(x1 - ponta, y0));
        sk.EndFigure(D2D1_FIGURE_END_OPEN);
        sk.BeginFigure(pt(x1, c.y - h * 0.2), D2D1_FIGURE_BEGIN_HOLLOW);
        sk.AddLine(pt(x1, y1 - rad));
        sk.AddQuadraticBezier(&qb(pt(x1, y1), pt(x1 - rad, y1)));
        sk.AddLine(pt(x0 + ponta, y1));
        sk.EndFigure(D2D1_FIGURE_END_OPEN);
        setas.push((pt(x1, y0), 1.0));
        setas.push((pt(x0, y1), -1.0));
        if um {
            // repeat.1: o "1" pequeno no meio do laço
            let (t, b_) = (c.y - h * 0.5, c.y + h * 0.5);
            sk.BeginFigure(pt(c.x - w * 0.2, t + h * 0.25), D2D1_FIGURE_BEGIN_HOLLOW);
            sk.AddLine(pt(c.x + w * 0.02, t));
            sk.AddLine(pt(c.x + w * 0.02, b_));
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
        }
    } else {
        // as duas setas que se cruzam, as duas para a direita
        for (a, b_) in [(y1, y0), (y0, y1)] {
            sk.BeginFigure(pt(x0, a), D2D1_FIGURE_BEGIN_HOLLOW);
            sk.AddLine(pt(x0 + w * 0.35, a));
            sk.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(c.x, a), point2: pt(c.x, b_), point3: pt(x1 - w * 0.55, b_) });
            sk.AddLine(pt(x1 - ponta, b_));
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
            setas.push((pt(x1, b_), 1.0));
        }
    }
    let _ = sk.Close();
    let ss = ui::d2d().CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_FLAT, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None).ok();
    br.SetColor(&tinta(&cor));
    dc.DrawGeometry(&g, br, (s * 0.115).max(1.2), ss.as_ref());
    // as cabeças das setas, cheias
    let Ok(gs) = ui::d2d().CreatePathGeometry() else { return };
    let Ok(sk) = gs.Open() else { return };
    for (p, d) in setas {
        sk.BeginFigure(pt(p.x + d * s * 0.04, p.y), D2D1_FIGURE_BEGIN_FILLED);
        sk.AddLine(pt(p.x - d * ponta * 1.3, p.y - ponta));
        sk.AddLine(pt(p.x - d * ponta * 1.3, p.y + ponta));
        sk.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
    let _ = sk.Close();
    dc.FillGeometry(&gs, br, None);
}
unsafe fn ring(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, rad: f32, f: f32, stroke: f32) {
    br.SetColor(&tinta(&if painel_wacos_aberto() { hexcor(0x30373d, 1.0) } else { col(1.0, 0.62, 0.04, 0.22) }));
    dc.DrawEllipse(&ell(c, rad, rad), br, stroke, None);
    if f <= 0.001 {
        return;
    }
    let Ok(g) = ui::d2d().CreatePathGeometry() else { return };
    let Ok(sk) = g.Open() else { return };
    let a0 = -std::f32::consts::FRAC_PI_2;
    let a1 = a0 + std::f32::consts::TAU * f.min(0.9999);
    sk.BeginFigure(pt(c.x + rad * a0.cos(), c.y + rad * a0.sin()), D2D1_FIGURE_BEGIN_HOLLOW);
    sk.AddArc(&D2D1_ARC_SEGMENT { point: pt(c.x + rad * a1.cos(), c.y + rad * a1.sin()), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if f > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
    sk.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sk.Close();
    let ss = ui::d2d().CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok();
    br.SetColor(&tinta(&if painel_wacos_aberto() { acento_wacos() } else { ORANGE }));
    dc.DrawGeometry(&g, br, stroke, ss.as_ref());
}
unsafe fn draw_timer(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 14.0, b.right - 14.0);
    if !st.t_run {
        let (gap, ch) = (8.0, 32.0);
        let cw = (r - l - 2.0 * gap) / 3.0;
        for (i, m) in [1, 3, 5, 10, 15, 30].iter().enumerate() {
            let (x, y) = (l + (i % 3) as f32 * (cw + gap), y0 + 6.0 + (i / 3) as f32 * (ch + gap));
            let rr_ = rf(x, y, x + cw, y + ch);
            let lv = if hover(HitId::Preset, *m) {
                if st.press_hit == HitId::Preset {
                    2.0
                } else {
                    1.0
                }
            } else {
                0.0
            };
            chip(dc, br, rr_, chip_r(ch), lv);
            text(dc, br, &format!("{m} min"), &f.chip, rr_, WHITE);
            add_hit(HitId::Preset, rr_, *m);
        }
        return;
    }
    // correndo: anel com o que falta, tempo grande, pausar/parar/±1 min
    let left = timer_left();
    let c = pt(l + 30.0, y0 + 38.0);
    ring(dc, br, c, 28.0, if st.t_total > 0.0 { (left / st.t_total) as f32 } else { 0.0 }, 5.0);
    sym(dc, br, "timer", around(c.x, c.y, 18.0, 18.0), ORANGE);
    let x = c.x + 44.0;
    text(dc, br, &clock(left / 1000.0), &f.big, rf(x, y0 + 4.0, r, y0 + 42.0), if st.t_paused { GRAY } else { WHITE });
    let sub = if st.t_paused {
        tr("Pausado")
    } else {
        // a que horas termina (como o Timer do iPhone)
        let fim = chrono_local_hm(left);
        tr("Termina às %ls").replace("%ls", &fim)
    };
    text(dc, br, &sub, &f.small, rf(x + 2.0, y0 + 40.0, r, y0 + 52.0), if st.t_paused { ORANGE } else { GRAY });
    let by = y0 + 70.0;
    let rp = rf(x, by - 14.0, x + 28.0, by + 14.0);
    let rs = rf(x + 36.0, by - 14.0, x + 64.0, by + 14.0);
    let rm = rf(x + 72.0, by - 13.0, x + 122.0, by + 13.0);
    let r1 = rf(x + 128.0, by - 13.0, x + 180.0, by + 13.0);
    chip(dc, br, rm, chip_r(26.0), if hover(HitId::TMinus, 0) { 1.0 } else { 0.0 });
    text(dc, br, "−1 min", &f.chip, rm, if left > 61000.0 { WHITE } else { GRAY });
    add_hit(HitId::TMinus, rm, 0);
    chip(dc, br, rp, 14.0, if hover(HitId::TPause, 0) { 1.0 } else { 0.0 });
    if st.t_paused {
        sym(dc, br, "play.fill", around(x + 15.0, by, 10.0, 11.0), ORANGE);
    } else {
        sym(dc, br, "pause.fill", around(x + 14.0, by, 9.0, 11.0), ORANGE);
    }
    chip(dc, br, rs, 14.0, if hover(HitId::TStop, 0) { 1.0 } else { 0.0 });
    br.SetColor(&tinta(&WHITE)); // parar: o quadradinho
    dc.FillRoundedRectangle(&comum::rr(around((rs.left + rs.right) / 2.0, (rs.top + rs.bottom) / 2.0, 8.0, 8.0), 1.5, 1.5), br);
    chip(dc, br, r1, chip_r(26.0), if hover(HitId::TPlus, 0) { 1.0 } else { 0.0 });
    text(dc, br, "+1 min", &f.chip, r1, WHITE);
    add_hit(HitId::TPause, rp, 0);
    add_hit(HitId::TStop, rs, 0);
    add_hit(HitId::TPlus, r1, 0);
}
/// hora local daqui a `ms`, no formato do idioma (sem segundos)
fn chrono_local_hm(ms: f64) -> String {
    use comum::windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    use comum::windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime};
    unsafe {
        let now = GetLocalTime();
        let mut ft = FILETIME::default();
        let _ = SystemTimeToFileTime(&now, &mut ft);
        let u = (((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64) + (ms * 10000.0) as u64;
        let ft = FILETIME { dwLowDateTime: u as u32, dwHighDateTime: (u >> 32) as u32 };
        let mut end = SYSTEMTIME::default();
        let _ = FileTimeToSystemTime(&ft, &mut end);
        let mut b = [0u16; 64];
        let loc = wz(idioma::locale());
        GetTimeFormatEx(pc(&loc), TIME_NOSECONDS, Some(&end), PCWSTR::null(), Some(&mut b));
        from_w(&b)
    }
}
unsafe fn draw_clip(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 10.0, b.right - 10.0);
    if st.clips.is_empty() {
        sym(dc, br, "paperclip", around((l + r) / 2.0, y0 + 28.0, 20.0, 22.0), GRAY2);
        text(dc, br, &tr("O que você copiar aparece aqui"), &f.small_c, rf(l, y0 + 46.0, r, y0 + 62.0), GRAY);
        return;
    }
    let row_h = 23.0;
    let n = st.clips.len();
    st.clip_top = st.clip_top.min(n.saturating_sub(CLIP_ROWS));
    let rola = n > CLIP_ROWS;
    if rola {
        // barrinha de rolagem fina à direita (a roda rola a lista)
        let (t0, t1) = (y0 + 24.0, y0 + CLIP_ROWS as f32 * row_h - 2.0);
        let th = ((t1 - t0) * CLIP_ROWS as f32 / n as f32).max(10.0);
        let ty = t0 + (t1 - t0 - th) * st.clip_top as f32 / (n - CLIP_ROWS).max(1) as f32;
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.30)));
        dc.FillRoundedRectangle(&comum::rr(rf(r - 3.0, ty, r, ty + th), 1.5, 1.5), br);
    }
    let mut y = y0;
    for i in st.clip_top..n.min(st.clip_top + CLIP_ROWS) {
        let rr_ = rf(l, y, r - if i == st.clip_top { 44.0 } else if rola { 6.0 } else { 0.0 }, y + row_h - 2.0);
        if hover(HitId::Clip, i as i32) {
            chip(dc, br, rr_, chip_r(row_h - 2.0) * 0.8, 1.0);
        }
        let mut t = st.clips[i].clone();
        let arq = t.starts_with(CLIP_ARQS);
        if arq {
            // só os nomes dos arquivos
            t = t[1..].split('\n').map(|p| p.rsplit('\\').next().unwrap_or(p)).collect::<Vec<_>>().join(", ");
        }
        let t: String = t.chars().map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c }).collect();
        let flash = st.flash_clip == i as i32 && anim::now() - st.flash_at < 1200.0;
        sym(dc, br, if flash { "checkmark" } else if arq { "folder.fill" } else { "note.text" }, around(rr_.left + 13.0, (rr_.top + rr_.bottom) / 2.0, 11.0, 11.0), if flash { GREEN } else { GRAY });
        text(dc, br, &if flash { tr("Copiado") } else { t }, &f.sub, rf(rr_.left + 27.0, rr_.top, rr_.right - 6.0, rr_.bottom), if flash { GREEN } else { WHITE });
        add_hit(HitId::Clip, rr_, i as i32);
        y += row_h;
    }
    let cl = rf(r - 42.0, y0, r, y0 + 21.0);
    text(dc, br, &tr("Limpar"), &f.small_c, cl, if hover(HitId::ClipClr, 0) { WHITE } else { GRAY });
    add_hit(HitId::ClipClr, cl, 0);
}
unsafe fn draw_shelf(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 12.0, b.right - 12.0);
    let bx = rf(l, y0 + 2.0, r, y0 + BODY_H - 14.0);
    if st.shelf.is_empty() || st.drag_in {
        let ss = ui::d2d()
            .CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_CUSTOM, dashOffset: 0.0 }, Some(&[4.0, 3.0]))
            .ok();
        let rr = if st.theme == Theme::Leopard { 6.0 } else { 14.0 };
        if st.drag_in {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.08)));
            dc.FillRoundedRectangle(&comum::rr(bx, rr, rr), br);
        }
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if st.drag_in { 0.6 } else { 0.25 })));
        dc.DrawRoundedRectangle(&comum::rr(bx, rr, rr), br, 1.5, ss.as_ref());
        let cy = (bx.top + bx.bottom) / 2.0;
        let c = if st.drag_in { WHITE } else { GRAY };
        sym(dc, br, "folder.badge.plus", around((l + r) / 2.0, cy - 12.0, 24.0, 20.0), c);
        text(dc, br, &tr("Arraste arquivos para cá"), &f.small_c, rf(l, cy + 2.0, r, cy + 18.0), c);
        return;
    }
    let tw = 56.0;
    let n = st.shelf.len();
    let shown = n.min(((r - l) / tw) as usize);
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let mut x = l;
    for i in n - shown..n {
        let rr_ = rf(x, y0 + 2.0, x + tw - 4.0, y0 + 70.0);
        if hover(HitId::Shelf, i as i32) {
            chip(dc, br, rr_, if st.theme == Theme::Leopard { 5.0 } else { 10.0 }, 1.0);
        }
        let p = st.shelf[i].clone();
        if let Some(bmp) = shelf_icon(&rt, &p) {
            let k = bmp.GetSize();
            let kk = (34.0 / k.width).min(34.0 / k.height);
            dc.DrawBitmap(&bmp, Some(&around((rr_.left + rr_.right) / 2.0, rr_.top + 22.0, k.width * kk, k.height * kk)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        } else {
            sym(dc, br, "note.text", around((rr_.left + rr_.right) / 2.0, rr_.top + 22.0, 22.0, 26.0), GRAY);
        }
        text(dc, br, p.rsplit('\\').next().unwrap_or(&p), &f.small_c, rf(rr_.left + 2.0, rr_.top + 44.0, rr_.right - 2.0, rr_.top + 60.0), WHITE);
        add_hit(HitId::Shelf, rr_, i as i32);
        x += tw;
    }
    let cl = rf(r - 50.0, y0 + BODY_H - 30.0, r, y0 + BODY_H - 14.0);
    text(dc, br, &tr("Limpar"), &f.small_r, cl, if hover(HitId::ShelfClr, 0) { WHITE } else { GRAY });
    add_hit(HitId::ShelfClr, cl, 0);
}
unsafe fn spark(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, d: &VecDeque<f32>, r: RectF, mx: f32, c: Cor) {
    if d.len() < 2 {
        return;
    }
    let step = (r.right - r.left) / 39.0;
    let x0 = r.right - step * (d.len() - 1) as f32;
    let y = |v: f32| r.bottom - (v / mx).clamp(0.0, 1.0) * (r.bottom - r.top);
    if let Ok(g) = ui::d2d().CreatePathGeometry() {
        if let Ok(sk) = g.Open() {
            sk.BeginFigure(pt(x0, r.bottom), D2D1_FIGURE_BEGIN_FILLED);
            for (i, v) in d.iter().enumerate() {
                sk.AddLine(pt(x0 + i as f32 * step, y(*v)));
            }
            sk.AddLine(pt(r.right, r.bottom));
            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sk.Close();
            br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.25)));
            dc.FillGeometry(&g, br, None);
        }
    }
    br.SetColor(&tinta(&c));
    for i in 1..d.len() {
        dc.DrawLine(pt(x0 + (i - 1) as f32 * step, y(d[i - 1])), pt(x0 + i as f32 * step, y(d[i])), br, 1.3, None);
    }
}
fn t3_pulse() -> f32 {
    if anim::reduce_motion() || s().foto.is_some() {
        1.0
    } else {
        0.55 + 0.45 * ((anim::now() / 1000.0) as f32 * 4.2).sin()
    }
}
// Port of Flow.Windows/VoiceSignal.cs: same envelope, two strands and palette.
unsafe fn draw_flow_signal(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, left: f32, cy: f32, width: f32, live: &flow::LiveBubble) {
    let st = s();
    let now = anim::now();
    let dt = if st.flow_signal_last == 0.0 { 0.001 } else { ((now - st.flow_signal_last) / 1000.0).clamp(0.001, 0.1) };
    st.flow_signal_last = now;
    let processing = live.state == flow::LiveState::Processing;
    let clock_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let fresh = live.timestamp_ms != 0 && clock_ms.saturating_sub(live.timestamp_ms) < 240;
    let target = if processing || !fresh { 0.0 } else { ((live.level_milli as f64 / 1000.0).sqrt() * 1.65).min(1.0) };
    let tau = if target > st.flow_signal_energy { 0.045 } else { 0.18 };
    st.flow_signal_energy += (target - st.flow_signal_energy) * (1.0 - (-dt / tau).exp());
    let mut animation = BOOL(1);
    let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animation as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    let reduced = !animation.as_bool();
    if !reduced { st.flow_signal_phase += dt * if processing { 2.1 } else { 3.3 + 4.5 * st.flow_signal_energy }; }
    let energy = st.flow_signal_energy;
    let phase = st.flow_signal_phase;
    let spread = if processing { 1.0 + energy * 4.0 } else { 1.3 + energy * if reduced { 4.0 } else { 11.0 } };
    let count = ((width as f64 / 5.1) as usize).max(10);
    let rt = dc.cast::<ID2D1RenderTarget>().ok();
    let halos: Vec<Option<ID2D1RadialGradientBrush>> = (0..16).map(|i| {
        let t = i as f32 / 15.0;
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: hexcor(0xb9e957, (t * 100.0).floor() / 255.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: hexcor(0xb9e957, 0.0) }];
        let rt = rt.as_ref()?;
        let gs = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
        let prop = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: pt(0.0, 0.0), gradientOriginOffset: pt(0.0, 0.0), radiusX: 1.0, radiusY: 1.0 };
        rt.CreateRadialGradientBrush(&prop, None, &gs).ok()
    }).collect();
    for i in 0..count {
        let u = (i as f64 + 0.5) / count as f64;
        let x = left + 3.0 + u as f32 * (width - 6.0);
        let envelope = (std::f64::consts::PI * u).sin().powf(0.65);
        let wave = u * std::f64::consts::TAU * 2.8 - phase;
        let variation = 0.72 + 0.28 * (u * 12.0 + phase * 0.36).sin();
        let travel = 0.5 + 0.5 * (u * std::f64::consts::TAU * 1.7 - phase * 1.25).cos();
        for strand in 0..2 {
            let angle = wave + strand as f64 * (std::f64::consts::PI + 0.28);
            let depth = 0.5 + 0.5 * angle.cos();
            let y = cy + (angle.sin() * spread * envelope * variation + if strand == 0 { -0.35 } else { 0.35 }) as f32;
            let intensity = if processing { 0.19 + 0.58 * travel.powi(4) } else { (0.26 + 0.74 * depth) * (0.68 + 0.32 * travel) * (0.68 + 0.32 * energy) };
            let shade = (intensity * 15.0).round().clamp(0.0, 15.0) as usize;
            let t = shade as f32 / 15.0;
            let mut size = (1.1 + depth * (0.75 + 1.25 * energy)) as f32;
            if strand != 0 { size *= 0.73; }
            if shade >= 6 {
                if let Some(halo) = &halos[shade] {
                    halo.SetCenter(pt(x, y));
                    halo.SetRadiusX(size * 2.3);
                    halo.SetRadiusY(size * 2.3);
                    dc.FillEllipse(&ell(pt(x, y), size * 2.3, size * 2.3), halo);
                }
            }
            let color = if strand == 0 { let base = hexcor(0xb9e957, 1.0); let k = t * t * 0.86; col(base.r + (1.0 - base.r) * k, base.g + (1.0 - base.g) * k, base.b + (1.0 - base.b) * k, 0.18 + t * 0.82) } else { hexcor(0x78d99d, 0.10 + t * 0.80) };
            br.SetColor(&color);
            dc.FillRoundedRectangle(&comum::rr(rf(x - size / 2.0, y - size / 2.0, x + size / 2.0, y + size / 2.0), 0.35, 0.35), br);
        }
    }
}
unsafe fn draw_flow_live(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let live = &st.flow.live;
    let top = b.top + if notch() { st.bar_pt } else { 0.0 };
    let (l, r) = (b.left + 16.0, b.right - 16.0);
    let cy = top + 25.0;

    let (dot_col, status_txt) = match live.state {
        flow::LiveState::Recording => (
            hexcor(0xf2f2f4, 1.0),
            if live.elapsed.is_empty() { "0:00".to_string() } else { live.elapsed.clone() },
        ),
        flow::LiveState::Processing => (
            hexcor(0xf0be59, 1.0),
            if live.elapsed.is_empty() { tr_pick("Transcrevendo", "Transcribing") } else { live.elapsed.clone() },
        ),
        flow::LiveState::Success => (hexcor(0x78d99d, 1.0), "[OK]".to_string()),
        flow::LiveState::Idle => (hexcor(0xb9e957, 1.0), String::new()),
    };

    let pulse = ((anim::now() / 800.0) % 2.0) as f32;
    let pulse = if pulse <= 1.0 { pulse } else { 2.0 - pulse };
    let dot_pt = pt(l + 6.0, cy);
    let ring = 7.0 * (1.0 + 0.8 * pulse);
    br.SetColor(&col(dot_col.r, dot_col.g, dot_col.b, 0.4 - 0.35 * pulse));
    dc.FillRectangle(&rf(dot_pt.x - ring, cy - ring, dot_pt.x + ring, cy + ring), br);
    br.SetColor(&tinta(&dot_col));
    dc.FillRectangle(&rf(dot_pt.x - 4.0, cy - 4.0, dot_pt.x + 4.0, cy + 4.0), br);

    let ink = hexcor(0xf1f4e8, 1.0);
    let right_w = if live.state == flow::LiveState::Processing { 96.0 } else { 54.0 };
    text(dc, br, &status_txt, &f.small_r, rf(r - right_w, cy - 9.0, r, cy + 9.0), ink);

    let wave_l = l + 22.0;
    let wave_r = r - right_w - 10.0;
    let wave_w = (wave_r - wave_l).max(20.0);
    match live.state {
        flow::LiveState::Recording | flow::LiveState::Processing => {
            let width = (if live.state == flow::LiveState::Processing { 124.0_f32 } else { 224.0 }).min(wave_w);
            draw_flow_signal(dc, br, wave_l + (wave_w - width) / 2.0, cy, width, live);
        }
        flow::LiveState::Success => {
            text(dc, br, &tr_pick("Ditado pronto", "Dictation ready"), &f.small, rf(wave_l, cy - 9.0, wave_r, cy + 9.0), hexcor(0xb9e957, 1.0));
        }
        flow::LiveState::Idle => {}
    }

    let prev = live.preview.trim();
    let preview_h = b.bottom - 8.0 - (top + 46.0);
    if !prev.is_empty() && preview_h >= 16.0 {
        let tf = flow_live_text_format();
        let shown = flow_live_visible_text(prev, &tf, (r - l).max(1.0), preview_h);
        if !shown.is_empty() {
            let rect = rf(l, top + 46.0, r, b.bottom - 8.0);
            dc.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            text(dc, br, &shown, &tf, rect, ink);
            dc.PopAxisAlignedClip();
        }
    }
}


unsafe fn draw_flow_wing(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, closed_box: RectF, right_x: f32, cy: f32) {
    let st = s();
    if !st.flow.recording {
        return;
    }
    let rec = hexcor(0xff7464, 1.0);
    let lime = hexcor(0xb9e957, 1.0);
    let p = t3_pulse();
    let dot = pt(closed_box.left + 12.0, cy);
    br.SetColor(&tinta(&col(rec.r, rec.g, rec.b, 0.30 * p)));
    dc.FillEllipse(&ell(dot, 5.2, 5.2), br);
    br.SetColor(&tinta(&rec));
    dc.FillEllipse(&ell(dot, 2.8, 2.8), br);
    let t = (anim::now() / 180.0) as f32;
    for i in 0..3 {
        let h = 4.0 + 5.5 * (0.5 + 0.5 * (t + i as f32 * 1.1).sin());
        let bx = right_x - 16.0 + i as f32 * 4.0;
        br.SetColor(&tinta(&lime));
        dc.FillRoundedRectangle(&comum::rr(rf(bx, cy - h / 2.0, bx + 2.2, cy + h / 2.0), 1.1, 1.1), br);
    }
    add_hit(HitId::FlowWing, closed_box, 0);
}
unsafe fn draw_flow(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 12.0, b.right - 12.0);
    let status_c = if st.flow.recording {
        hexcor(0xff7464, 1.0)
    } else if st.flow.running {
        hexcor(0xb9e957, 1.0)
    } else {
        GRAY
    };
    br.SetColor(&tinta(&status_c));
    dc.FillEllipse(&ell(pt(l + 5.0, y0 + 9.0), 3.4, 3.4), br);
    let label = if st.flow.recording {
        tr_pick("Flow · Gravando", "Flow · Recording")
    } else if st.flow.running {
        format!("Flow · {}", st.flow.total_dictations)
    } else {
        tr_pick("Flow · Offline", "Flow · Offline")
    };
    let btn = rf(r - 58.0, y0, r, y0 + 18.0);
    text(dc, br, &label, &f.small, rf(l + 14.0, y0, btn.left - 6.0, y0 + 18.0), WHITE);
    chip(dc, br, btn, chip_r(18.0), if hover(HitId::FlowFocus, -1) { 1.0 } else { 0.0 });
    text(dc, br, &tr_pick("Abrir", "Open"), &f.small_c, btn, WHITE);
    add_hit(HitId::FlowFocus, btn, -1);

    let mut y = y0 + 24.0;
    for (i, d) in st.flow.recent.iter().take(2).enumerate() {
        let row = rf(l, y, r, y + 32.0);
        if hover(HitId::FlowItem, i as i32) {
            chip(dc, br, row, 8.0, 1.0);
        }
        text(dc, br, &d.text, &f.small, rf(row.left + 8.0, row.top + 2.0, row.right - 46.0, row.top + 17.0), WHITE);
        let meta = format!("{}s · {}w", d.duration_secs.max(1), d.word_count);
        text(dc, br, &meta, &f.small_r, rf(row.right - 44.0, row.top + 2.0, row.right - 6.0, row.top + 17.0), hexcor(0xb9e957, 1.0));
        text(dc, br, &d.app_name, &f.small, rf(row.left + 8.0, row.top + 16.0, row.right - 8.0, row.bottom - 1.0), GRAY);
        add_hit(HitId::FlowItem, row, i as i32);
        y += 35.0;
    }
}
unsafe fn draw_flow_grande(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    let st = s();
    let f = fonts();
    let (l, r) = (ca.left, ca.right);
    let hdr = rf(l, ca.top, r, ca.top + 46.0);
    cartao(dc, br, hdr, 14.0, false);
    quadradinho(dc, br, rf(hdr.left + 10.0, hdr.top + 9.0, hdr.left + 38.0, hdr.top + 37.0), SECAO_COR[18], "flow.logo");
    text(dc, br, "Flow", &fonte_painel(16.0, DWRITE_FONT_WEIGHT_BOLD), rf(hdr.left + 48.0, hdr.top + 5.0, hdr.right - 130.0, hdr.top + 25.0), WHITE);
    let sub = if st.flow.recording {
        tr_pick("Gravando ditado agora…", "Recording dictation now…")
    } else if st.flow.running {
        format!("{} {}", st.flow.total_dictations, tr_pick("ditados salvos", "saved dictations"))
    } else if st.flow.available {
        format!("{} · {} {}", tr_pick("Pronto", "Ready"), st.flow.total_dictations, tr_pick("ditados", "dictations"))
    } else {
        tr_pick("Flow não encontrado", "Flow not found")
    };
    let sub_c = if st.flow.recording { hexcor(0xff7464, 1.0) } else if st.flow.running { hexcor(0xb9e957, 1.0) } else { GRAY };
    text(dc, br, &sub, &f.small, rf(hdr.left + 48.0, hdr.top + 24.0, hdr.right - 130.0, hdr.top + 40.0), sub_c);
    let btn = rf(hdr.right - 122.0, hdr.top + 10.0, hdr.right - 10.0, hdr.top + 36.0);
    chip(dc, br, btn, 13.0, if hover(HitId::FlowFocus, -1) { 1.0 } else { 0.0 });
    text(dc, br, &tr_pick("Abrir Flow", "Open Flow"), &f.small_c, btn, WHITE);
    add_hit(HitId::FlowFocus, btn, -1);

    let mut y = hdr.bottom + 10.0;
    let viewport_bottom = if notch() { ca.bottom } else { ca.top - PANEL_CONTENT_TOP_INSET + expanded_content_viewport_h() };
    let preview = st.flow.live.preview.trim();
    if !preview.is_empty() {
        let preview_font = fonte_painel(11.5, DWRITE_FONT_WEIGHT_NORMAL);
        let _ = preview_font.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        let preview_h = flow_wrapped_text_h(preview, &preview_font, (r - l - 28.0).max(1.0));
        let card = rf(l, y, r, y + 50.0 + preview_h);
        cartao(dc, br, card, 14.0, false);
        let state = match st.flow.live.state {
            flow::LiveState::Recording => tr_pick("Transcripción · grabando", "Live transcript · recording"),
            flow::LiveState::Processing => tr_pick("Transcripción · procesando", "Live transcript · processing"),
            flow::LiveState::Success => tr_pick("Transcripción · completada", "Live transcript · complete"),
            flow::LiveState::Idle => tr_pick("Transcripción reciente", "Recent transcript"),
        };
        text(dc, br, &state, &f.small, rf(card.left + 14.0, card.top + 9.0, card.right - 12.0, card.top + 25.0), GRAY);
        text(dc, br, preview, &preview_font, rf(card.left + 14.0, card.top + 28.0, card.right - 14.0, card.bottom - 10.0), WHITE);
        y = card.bottom + 10.0;
    }
    if st.flow.recent.is_empty() {
        let box_ = rf(l, y, r, (y + 72.0).min(viewport_bottom));
        cartao(dc, br, box_, 14.0, false);
        text(dc, br, &tr_pick("Nenhum ditado recente no Flow", "No recent dictations in Flow"), &f.sub_c, box_, GRAY);
        return;
    }
    let title_font = fonte_painel(if notch() { 13.0 } else { 16.0 }, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let _ = title_font.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    for (i, d) in st.flow.recent.iter().enumerate() {
        let row_h = flow_recent_row_h(d, &title_font, (r - l - 130.0).max(1.0));
        let card = rf(l, y, r, y + row_h);
        let q = hover(HitId::FlowItem, i as i32);
        cartao(dc, br, card, 12.0, q);
        let stat = format!("{}:{:02} · {}w", d.duration_secs / 60, d.duration_secs % 60, d.word_count);
        let pill = rf(card.right - 96.0, card.top + 10.0, card.right - 10.0, (card.bottom - 10.0).max(card.top + 28.0));
        br.SetColor(&tinta(&hexcor(0xb9e957, 0.16)));
        dc.FillRoundedRectangle(&comum::rr(pill, 10.0, 10.0), br);
        text(dc, br, &stat, &f.small_c, pill, hexcor(0xb9e957, 1.0));
        text(dc, br, &d.text, &title_font, rf(card.left + 12.0, card.top + 5.0, pill.left - 10.0, card.bottom - 21.0), WHITE);
        let meta = if d.app_name.is_empty() {
            tr_pick("Clique para copiar", "Click to copy")
        } else {
            format!("{} · {}", d.app_name, tr_pick("Clique para copiar", "Click to copy"))
        };
        text(dc, br, &meta, &f.small, rf(card.left + 12.0, card.bottom - 19.0, pill.left - 10.0, card.bottom - 3.0), GRAY);
        add_hit(HitId::FlowItem, card, i as i32);
        y += row_h + 6.0;
    }
}
const ANTIGRAVITY_SVG: &str = "M21.751 22.607c1.34 1.005 3.35.335 1.508-1.508C17.73 15.74 18.904 1 12.037 1 5.17 1 6.342 15.74.815 21.1c-2.01 2.009.167 2.511 1.507 1.506 5.192-3.517 4.857-9.714 9.715-9.714 4.857 0 4.522 6.197 9.714 9.715z";
const CODEX_SVG: &str = "M239.184 106.203a64.716 64.716 0 0 0-5.576-53.103C219.452 28.459 191 15.784 163.213 21.74A65.586 65.586 0 0 0 52.096 45.22a64.716 64.716 0 0 0-43.23 31.36c-14.31 24.602-11.061 55.634 8.033 76.74a64.665 64.665 0 0 0 5.525 53.102c14.174 24.65 42.644 37.324 70.446 31.36a64.72 64.72 0 0 0 48.754 21.744c28.481.025 53.714-18.361 62.414-45.481a64.767 64.767 0 0 0 43.229-31.36c14.137-24.558 10.875-55.423-8.083-76.483Zm-97.56 136.338a48.397 48.397 0 0 1-31.105-11.255l1.535-.87 51.67-29.825a8.595 8.595 0 0 0 4.247-7.367v-72.85l21.845 12.636c.218.111.37.32.409.563v60.367c-.056 26.818-21.783 48.545-48.601 48.601Zm-104.466-44.61a48.345 48.345 0 0 1-5.781-32.589l1.534.921 51.722 29.826a8.339 8.339 0 0 0 8.441 0l63.181-36.425v25.221a.87.87 0 0 1-.358.665l-52.335 30.184c-23.257 13.398-52.97 5.431-66.404-17.803ZM23.549 85.38a48.499 48.499 0 0 1 25.58-21.333v61.39a8.288 8.288 0 0 0 4.195 7.316l62.874 36.272-21.845 12.636a.819.819 0 0 1-.767 0L41.353 151.53c-23.211-13.454-31.171-43.144-17.804-66.405v.256Zm179.466 41.695-63.08-36.63L161.73 77.86a.819.819 0 0 1 .768 0l52.233 30.184a48.6 48.6 0 0 1-7.316 87.635v-61.391a8.544 8.544 0 0 0-4.4-7.213Zm21.742-32.69-1.535-.922-51.619-30.081a8.39 8.39 0 0 0-8.492 0L99.98 99.808V74.587a.716.716 0 0 1 .307-.665l52.233-30.133a48.652 48.652 0 0 1 72.236 50.391v.205ZM88.061 139.097l-21.845-12.585a.87.87 0 0 1-.41-.614V65.685a48.652 48.652 0 0 1 79.757-37.346l-1.535.87-51.67 29.825a8.595 8.595 0 0 0-4.246 7.367l-.051 72.697Zm11.868-25.58 28.138-16.217 28.188 16.218v32.434l-28.086 16.218-28.188-16.218-.052-32.434Z";
const CLAUDE_SVG: &str = "m50.228 170.321 50.357-28.257.843-2.463-.843-1.361h-2.462l-8.426-.518-28.775-.778-24.952-1.037-24.175-1.296-6.092-1.297L0 125.796l.583-3.759 5.12-3.434 7.324.648 16.202 1.101 24.304 1.685 17.629 1.037 26.118 2.722h4.148l.583-1.685-1.426-1.037-1.101-1.037-25.147-17.045-27.22-18.017-14.258-10.37-7.713-5.25-3.888-4.925-1.685-10.758 7-7.713 9.397.649 2.398.648 9.527 7.323 20.35 15.75L94.817 91.9l3.889 3.24 1.555-1.102.195-.777-1.75-2.917-14.453-26.118-15.425-26.572-6.87-11.018-1.814-6.61c-.648-2.723-1.102-4.991-1.102-7.778l7.972-10.823L71.42 0 82.05 1.426l4.472 3.888 6.61 15.101 10.694 23.786 16.591 32.34 4.861 9.592 2.592 8.879.973 2.722h1.685v-1.556l1.36-18.211 2.528-22.36 2.463-28.776.843-8.1 4.018-9.722 7.971-5.25 6.222 2.981 5.12 7.324-.713 4.73-3.046 19.768-5.962 30.98-3.889 20.739h2.268l2.593-2.593 10.499-13.934 17.628-22.036 7.778-8.749 9.073-9.657 5.833-4.601h11.018l8.1 12.055-3.628 12.443-11.342 14.388-9.398 12.184-13.48 18.147-8.426 14.518.778 1.166 2.01-.194 30.46-6.481 16.462-2.982 19.637-3.37 8.88 4.148.971 4.213-3.5 8.62-20.998 5.184-24.628 4.926-36.682 8.685-.454.324.519.648 16.526 1.555 7.065.389h17.304l32.21 2.398 8.426 5.574 5.055 6.805-.843 5.184-12.962 6.611-17.498-4.148-40.83-9.721-14-3.5h-1.944v1.167l11.666 11.406 21.387 19.314 26.767 24.887 1.36 6.157-3.434 4.86-3.63-.518-23.526-17.693-9.073-7.972-20.545-17.304h-1.36v1.814l4.73 6.935 25.017 37.59 1.296 11.536-1.814 3.76-6.481 2.268-7.13-1.297-14.647-20.544-15.1-23.138-12.185-20.739-1.49.843-7.194 77.448-3.37 3.953-7.778 2.981-6.48-4.925-3.436-7.972 3.435-15.749 4.148-20.544 3.37-16.333 3.046-20.285 1.815-6.74-.13-.454-1.49.194-15.295 20.999-23.267 31.433-18.406 19.702-4.407 1.75-7.648-3.954.713-7.064 4.277-6.286 25.47-32.405 15.36-20.092 9.917-11.6-.065-1.686h-.583L44.07 198.125l-12.055 1.555-5.185-4.86.648-7.972 2.463-2.593 20.35-13.999-.064.065Z";
const CURSOR_SVG: &str = "M457.43,125.94L244.42,2.96c-6.84-3.95-15.28-3.95-22.12,0L9.3,125.94c-5.75,3.32-9.3,9.46-9.3,16.11v247.99c0,6.65,3.55,12.79,9.3,16.11l213.01,122.98c6.84,3.95,15.28,3.95,22.12,0l213.01-122.98c5.75-3.32,9.3-9.46,9.3-16.11v-247.99c0-6.65-3.55-12.79-9.3-16.11h-.01ZM444.05,151.99l-205.63,356.16c-1.39,2.4-5.06,1.42-5.06-1.36v-233.21c0-4.66-2.49-8.97-6.53-11.31L24.87,145.67c-2.4-1.39-1.42-5.06,1.36-5.06h411.26c5.84,0,9.49,6.33,6.57,11.39h-.01Z";
const OPENCODE_FRAME_SVG: &str = "M24 8H8V32H24V8ZM32 40H0V0H32V40Z";
const OPENCODE_INNER_SVG: &str = "M24 32H8V16H24V32Z";
const GROK_SVG: &str = "M9.26905 15.284L17.2479 9.36086C17.6391 9.07047 18.1981 9.18374 18.3845 9.63478C19.3655 12.0135 18.9272 14.8721 16.9755 16.8349C15.0238 18.7976 12.3082 19.228 9.8261 18.2477L7.1146 19.5102C11.0037 22.1834 15.7263 21.5223 18.6774 18.5525C21.0182 16.1985 21.7432 12.9897 21.0653 10.0961L21.0714 10.1023C20.0884 5.85143 21.3131 4.15233 23.8218 0.677913C23.8812 0.595532 23.9406 0.513151 24 0.428711L20.6987 3.74866V3.73836L9.267 15.2861Z M7.62249 16.7237C4.83113 14.0422 5.3124 9.89222 7.69417 7.49905C9.45541 5.72786 12.341 5.00497 14.86 6.06768L17.5653 4.81138C17.0779 4.45714 16.4533 4.07613 15.7365 3.80839C12.4966 2.46764 8.6178 3.13492 5.98413 5.78141C3.45081 8.32904 2.65415 12.2463 4.02219 15.5889C5.04412 18.0871 3.36889 19.8541 1.68137 21.6377C1.08337 22.2699 0.483318 22.9022 0 23.5716L7.62045 16.7257Z";

struct SvgScanner<'a> {
    b: &'a [u8],
    i: usize,
}
impl<'a> SvgScanner<'a> {
    fn new(s: &'a str) -> Self { Self { b: s.as_bytes(), i: 0 } }
    fn skip_sep(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b',' | b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }
    fn peek_cmd(&self) -> Option<u8> {
        self.b.get(self.i).copied().filter(|c| b"MmLlHhVvCcSsQqTtAaZz".contains(c))
    }
    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        match self.b.get(self.i).copied()? {
            b'0' => { self.i += 1; Some(false) }
            b'1' => { self.i += 1; Some(true) }
            _ => None,
        }
    }
    fn num(&mut self) -> Option<f32> {
        self.skip_sep();
        let mut start = self.i;
        if matches!(self.b.get(self.i), Some(b'+' | b'-')) { self.i += 1; }
        let mut saw_digit = false;
        let mut saw_dot = false;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if c.is_ascii_digit() {
                saw_digit = true;
                self.i += 1;
            } else if c == b'.' && !saw_dot {
                saw_dot = true;
                self.i += 1;
            } else if (c == b'e' || c == b'E') && saw_digit {
                self.i += 1;
                if matches!(self.b.get(self.i), Some(b'+' | b'-')) { self.i += 1; }
            } else {
                break;
            }
        }
        if !saw_digit {
            self.i = start;
            return None;
        }
        if self.b[start] == b'+' { start += 1; }
        std::str::from_utf8(&self.b[start..self.i]).ok()?.parse::<f32>().ok()
    }
}

unsafe fn svg_append_arc(
    sk: &ID2D1GeometrySink,
    start: D2D_POINT_2F,
    end: D2D_POINT_2F,
    rx_in: f32,
    ry_in: f32,
    rot_deg: f32,
    large_arc: bool,
    sweep: bool,
) {
    if (start.x - end.x).abs() < 1e-6 && (start.y - end.y).abs() < 1e-6 { return; }
    let mut rx = rx_in.abs() as f64;
    let mut ry = ry_in.abs() as f64;
    if rx == 0.0 || ry == 0.0 {
        sk.AddLine(end);
        return;
    }
    let phi = (rot_deg as f64) * std::f64::consts::PI / 180.0;
    let (cos_phi, sin_phi) = (phi.cos(), phi.sin());
    let dx2 = ((start.x - end.x) as f64) * 0.5;
    let dy2 = ((start.y - end.y) as f64) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let num = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let coef = if den == 0.0 { 0.0 } else { sign * (num / den).sqrt() };
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);
    let cx = cos_phi * cxp - sin_phi * cyp + ((start.x + end.x) as f64) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + ((start.y + end.y) as f64) * 0.5;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        if len == 0.0 { return 0.0; }
        let mut v = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 { v = -v; }
        v
    };
    let start_angle = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut delta_angle = angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && delta_angle > 0.0 { delta_angle -= 2.0 * std::f64::consts::PI; }
    if sweep && delta_angle < 0.0 { delta_angle += 2.0 * std::f64::consts::PI; }
    let segs = ((delta_angle.abs() / std::f64::consts::FRAC_PI_2).ceil() as usize).max(1);
    let delta = delta_angle / (segs as f64);
    let t = (4.0 / 3.0) * (delta * 0.25).tan();
    let mut theta = start_angle;
    for _ in 0..segs {
        let (c1, s1) = (theta.cos(), theta.sin());
        let theta2 = theta + delta;
        let (c2, s2) = (theta2.cos(), theta2.sin());
        let p1x = cx + rx * c1 * cos_phi - ry * s1 * sin_phi;
        let p1y = cy + rx * c1 * sin_phi + ry * s1 * cos_phi;
        let p2x = cx + rx * c2 * cos_phi - ry * s2 * sin_phi;
        let p2y = cy + rx * c2 * sin_phi + ry * s2 * cos_phi;
        let d1x = -rx * s1 * cos_phi - ry * c1 * sin_phi;
        let d1y = -rx * s1 * sin_phi + ry * c1 * cos_phi;
        let d2x = -rx * s2 * cos_phi - ry * c2 * sin_phi;
        let d2y = -rx * s2 * sin_phi + ry * c2 * cos_phi;
        sk.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt((p1x + t * d1x) as f32, (p1y + t * d1y) as f32),
            point2: pt((p2x - t * d2x) as f32, (p2y - t * d2y) as f32),
            point3: pt(p2x as f32, p2y as f32),
        });
        theta = theta2;
    }
}

unsafe fn svg_path_geometry(d: &str, even_odd: bool) -> Option<ID2D1PathGeometry> {
    let g = ui::d2d().CreatePathGeometry().ok()?;
    let sk = g.Open().ok()?;
    if even_odd { sk.SetFillMode(D2D1_FILL_MODE_ALTERNATE); }
    let mut sc = SvgScanner::new(d);
    let mut cur = pt(0.0, 0.0);
    let mut sub_start = cur;
    let mut last_c: Option<D2D_POINT_2F> = None;
    let mut last_q: Option<D2D_POINT_2F> = None;
    let mut cmd: Option<u8> = None;
    let mut in_fig = false;
    loop {
        sc.skip_sep();
        if sc.i >= sc.b.len() { break; }
        if let Some(c) = sc.peek_cmd() {
            cmd = Some(c);
            sc.i += 1;
        } else if cmd.is_none() {
            break;
        } else if cmd == Some(b'M') {
            cmd = Some(b'L');
        } else if cmd == Some(b'm') {
            cmd = Some(b'l');
        }
        let c = cmd?;
        let rel = c.is_ascii_lowercase();
        let abs = |x: f32, y: f32, cur: D2D_POINT_2F| -> D2D_POINT_2F {
            if rel { pt(cur.x + x, cur.y + y) } else { pt(x, y) }
        };
        match c.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (sc.num(), sc.num()) else { break };
                if in_fig { sk.EndFigure(D2D1_FIGURE_END_CLOSED); }
                cur = abs(x, y, cur);
                sub_start = cur;
                sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED);
                in_fig = true;
                last_c = None;
                last_q = None;
            }
            b'L' => {
                let (Some(x), Some(y)) = (sc.num(), sc.num()) else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                cur = abs(x, y, cur);
                sk.AddLine(cur);
                last_c = None;
                last_q = None;
            }
            b'H' => {
                let Some(x) = sc.num() else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                cur = pt(if rel { cur.x + x } else { x }, cur.y);
                sk.AddLine(cur);
                last_c = None;
                last_q = None;
            }
            b'V' => {
                let Some(y) = sc.num() else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                cur = pt(cur.x, if rel { cur.y + y } else { y });
                sk.AddLine(cur);
                last_c = None;
                last_q = None;
            }
            b'C' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) =
                    (sc.num(), sc.num(), sc.num(), sc.num(), sc.num(), sc.num()) else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                let c1 = abs(x1, y1, cur);
                let c2 = abs(x2, y2, cur);
                cur = abs(x, y, cur);
                sk.AddBezier(&D2D1_BEZIER_SEGMENT { point1: c1, point2: c2, point3: cur });
                last_c = Some(c2);
                last_q = None;
            }
            b'S' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (sc.num(), sc.num(), sc.num(), sc.num()) else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                let c1 = last_c.map(|p| pt(2.0 * cur.x - p.x, 2.0 * cur.y - p.y)).unwrap_or(cur);
                let c2 = abs(x2, y2, cur);
                cur = abs(x, y, cur);
                sk.AddBezier(&D2D1_BEZIER_SEGMENT { point1: c1, point2: c2, point3: cur });
                last_c = Some(c2);
                last_q = None;
            }
            b'Q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) = (sc.num(), sc.num(), sc.num(), sc.num()) else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                let c1 = abs(x1, y1, cur);
                cur = abs(x, y, cur);
                sk.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: c1, point2: cur });
                last_q = Some(c1);
                last_c = None;
            }
            b'T' => {
                let (Some(x), Some(y)) = (sc.num(), sc.num()) else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                let c1 = last_q.map(|p| pt(2.0 * cur.x - p.x, 2.0 * cur.y - p.y)).unwrap_or(cur);
                cur = abs(x, y, cur);
                sk.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: c1, point2: cur });
                last_q = Some(c1);
                last_c = None;
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot), Some(la), Some(sw), Some(x), Some(y)) =
                    (sc.num(), sc.num(), sc.num(), sc.flag(), sc.flag(), sc.num(), sc.num()) else { break };
                if !in_fig { sk.BeginFigure(cur, D2D1_FIGURE_BEGIN_FILLED); in_fig = true; }
                let end = abs(x, y, cur);
                svg_append_arc(&sk, cur, end, rx, ry, rot, la, sw);
                cur = end;
                last_c = None;
                last_q = None;
            }
            b'Z' => {
                if in_fig {
                    sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                    in_fig = false;
                }
                cur = sub_start;
                last_c = None;
                last_q = None;
            }
            _ => break,
        }
    }
    if in_fig { sk.EndFigure(D2D1_FIGURE_END_CLOSED); }
    sk.Close().ok()?;
    Some(g)
}

unsafe fn draw_svg_logo(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    key: &'static str,
    d: &str,
    vb_w: f32,
    vb_h: f32,
    even_odd: bool,
    r: RectF,
    c: Cor,
) -> bool {
    use std::cell::RefCell;
    thread_local! {
        static CACHE: RefCell<HashMap<&'static str, ID2D1PathGeometry>> = RefCell::new(HashMap::new());
    }
    let geom = CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(g) = map.get(key) {
            return Some(g.clone());
        }
        let g = svg_path_geometry(d, even_odd)?;
        map.insert(key, g.clone());
        Some(g)
    });
    let Some(g) = geom else { return false };
    let w = (r.right - r.left).max(1.0);
    let h = (r.bottom - r.top).max(1.0);
    let scale = (w / vb_w).min(h / vb_h);
    let dx = r.left + (w - vb_w * scale) * 0.5;
    let dy = r.top + (h - vb_h * scale) * 0.5;
    let xf = comum::windows::Foundation::Numerics::Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: dx,
        M32: dy,
    };
    let mut old = comum::windows::Foundation::Numerics::Matrix3x2::default();
    dc.GetTransform(&mut old);
    dc.SetTransform(&mat::mul(&xf, &old));
    br.SetColor(&tinta(&c));
    dc.FillGeometry(&g, br, None);
    dc.SetTransform(&old);
    true
}

unsafe fn draw_provider_logo(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, provider: &str) {
    // The run provider identifies the primary agent; model names can be shared by providers.
    let provider = provider.trim().to_ascii_lowercase().replace('_', "-");
    let drawn = if provider == "antigravity" || provider.starts_with("antigravity-") {
        draw_svg_logo(dc, br, "antigravity", ANTIGRAVITY_SVG, 24.0, 24.0, true, r, WHITE)
    } else if provider == "codex" || provider.starts_with("codex-") || matches!(provider.as_str(), "openai" | "openai-codex") {
        draw_svg_logo(dc, br, "codex", CODEX_SVG, 256.0, 260.0, false, r, WHITE)
    } else if matches!(provider.as_str(), "claudeagent" | "claude-agent" | "claude" | "claude-code" | "anthropic") {
        draw_svg_logo(dc, br, "claude", CLAUDE_SVG, 256.0, 257.0, false, r, hexcor(0xd97757, 1.0))
    } else if matches!(provider.as_str(), "opencode" | "open-code") {
        let a = draw_svg_logo(dc, br, "opencode_inner", OPENCODE_INNER_SVG, 32.0, 40.0, false, r, hexcor(0x4b4646, 1.0));
        let b = draw_svg_logo(dc, br, "opencode_frame", OPENCODE_FRAME_SVG, 32.0, 40.0, false, r, hexcor(0xf1ecec, 1.0));
        a && b
    } else if provider == "cursor" {
        draw_svg_logo(dc, br, "cursor", CURSOR_SVG, 466.73, 532.09, false, r, hexcor(0xedecec, 1.0))
    } else if matches!(provider.as_str(), "grok" | "xai" | "x-ai") {
        draw_svg_logo(dc, br, "grok", GROK_SVG, 24.0, 24.0, false, r, hexcor(0xf5f5f5, 1.0))
    } else { false };
    if !drawn {
        sym(dc, br, "sparkles", r, col(1.0, 1.0, 1.0, 0.90));
    }
}
fn provider_label(provider: &str) -> &'static str {
    let provider = provider.trim().to_ascii_lowercase().replace('_', "-");
    if provider == "antigravity" || provider.starts_with("antigravity-") { "Antigravity" }
    else if provider == "codex" || provider.starts_with("codex-") || matches!(provider.as_str(), "openai" | "openai-codex") { "Codex" }
    else if matches!(provider.as_str(), "claudeagent" | "claude-agent" | "claude" | "claude-code" | "anthropic") { "Claude" }
    else if matches!(provider.as_str(), "opencode" | "open-code") { "OpenCode" }
    else if provider == "cursor" { "Cursor" }
    else if matches!(provider.as_str(), "grok" | "xai" | "x-ai") { "Grok" }
    else { "" }
}

unsafe fn draw_t3_prompt(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let Some(p) = t3_active_prompt() else { return };
    let top_bar = if notch() { st.bar_pt } else { 28.0 };
    let (l, r) = (b.left + 14.0, b.right - 14.0);
    let cy_top = b.top + top_bar / 2.0;

    let prompt_root_id = if p.root_thread_id.is_empty() { &p.thread_id } else { &p.root_thread_id };
    let th = st.t3.threads.iter().find(|t| t.thread_id == *prompt_root_id);
    let (prov, elapsed) = th.map(|t| (t.provider.as_str(), t.elapsed.as_str())).unwrap_or(("", ""));
    draw_provider_logo(dc, br, around(l + 6.0, cy_top, 12.0, 12.0), prov);
    let top_lbl = if st.t3_sending.as_deref() == Some(p.request_id.as_str()) {
        tr_pick("Enviando…", "Sending…")
    } else if st.t3_reply_error.as_deref() == Some(p.request_id.as_str()) {
        tr_pick("No se envió. Vuelve a intentarlo.", "Not sent. Try again.")
    } else if p.kind == "approval" {
        tr_pick("Aprovação pendente", "Needs approval")
    } else {
        tr_pick("Pergunta do agente", "Needs input")
    };
    text(dc, br, &top_lbl, &fonte_painel(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l + 18.0, cy_top - 8.0, r - 76.0, cy_top + 8.0), ORANGE);
    if !elapsed.is_empty() {
        let mono = ui::format_face("Consolas", 11.0, DWRITE_FONT_WEIGHT_MEDIUM);
        let _ = mono.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
        text(dc, br, elapsed, &mono, rf(r - 76.0, cy_top - 8.0, r - 24.0, cy_top + 8.0), col(1.0, 1.0, 1.0, 0.72));
    }
    let close_r = around(r - 10.0, cy_top, 18.0, 18.0);
    if hover(HitId::T3PromptClose, 0) {
        chip(dc, br, close_r, 9.0, 1.0);
    }
    text(dc, br, "×", &f.sub_c, close_r, GRAY);
    add_hit(HitId::T3PromptClose, close_r, 0);

    let card = rf(l, b.top + top_bar + 4.0, r, b.bottom - 10.0);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.05)));
    dc.FillRoundedRectangle(&comum::rr(card, 14.0, 14.0), br);
    br.SetColor(&tinta(&col(ORANGE.r, ORANGE.g, ORANGE.b, 0.45)));
    dc.DrawRoundedRectangle(&comum::rr(rf(card.left + 0.5, card.top + 0.5, card.right - 0.5, card.bottom - 0.5), 14.0, 14.0), br, 1.0, None);

    let (cl, cr) = (card.left + 12.0, card.right - 12.0);
    let mut y = card.top + 8.0;
    text(dc, br, &p.header, &fonte_painel(10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(cl, y, cr, y + 14.0), ORANGE);
    y += 16.0;

    let tf_q = fonte_painel(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let _ = tf_q.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    let q_h = t3_measure_h(&p.question, &tf_q, cr - cl).clamp(18.0, 130.0);
    text(dc, br, &p.question, &tf_q, rf(cl, y, cr, y + q_h + 2.0), WHITE);
    y += q_h + 10.0;

    if p.kind == "approval" {
        let btns = [
            (tr_pick("Aprovar", "Approve"), 0, true),
            (tr_pick("Sempre", "Always"), 1, false),
            (tr_pick("Recusar", "Decline"), 2, false),
            (tr_pick("Cancelar", "Cancel"), 3, false),
        ];
        let gap = 6.0;
        let bw = ((cr - cl) - gap * 3.0) / 4.0;
        for (idx, (lbl, arg, emph)) in btns.iter().enumerate() {
            let bx = cl + idx as f32 * (bw + gap);
            let br_r = rf(bx, y, bx + bw, y + 28.0);
            let q = hover(HitId::T3PromptApprove, *arg);
            br.SetColor(&tinta(&if *emph {
                col(1.0, 1.0, 1.0, if q { 0.88 } else { 1.0 })
            } else {
                col(1.0, 1.0, 1.0, if q { 0.20 } else { 0.12 })
            }));
            dc.FillRoundedRectangle(&comum::rr(br_r, 14.0, 14.0), br);
            text(dc, br, lbl, &f.small_c, br_r, if *emph { hexcor(0x0a0a0c, 1.0) } else { WHITE });
            add_hit(HitId::T3PromptApprove, br_r, *arg);
        }
        return;
    }

    for (i, opt) in p.options.iter().take(4).enumerate() {
        let oh = if opt.description.is_empty() { 26.0 } else { 38.0 };
        let or_ = rf(cl, y, cr, y + oh);
        let q = hover(HitId::T3PromptOpt, i as i32);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if q { 0.14 } else { 0.07 })));
        dc.FillRoundedRectangle(&comum::rr(or_, 9.0, 9.0), br);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.35)));
        dc.DrawEllipse(&ell(pt(or_.left + 12.0, or_.top + 13.0), 4.5, 4.5), br, 1.1, None);
        text(dc, br, &opt.label, &fonte_painel(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(or_.left + 23.0, or_.top + 4.0, or_.right - 8.0, or_.top + 19.0), WHITE);
        if !opt.description.is_empty() {
            text(dc, br, &opt.description, &f.small, rf(or_.left + 23.0, or_.top + 19.0, or_.right - 8.0, or_.bottom - 3.0), GRAY);
        }
        add_hit(HitId::T3PromptOpt, or_, i as i32);
        y += oh + 5.0;
    }

    let send_w = 64.0;
    let inp_r = rf(cl, y, cr - send_w - 6.0, y + 28.0);
    let send_r = rf(cr - send_w, y, cr, y + 28.0);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if st.t3_reply_focus { 0.12 } else { 0.07 })));
    dc.FillRoundedRectangle(&comum::rr(inp_r, 9.0, 9.0), br);
    br.SetColor(&tinta(&if st.t3_reply_focus { ORANGE } else { col(1.0, 1.0, 1.0, 0.16) }));
    dc.DrawRoundedRectangle(&comum::rr(rf(inp_r.left + 0.5, inp_r.top + 0.5, inp_r.right - 0.5, inp_r.bottom - 0.5), 9.0, 9.0), br, 1.0, None);
    let shown = if st.t3_reply.is_empty() && !st.t3_reply_focus {
        tr_pick("Escrever resposta…", "Type a reply…")
    } else if st.t3_reply_focus && ((anim::now() / 500.0) as i64 % 2 == 0) {
        format!("{}|", st.t3_reply)
    } else {
        st.t3_reply.clone()
    };
    text(dc, br, &shown, &f.small, rf(inp_r.left + 9.0, inp_r.top + 6.0, inp_r.right - 8.0, inp_r.bottom - 4.0), if st.t3_reply.is_empty() && !st.t3_reply_focus { GRAY } else { WHITE });
    add_hit(HitId::T3PromptInput, inp_r, 0);

    let can_send = !st.t3_reply.trim().is_empty();
    let qs = hover(HitId::T3PromptSend, 0);
    br.SetColor(&tinta(&if can_send {
        col(ORANGE.r, ORANGE.g, ORANGE.b, if qs { 0.95 } else { 0.85 })
    } else {
        col(1.0, 1.0, 1.0, 0.10)
    }));
    dc.FillRoundedRectangle(&comum::rr(send_r, 9.0, 9.0), br);
    text(dc, br, &tr_pick("Enviar", "Send"), &f.small_c, send_r, if can_send { hexcor(0x0a0a0c, 1.0) } else { GRAY });
    add_hit(HitId::T3PromptSend, send_r, 0);
}
unsafe fn draw_t3_idle_strip(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, closed_box: RectF, left_x: f32, right_x: f32, cy: f32) {
    let st = s();
    let f = fonts();
    let amber = st.t3.pending_requests > 0;
    let c = if amber { ORANGE } else { col(0.22, 0.78, 0.98, 1.0) };
    let pulse = t3_pulse();

    let active_root = st.t3.threads.iter().find(|t| t.thread_id == st.t3.active_root_thread_id);
    let (prov, elapsed) = active_root.map(|t| (t.provider.as_str(), t.elapsed.as_str())).unwrap_or(("", ""));

    let ix = left_x + 2.0;
    draw_provider_logo(dc, br, around(ix + 6.0, cy, 12.0, 12.0), prov);
    let dot = pt(ix + 18.0, cy + 4.0);
    br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.35 * pulse)));
    dc.FillEllipse(&ell(dot, 3.6, 3.6), br);
    br.SetColor(&tinta(&c));
    dc.FillEllipse(&ell(dot, 2.2, 2.2), br);

    let state = if amber {
        tr_pick("Aprovação", "Approval")
    } else {
        tr_pick("Working", "Working")
    };
    let agent = provider_label(prov);
    let lbl = if agent.is_empty() { state.to_string() } else { format!("{agent} · {state}") };
    text(dc, br, &lbl, &fonte_painel(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(ix + 26.0, cy - 8.0, right_x - 48.0, cy + 8.0), col(1.0, 1.0, 1.0, 0.92));

    if !elapsed.is_empty() {
        let mono = ui::format_face("Consolas", 11.0, DWRITE_FONT_WEIGHT_MEDIUM);
        let _ = mono.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
        let _ = mono.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        text(dc, br, elapsed, &mono, rf(right_x - 52.0, cy - 8.0, right_x, cy + 8.0), col(1.0, 1.0, 1.0, 0.75));
    }
    let _ = f;
    add_hit(HitId::T3Wing, closed_box, 0);
}

fn t3_status_label(t: &t3code::ActiveThread) -> (String, Cor) {
    if t.pending_requests > 0 {
        let lbl = if t.pending_kind == "user_input" {
            notch_text("Pergunta", "Input", "Pregunta")
        } else {
            notch_text("Aprovação", "Approval", "Aprobación")
        };
        return (lbl, ORANGE);
    }
    if t.subagent_count > 0 {
        let lbl = if t.subagent_count == 1 {
            notch_text("1 subagente", "1 subagent", "1 subagente")
        } else {
            format!("{} {}", t.subagent_count, notch_text("subagentes", "subagents", "subagentes"))
        };
        return (lbl, col(0.35, 0.76, 1.0, 1.0));
    }
    let lbl = match t.run_status.as_str() {
        "queued" => notch_text("Na fila", "Queued", "En cola"),
        "preparing" | "starting" => notch_text("Iniciando", "Starting", "Iniciando"),
        "waiting" => notch_text("Aguardando", "Waiting", "Esperando"),
        _ => notch_text("Rodando", "Running", "En curso"),
    };
    (lbl, col(0.35, 0.76, 1.0, 1.0))
}
unsafe fn draw_t3_wing(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, closed_box: RectF, right_x: f32, cy: f32) {
    if !t3_active() {
        return;
    }
    let st = s();
    let f = fonts();
    let amber = st.t3.pending_requests > 0;
    let c = if amber { ORANGE } else { col(0.32, 0.74, 1.0, 1.0) };
    let w = 26.0f32;
    let rr_ = rf(right_x - w, cy - 7.5, right_x, cy + 7.5);
    br.SetColor(&tinta(&col(c.r, c.g, c.b, if amber { 0.24 } else { 0.18 })));
    dc.FillRoundedRectangle(&comum::rr(rr_, 7.5, 7.5), br);
    if amber {
        br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.55)));
        dc.DrawRoundedRectangle(&comum::rr(rr_, 7.5, 7.5), br, 0.8, None);
    }
    let pulse = t3_pulse();
    let dot = pt(rr_.left + 7.0, cy);
    br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.30 * pulse)));
    dc.FillEllipse(&ell(dot, 4.0 * (0.9 + 0.15 * pulse), 4.0 * (0.9 + 0.15 * pulse)), br);
    br.SetColor(&tinta(&c));
    dc.FillEllipse(&ell(dot, 2.2, 2.2), br);
    let cnt = t3_badge_count().min(99).to_string();
    text(dc, br, &cnt, &f.small_c, rf(rr_.left + 10.0, rr_.top, rr_.right - 2.0, rr_.bottom), if amber { ORANGE } else { WHITE });
    add_hit(HitId::T3Wing, rf(rr_.left - 2.0, closed_box.top, rr_.right + 2.0, closed_box.bottom), 0);
}
unsafe fn draw_t3(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 12.0, b.right - 12.0);
    let cyan = col(0.35, 0.76, 1.0, 1.0);
    let amber = st.t3.pending_requests > 0;
    let dot_c = if amber { ORANGE } else if t3_active() { cyan } else if st.t3.server_alive { GREEN } else { GRAY2 };
    let pulse = if t3_active() { t3_pulse() } else { 1.0 };
    let dc_pt = pt(l + 6.0, y0 + 9.0);
    if t3_active() {
        br.SetColor(&tinta(&col(dot_c.r, dot_c.g, dot_c.b, 0.30 * pulse)));
        dc.FillEllipse(&ell(dc_pt, 5.5, 5.5), br);
    }
    br.SetColor(&tinta(&dot_c));
    dc.FillEllipse(&ell(dc_pt, 3.0, 3.0), br);
    let hdr_sub = if st.t3.pending_requests > 0 {
        format!("T3 Code · {} {}", st.t3.pending_requests, tr_pick("pendente", "pending"))
    } else if t3_active() {
        format!("T3 Code · {} {}", t3_badge_count(), tr_pick("em curso", "active"))
    } else if st.t3.server_alive {
        format!("T3 Code · {}", tr_pick("Ocioso", "Idle"))
    } else {
        format!("T3 Code · {}", tr_pick("Inativo", "Offline"))
    };
    let open_btn = rf(r - 56.0, y0, r, y0 + 18.0);
    text(dc, br, &hdr_sub, &f.small, rf(l + 15.0, y0, open_btn.left - 6.0, y0 + 18.0), WHITE);
    chip(dc, br, open_btn, chip_r(18.0), if hover(HitId::T3Focus, -1) { 1.0 } else { 0.0 });
    text(dc, br, &tr_pick("Abrir", "Open"), &f.small_c, open_btn, WHITE);
    add_hit(HitId::T3Focus, open_btn, -1);

    if st.t3.threads.is_empty() {
        sym(dc, br, "bolt.fill", around((l + r) / 2.0, y0 + 48.0, 18.0, 20.0), GRAY2);
        text(
            dc,
            br,
            &tr_pick(
                if st.t3.server_alive { "Nenhuma tarefa ativa no T3 Code" } else { "T3 Code não está em execução" },
                if st.t3.server_alive { "No active T3 Code runs" } else { "T3 Code is not running" },
            ),
            &f.small_c,
            rf(l, y0 + 62.0, r, y0 + 80.0),
            GRAY,
        );
        return;
    }

    let mut y = y0 + 23.0;
    for (i, th) in st.t3.threads.iter().take(3).enumerate() {
        let rr_ = rf(l, y, r, y + 22.0);
        if hover(HitId::T3Thread, i as i32) {
            chip(dc, br, rr_, chip_r(22.0) * 0.8, 1.0);
        }
        let (badge, bc) = t3_status_label(th);
        br.SetColor(&tinta(&bc));
        dc.FillEllipse(&ell(pt(rr_.left + 8.0, (rr_.top + rr_.bottom) / 2.0), 2.8, 2.8), br);
        let label = if !th.project_name.is_empty() && !th.title.is_empty() && th.title != "T3 Code" {
            format!("{} · {}", th.project_name, th.title)
        } else {
            th.title.clone()
        };
        let br_rect = rf(rr_.right - 74.0, rr_.top + 2.0, rr_.right - 2.0, rr_.bottom - 2.0);
        text(dc, br, &label, &f.sub, rf(rr_.left + 16.0, rr_.top, br_rect.left - 6.0, rr_.bottom), WHITE);
        br.SetColor(&tinta(&col(bc.r, bc.g, bc.b, 0.16)));
        dc.FillRoundedRectangle(&comum::rr(br_rect, 6.0, 6.0), br);
        text(dc, br, &badge, &f.small_c, br_rect, bc);
        add_hit(HitId::T3Thread, rr_, i as i32);
        y += 24.0;
    }
}
unsafe fn draw_t3_grande(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    let st = s();
    let f = fonts();
    let (l, r) = (ca.left, ca.right);
    let mut y = ca.top + 2.0;

    if st.t3.threads.is_empty() {
        let box_ = rf(l, y, r, ca.bottom);
        cartao(dc, br, box_, 14.0, false);
        sym(dc, br, "bolt.fill", around((l + r) / 2.0, (y + ca.bottom) / 2.0 - 16.0, 26.0, 28.0), GRAY2);
        text(
            dc,
            br,
            &tr_pick(
                if st.t3.server_alive { "Nenhuma conversa ativa no momento" } else { "Inicie o T3 Code para acompanhar os agentes aqui" },
                if st.t3.server_alive { "No active agents right now" } else { "Launch T3 Code to monitor active agents here" },
            ),
            &f.sub_c,
            rf(l + 20.0, (y + ca.bottom) / 2.0 + 4.0, r - 20.0, (y + ca.bottom) / 2.0 + 24.0),
            GRAY,
        );
        return;
    }

    if st.t3.threads.len() > 1 {
        let cols = st.t3.threads.len().min(3);
        let gap = 8.0;
        let cw = ((r - l) - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = 64.0;
        let sel = st.t3_sel.min(st.t3.threads.len() - 1);
        let count = if notch() { st.t3.threads.len() } else { cols };
        for (i, th) in st.t3.threads.iter().take(count).enumerate() {
            let x0 = l + (i % cols) as f32 * (cw + gap);
            let y0 = y + (i / cols) as f32 * (ch + gap);
            let card = rf(x0, y0, x0 + cw, y0 + ch);
            let is_sel = i == sel;
            let q = hover(HitId::T3Thread, 100 + i as i32);
            let (badge, bc) = t3_status_label(th);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if is_sel { 0.14 } else if q { 0.09 } else { 0.05 })));
            dc.FillRoundedRectangle(&comum::rr(card, 11.0, 11.0), br);
            let stroke = if th.pending_requests > 0 {
                col(ORANGE.r, ORANGE.g, ORANGE.b, if is_sel { 0.95 } else { 0.45 })
            } else {
                col(1.0, 1.0, 1.0, if is_sel { 0.45 } else { 0.08 })
            };
            br.SetColor(&tinta(&stroke));
            dc.DrawRoundedRectangle(&comum::rr(rf(card.left + 0.5, card.top + 0.5, card.right - 0.5, card.bottom - 0.5), 11.0, 11.0), br, if is_sel { 1.4 } else { 0.9 }, None);

            let top_lbl = if !th.model.is_empty() { th.model.as_str() } else { th.project_name.as_str() };
            text(dc, br, top_lbl, &fonte_painel(9.5, DWRITE_FONT_WEIGHT_MEDIUM), rf(card.left + 9.0, card.top + 6.0, card.right - 9.0, card.top + 19.0), col(1.0, 1.0, 1.0, 0.58));
            text(dc, br, &th.title, &fonte_painel(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(card.left + 9.0, card.top + 20.0, card.right - 9.0, card.top + 43.0), if is_sel { WHITE } else { col(1.0, 1.0, 1.0, 0.82) });
            br.SetColor(&tinta(&bc));
            dc.FillEllipse(&ell(pt(card.left + 12.0, card.bottom - 11.0), 2.6, 2.6), br);
            let foot = if !th.elapsed.is_empty() { format!("{badge} · {}", th.elapsed) } else { badge };
            text(dc, br, &foot, &fonte_painel(9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(card.left + 19.0, card.bottom - 18.0, card.right - 8.0, card.bottom - 4.0), bc);
            add_hit(HitId::T3Thread, card, 100 + i as i32);
        }
        y += ((count + cols - 1) / cols) as f32 * (ch + 8.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.08)));
        dc.FillRectangle(&rf(l, y, r, y + 1.0), br);
        y += 8.0;
    }

    let sel = st.t3_sel.min(st.t3.threads.len() - 1);
    let th = &st.t3.threads[sel];
    let (badge, bc) = t3_status_label(th);

    let btn = rf(r - 58.0, y + 4.0, r, y + 26.0);
    let pill_w = (largura_texto(&badge, &f.small_c) + 18.0).clamp(68.0, 122.0);
    let pill = rf(btn.left - 8.0 - pill_w, y + 4.0, btn.left - 8.0, y + 26.0);
    br.SetColor(&tinta(&col(bc.r, bc.g, bc.b, 0.18)));
    dc.FillRoundedRectangle(&comum::rr(pill, 11.0, 11.0), br);
    text(dc, br, &badge, &f.small_c, pill, bc);
    chip(dc, br, btn, 11.0, if hover(HitId::T3Focus, -1) { 1.0 } else { 0.0 });
    text(dc, br, &notch_text("Abrir", "Open", "Abrir"), &f.small_c, btn, WHITE);
    add_hit(HitId::T3Focus, btn, -1);

    let proj = if th.project_name.is_empty() { "T3 CODE".to_string() } else { th.project_name.to_uppercase() };
    text(dc, br, &proj, &fonte_painel(9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l, y, pill.left - 8.0, y + 13.0), col(1.0, 1.0, 1.0, 0.42));
    text(dc, br, &th.title, &fonte_painel(16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l, y + 13.0, pill.left - 8.0, y + 45.0), WHITE);
    y += 49.0;

    draw_t3_views(dc, br, ca, y, sel);
    return;
}
unsafe fn draw_t3_views(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF, mut y: f32, sel: usize) {
    let st = s();
    let f = fonts();
    let th = &st.t3.threads[sel];
    let (l, r) = (ca.left, ca.right);
    let provider = if th.model.is_empty() { th.provider.as_str() } else { th.model.as_str() };
    draw_provider_logo(dc, br, around(l + 6.0, y + 8.0, 12.0, 12.0), &th.provider);
    text(dc, br, provider, &fonte_painel(11.5, DWRITE_FONT_WEIGHT_MEDIUM), rf(l + 18.0, y, r - 70.0, y + 17.0), col(1.0, 1.0, 1.0, 0.78));
    let time = if !th.elapsed.is_empty() { th.elapsed.as_str() } else { th.started_hhmm.as_str() };
    text(dc, br, time, &fonte_painel(10.5, DWRITE_FONT_WEIGHT_MEDIUM), rf(r - 66.0, y, r, y + 17.0), GRAY);
    y += 22.0;

    let tabs = [notch_text("Resumo", "Summary", "Resumen"), notch_text("Atividade", "Activity", "Actividad"), notch_text("Plano", "Plan", "Plan")];
    let tab_gap = 6.0;
    let tab_w = ((r - l - tab_gap * 2.0) / 3.0).max(44.0);
    for (i, label) in tabs.iter().enumerate() {
        let rect = rf(l + i as f32 * (tab_w + tab_gap), y, l + i as f32 * (tab_w + tab_gap) + tab_w, y + 25.0);
        let active = st.t3_view == i;
        let hot = hover(HitId::T3View, i as i32);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if active { 0.16 } else if hot { 0.10 } else { 0.045 })));
        dc.FillRoundedRectangle(&comum::rr(rect, 7.0, 7.0), br);
        text(dc, br, label, &f.small_c, rect, if active { WHITE } else { GRAY });
        add_hit(HitId::T3View, rect, i as i32);
    }
    y += 31.0;
    match st.t3_view {
        1 => {
            let count = th.activity_feed.len();
            let rows = 3usize;
            let last = count.saturating_sub(rows);
            st.t3_activity_scroll = st.t3_activity_scroll.min(last);
            let start = st.t3_activity_scroll;
            let end = (start + rows).min(count);
            let page_right = if count > rows { r - 48.0 } else { r };
            text(dc, br, &format!("{} · {}", notch_text("Atividade recente", "Recent activity", "Actividad reciente"), count), &fonte_painel(10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l, y, page_right, y + 16.0), GRAY);
            if count > rows {
                draw_t3_activity_pager(dc, br, rf(r - 44.0, y - 2.0, r, y + 19.0), start > 0, end < count);
            }
            y += 19.0;
            for idx in start..end {
                let e = &th.activity_feed[idx];
                let row = rf(l, y, r, y + 25.0);
                let selected = st.t3_activity_selected == Some(idx);
                let hot = hover(HitId::T3ActivityRow, idx as i32);
                if selected || hot {
                    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if selected { 0.13 } else { 0.07 })));
                    dc.FillRoundedRectangle(&comum::rr(row, 6.0, 6.0), br);
                }
                let icon = match e.kind.as_str() { "command" => "terminal", "fileChange" => "pencil", "search" => "magnifyingglass", _ => "wrench" };
                sym(dc, br, icon, around(l + 10.0, y + 12.0, 12.0, 12.0), if e.running { col(0.22, 0.78, 0.98, 1.0) } else { GRAY });
                text(dc, br, &e.verb, &fonte_painel(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l + 22.0, y + 1.0, l + 106.0, y + 24.0), WHITE);
                text(dc, br, &e.detail, &fonte_painel(10.0, DWRITE_FONT_WEIGHT_NORMAL), rf(l + 110.0, y + 1.0, r - 5.0, y + 24.0), col(1.0, 1.0, 1.0, 0.68));
                add_hit(HitId::T3ActivityRow, row, idx as i32);
                y += 27.0;
            }
            if let Some(idx) = st.t3_activity_selected.filter(|i| *i < count) {
                let e = &th.activity_feed[idx];
                let detail = format!("{}\n{}", e.verb, e.detail);
                text(dc, br, &detail, &fonte_painel(10.5, DWRITE_FONT_WEIGHT_NORMAL), rf(l, y, r - 86.0, (y + 42.0).min(ca.bottom)), WHITE);
                let b = rf(r - 82.0, y, r, y + 24.0);
                chip(dc, br, b, 7.0, if hover(HitId::T3CopyDetail, 0) { 1.0 } else { 0.0 });
                text(dc, br, &notch_text("Copiar", "Copy", "Copiar"), &f.small_c, b, WHITE);
                add_hit(HitId::T3CopyDetail, b, 0);
            }
        }
        2 => {
            if th.plan_steps.is_empty() {
                text(dc, br, &notch_text("Nenhum plano disponível para esta conversa.", "No plan is available for this thread.", "Este hilo no tiene un plan disponible."), &fonte_painel(11.0, DWRITE_FONT_WEIGHT_NORMAL), rf(l, y, r, y + 36.0), GRAY);
                return;
            }
            let total = th.plan_total.max(th.plan_steps.len());
            let done = th.plan_done.min(total);
            text(dc, br, &format!("{} / {} {}", done, total, notch_text("tarefas", "tasks", "tareas")), &fonte_painel(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l, y, r, y + 16.0), GRAY);
            y += 19.0;
            let track = rf(l, y, r, y + 3.0);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.13)));
            dc.FillRoundedRectangle(&comum::rr(track, 2.0, 2.0), br);
            if total > 0 {
                br.SetColor(&tinta(&col(0.22, 0.78, 0.98, 1.0)));
                dc.FillRoundedRectangle(&comum::rr(rf(l, y, l + (r-l) * done as f32 / total as f32, y + 3.0), 2.0, 2.0), br);
            }
            y += 8.0;
            let rows = 3usize;
            st.t3_task_rows = rows;
            let last = th.plan_steps.len().saturating_sub(rows);
            st.t3_task_scroll = st.t3_task_scroll.min(last);
            let start = st.t3_task_scroll;
            let end = (start + rows).min(th.plan_steps.len());
            for idx in start..end {
                let step = &th.plan_steps[idx];
                let row = rf(l, y, r, y + 24.0);
                let active = step.status == "in_progress";
                if active || st.t3_task_selected == Some(idx) {
                    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if active { 0.12 } else { 0.07 })));
                    dc.FillRoundedRectangle(&comum::rr(row, 6.0, 6.0), br);
                }
                let marker = if step.status == "completed" { "checkmark.circle.fill" } else if active { "circle.inset.filled" } else { "circle" };
                sym(dc, br, marker, around(l + 11.0, y + 12.0, 13.0, 13.0), if active { col(0.22, 0.78, 0.98, 1.0) } else if step.status == "completed" { col(0.35, 0.82, 0.48, 1.0) } else { GRAY });
                text(dc, br, &step.text, &fonte_painel(11.0, if active { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL }), rf(l + 25.0, y, r - 4.0, y + 24.0), if step.status == "completed" { GRAY } else { WHITE });
                add_hit(HitId::T3TaskRow, row, idx as i32);
                y += 26.0;
            }
            if th.plan_steps.len() > rows {
                draw_t3_task_pager(dc, br, rf(r - 46.0, y - 105.0, r, y - 84.0), start > 0, end < th.plan_steps.len());
            }
            let current = st.t3_task_selected.and_then(|i| th.plan_steps.get(i)).or_else(|| th.plan_steps.iter().find(|step| step.status == "in_progress"));
            if let Some(step) = current {
                let detail = step.text.clone();
                text(dc, br, &detail, &fonte_painel(10.5, DWRITE_FONT_WEIGHT_NORMAL), rf(l, y, r - 90.0, (y + 34.0).min(ca.bottom)), WHITE);
                let copy = rf(r - 84.0, y, r, y + 24.0);
                chip(dc, br, copy, 7.0, if hover(HitId::T3CopyDetail, 1) { 1.0 } else { 0.0 });
                text(dc, br, &notch_text("Copiar", "Copy", "Copiar"), &f.small_c, copy, WHITE);
                add_hit(HitId::T3CopyDetail, copy, 1);
            }
            let current_btn = rf(l, ca.bottom - 26.0, r, ca.bottom - 2.0);
            if let Some((idx, _)) = th.plan_steps.iter().enumerate().find(|(_, step)| step.status == "in_progress") {
                let hot = hover(HitId::T3CurrentStep, idx as i32);
                br.SetColor(&tinta(&col(0.22, 0.78, 0.98, if hot { 0.23 } else { 0.13 })));
                dc.FillRoundedRectangle(&comum::rr(current_btn, 7.0, 7.0), br);
                text(dc, br, &notch_text("Voltar à etapa atual", "Return to current step", "Volver al paso actual"), &f.small_c, current_btn, WHITE);
                add_hit(HitId::T3CurrentStep, current_btn, idx as i32);
            }
        }
        _ => {
            if !th.current_step.is_empty() || !th.plan_steps.is_empty() {
                let progress = format!("{} / {} {}", th.plan_done, th.plan_total.max(th.plan_steps.len()), notch_text("tarefas", "tasks", "tareas"));
                text(dc, br, &progress, &fonte_painel(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l, y, r, y + 17.0), GRAY);
                y += 19.0;
                let total = th.plan_total.max(th.plan_steps.len()).max(1);
                let track = rf(l, y, r, y + 3.0);
                br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.13)));
                dc.FillRoundedRectangle(&comum::rr(track, 2.0, 2.0), br);
                br.SetColor(&tinta(&col(0.22, 0.78, 0.98, 1.0)));
                dc.FillRoundedRectangle(&comum::rr(rf(l, y, l + (r-l) * th.plan_done.min(total) as f32 / total as f32, y + 3.0), 2.0, 2.0), br);
                y += 9.0;
            }
            let step = if !th.current_step.is_empty() { th.current_step.clone() } else { notch_text("Nenhuma etapa em curso", "No current step", "Sin pasos en curso") };
            text(dc, br, &step, &fonte_painel(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l, y, r, y + 34.0), WHITE);
            y += 38.0;
            let activity = th.activity_feed.last().map(|e| format!("{}  {}", e.verb, e.detail)).unwrap_or_else(|| th.activity.clone());
            if !activity.is_empty() {
                text(dc, br, &activity, &fonte_painel(11.0, DWRITE_FONT_WEIGHT_NORMAL), rf(l, y, r, (y + 38.0).min(ca.bottom)), col(1.0, 1.0, 1.0, 0.72));
            }
            if !th.activity_feed.is_empty() {
                let b = rf(r - 80.0, ca.bottom - 25.0, r, ca.bottom - 2.0);
                chip(dc, br, b, 7.0, if hover(HitId::T3CopyDetail, 2) { 1.0 } else { 0.0 });
                text(dc, br, &notch_text("Copiar", "Copy", "Copiar"), &f.small_c, b, WHITE);
                add_hit(HitId::T3CopyDetail, b, 2);
            }
        }
    }
}
unsafe fn draw_t3_task_pager(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, can_back: bool, can_forward: bool) {
    let mid = (r.left + r.right) * 0.5;
    for (arg, enabled, cx, name) in [
        (-1, can_back, (r.left + mid) * 0.5, "chevron.left"),
        (1, can_forward, (mid + r.right) * 0.5, "chevron.right"),
    ] {
        let button = around(cx, (r.top + r.bottom) * 0.5, 20.0, 20.0);
        let hot = enabled && hover(HitId::T3TaskPage, arg);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hot { 0.18 } else if enabled { 0.08 } else { 0.025 })));
        dc.FillRoundedRectangle(&comum::rr(button, 6.0, 6.0), br);
        let color = if enabled { WHITE } else { col(1.0, 1.0, 1.0, 0.22) };
        sym(dc, br, name, around(cx, (r.top + r.bottom) * 0.5, 9.0, 9.0), color);
        if enabled {
            add_hit(HitId::T3TaskPage, button, arg);
        }
    }
}
unsafe fn draw_t3_activity_pager(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, can_back: bool, can_forward: bool) {
    let mid = (r.left + r.right) * 0.5;
    for (arg, enabled, cx, name) in [(-1, can_back, (r.left + mid) * 0.5, "chevron.left"), (1, can_forward, (mid + r.right) * 0.5, "chevron.right")] {
        let button = around(cx, (r.top + r.bottom) * 0.5, 20.0, 20.0);
        let hot = enabled && hover(HitId::T3ActivityPage, arg);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hot { 0.18 } else if enabled { 0.08 } else { 0.025 })));
        dc.FillRoundedRectangle(&comum::rr(button, 6.0, 6.0), br);
        sym(dc, br, name, around(cx, (r.top + r.bottom) * 0.5, 9.0, 9.0), if enabled { WHITE } else { col(1.0, 1.0, 1.0, 0.22) });
        if enabled { add_hit(HitId::T3ActivityPage, button, arg); }
    }
}
unsafe fn draw_t3_inicio_card(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    if !t3_active() {
        return;
    }
    let st = s();
    let f = fonts();
    let card = rf(ca.right - 246.0, ca.top + 2.0, ca.right, ca.top + 72.0);
    let q = hover(HitId::T3Thread, 0);
    let amber = st.t3.pending_requests > 0;
    let c = if amber { ORANGE } else { col(0.35, 0.76, 1.0, 1.0) };
    br.SetColor(&tinta(&col(0.08, 0.09, 0.12, if q { 0.98 } else { 0.94 })));
    dc.FillRoundedRectangle(&comum::rr(card, 13.0, 13.0), br);
    br.SetColor(&tinta(&col(c.r, c.g, c.b, if amber || q { 0.55 } else { 0.25 })));
    dc.DrawRoundedRectangle(&comum::rr(card, 13.0, 13.0), br, 1.0, None);

    let dot = pt(card.left + 14.0, card.top + 16.0);
    br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.28 * t3_pulse())));
    dc.FillEllipse(&ell(dot, 5.5, 5.5), br);
    br.SetColor(&tinta(&c));
    dc.FillEllipse(&ell(dot, 2.8, 2.8), br);

    let badge = if amber {
        format!("{} {}", st.t3.pending_requests, tr_pick("pendente", "pending"))
    } else {
        format!("{} {}", t3_badge_count(), tr_pick("em curso", "active"))
    };
    let br_rect = rf(card.right - 78.0, card.top + 8.0, card.right - 8.0, card.top + 24.0);
    text(dc, br, "T3 Code", &f.title, rf(card.left + 24.0, card.top + 7.0, br_rect.left - 4.0, card.top + 25.0), WHITE);
    br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.18)));
    dc.FillRoundedRectangle(&comum::rr(br_rect, 8.0, 8.0), br);
    text(dc, br, &badge, &f.small_c, br_rect, c);

    if let Some(th) = st.t3.threads.first() {
        let line1 = if !th.project_name.is_empty() && th.title != "T3 Code" {
            format!("{} · {}", th.project_name, th.title)
        } else {
            th.title.clone()
        };
        text(dc, br, &line1, &f.sub, rf(card.left + 12.0, card.top + 29.0, card.right - 10.0, card.top + 46.0), WHITE);
        let (sl, sc_) = t3_status_label(th);
        let extra = if st.t3.threads.len() > 1 {
            format!("{sl} · +{} {}", st.t3.threads.len() - 1, tr_pick("mais", "more"))
        } else {
            sl
        };
        text(dc, br, &extra, &f.small, rf(card.left + 12.0, card.top + 47.0, card.right - 10.0, card.bottom - 5.0), sc_);
    }
    add_hit(HitId::T3Thread, card, 0);
}
unsafe fn draw_stats(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let st = s();
    let f = fonts();
    let (l, r, gap) = (b.left + 10.0, b.right - 10.0, 6.0);
    let cw = (r - l - 2.0 * gap) / 3.0;
    let net_max = st.st.net.iter().fold(50e3f32, |a, v| a.max(*v)) * 1.1;
    let cs = [
        ("CPU", format!("{}%", (st.st.cpu_now * 100.0).round()), &st.st.cpu, 1.0, col(0.35, 0.65, 1.0, 1.0)),
        ("Memória", format!("{}%", (st.st.mem_now * 100.0).round()), &st.st.mem, 1.0, GREEN),
        ("Rede", format!("↓ {}", rate(st.st.down)), &st.st.net, net_max, ORANGE),
    ];
    for (i, (name, val, d, mx, c)) in cs.iter().enumerate() {
        let x = l + i as f32 * (cw + gap);
        let rr_ = rf(x, y0 + 2.0, x + cw, y0 + BODY_H - 12.0);
        chip(dc, br, rr_, match st.theme {
            Theme::Leopard => 6.0,
            Theme::Golden => 16.0,
            _ => 12.0,
        }, 0.0);
        text(dc, br, &tr(name), &f.small, rf(rr_.left + 9.0, rr_.top + 6.0, rr_.right - 6.0, rr_.top + 20.0), GRAY);
        text(dc, br, val, if i == 2 { &f.sub } else { &f.val }, rf(rr_.left + 9.0, rr_.top + 20.0, rr_.right - 6.0, rr_.top + 42.0), WHITE);
        if i == 2 {
            text(dc, br, &format!("↑ {}", rate(st.st.up)), &f.small, rf(rr_.left + 9.0, rr_.top + 36.0, rr_.right - 6.0, rr_.top + 50.0), GRAY);
        }
        spark(dc, br, d, rf(rr_.left + 8.0, rr_.top + 54.0, rr_.right - 8.0, rr_.bottom - 8.0), *mx, *c);
    }
}

/// t = ms desde a troca de modo (aparecer: o cabeçalho primeiro, o corpo logo depois, descendo um tiquinho)
/// a IA: a bolinha (vermelha ouvindo, na cor de destaque pensando/respondendo), o que ouviu, barrinhas ou pontinhos e o X;
/// respondendo, a resposta embaixo em várias linhas
/// o mascote (ajuste ilha_mascote, pedido de 01/12/2026; desenho próprio do WacOS): um bichinho em forma de feijão na cor
/// de destaque, com um broto de duas folhas, braços curtinhos, olhos que piscam e olham em volta e uma boca que mexe com a
/// voz. Humor (a fase da IA) e adereço (o que ela acabou de fazer) se combinam — o mesmo do C++ (ilha.cpp, DrawMascote):
/// parado com cenas (olha, acena, espreguiça, pula, boceja), ouvindo com a mão na orelha, pensando com bolhas, falando com
/// gestos; lupa varrendo, relógio contando, prancheta com vistos, sino, caderno, fones e notas, brilhos, chama, alto-falante,
/// folhinha de calendário, engrenagem e confete.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Humor {
    Parado,
    Ouvindo,
    Pensando,
    Falando,
    Erro,
    Feliz,
    Rindo,
    Carinho,
    Surpreso,
    Bravo,
    Dormindo,
}
// o visual do mascote (Personalizar, no painel, ou Ajustes): cor do corpo, olhos, acessório e personagem
const MASC_COR: [&str; 9] = ["destaque", "azul", "verde", "rosa", "laranja", "roxo", "amarelo", "branco", "grafite"];
const MASC_OLHOS: [&str; 5] = ["redondos", "ovais", "pixel", "grandes", "tracinho"];
const MASC_ACESS: [&str; 13] = ["broto", "nenhum", "festa", "coroa", "fones", "laco", "gorro", "bone", "oculos", "aureola", "chifrinhos", "flor", "natal"];
const MASC_OLHOS_NOME: [&str; 5] = ["Redondos", "Ovais", "Pixel", "Grandões", "Tracinho"];
const MASC_ACESS_NOME: [&str; 13] = ["Broto", "Nenhum", "Chapéu de festa", "Coroa", "Fones", "Laço", "Gorro", "Boné", "Óculos", "Auréola", "Chifrinhos", "Florzinha", "Gorro de Natal"];
// o personagem (pedido de 01/12/2026: "um futurista parecendo o Jarvis, um gatinho, um cachorro, crocodilo, peixe...")
const MASC_TIPO: [&str; 10] = ["feijao", "jarvis", "gato", "cachorro", "coelho", "panda", "raposa", "crocodilo", "peixe", "sapo"];
const MASC_TIPO_NOME: [&str; 10] = ["Feijãozinho", "Robô (Jarvis)", "Gato", "Cachorro", "Coelho", "Panda", "Raposa", "Crocodilo", "Peixe", "Sapo"];
const MT_FEIJAO: usize = 0;
const MT_JARVIS: usize = 1;
const MT_GATO: usize = 2;
const MT_CACHORRO: usize = 3;
const MT_COELHO: usize = 4;
const MT_PANDA: usize = 5;
const MT_RAPOSA: usize = 6;
const MT_CROCODILO: usize = 7;
const MT_PEIXE: usize = 8;
const MT_SAPO: usize = 9;
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Adereco {
    #[default]
    Nada,
    Lupa,
    Relogio,
    Prancheta,
    Sino,
    Caderno,
    Musica,
    Abrir,
    Fogo,
    Volume,
    Calendario,
    Pc,
    Festa,
    Aponta,
    /// digitando num tecladinho (o painel: a pessoa escreve ou a resposta chega)
    Teclado,
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Cena {
    #[default]
    Nada,
    Olha,
    Acena,
    Estica,
    Pula,
    Boceja,
}
const CENA_MS: f64 = 1800.0;
fn redondo() -> Option<ID2D1StrokeStyle> {
    static SS: Global<Option<ID2D1StrokeStyle>> = Global::new(None);
    let g = SS.get();
    if g.is_none() {
        *g = unsafe { ui::d2d().CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None).ok() };
    }
    g.clone()
}
/// a curva de uma boca/arco como tracinhos: de p0 a p2 passando perto de p1
unsafe fn curva(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, p0: Ponto, p1: Ponto, p2: Ponto, esp: f32) {
    let q = |u: f32| pt((1.0 - u) * (1.0 - u) * p0.x + 2.0 * (1.0 - u) * u * p1.x + u * u * p2.x, (1.0 - u) * (1.0 - u) * p0.y + 2.0 * (1.0 - u) * u * p1.y + u * u * p2.y);
    let rd = redondo();
    for i in 0..6 {
        dc.DrawLine(q(i as f32 / 6.0), q((i + 1) as f32 / 6.0), br, esp, rd.as_ref());
    }
}
/// a cor do corpo do mascote (Personalizar): a natural do bicho (ou a de destaque no feijão) ou uma da paleta
fn masc_cor() -> Cor {
    const P: [Cor; 9] = [col(0.0, 0.0, 0.0, 0.0), col(0.32, 0.58, 1.0, 1.0), col(0.3, 0.8, 0.45, 1.0), col(1.0, 0.5, 0.7, 1.0), col(1.0, 0.58, 0.22, 1.0), col(0.62, 0.45, 1.0, 1.0), col(1.0, 0.83, 0.28, 1.0), col(0.94, 0.94, 0.96, 1.0), col(0.36, 0.37, 0.42, 1.0)];
    const NATURAL: [Cor; 10] = [col(0.0, 0.0, 0.0, 0.0), col(0.20, 0.22, 0.28, 1.0), col(0.98, 0.62, 0.30, 1.0), col(0.80, 0.58, 0.38, 1.0), col(0.93, 0.90, 0.93, 1.0), col(0.96, 0.96, 0.96, 1.0), col(0.98, 0.50, 0.18, 1.0), col(0.36, 0.70, 0.36, 1.0), col(0.30, 0.62, 1.0, 1.0), col(0.45, 0.80, 0.35, 1.0)];
    let a = ia();
    if a.m_cor == 0 || a.m_cor >= P.len() {
        if a.m_tipo > 0 && a.m_tipo < NATURAL.len() {
            return NATURAL[a.m_tipo];
        }
        let x = ui::accent();
        return col(x.r, x.g, x.b, 1.0);
    }
    P[a.m_cor]
}
/// um polígono cheio (chapéus, chifrinhos, laço, orelhas)
unsafe fn poligono(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, p: &[Ponto]) {
    if p.len() < 3 {
        return;
    }
    let Ok(g) = ui::d2d().CreatePathGeometry() else { return };
    let Ok(sk) = g.Open() else { return };
    sk.BeginFigure(p[0], D2D1_FIGURE_BEGIN_FILLED);
    for q in &p[1..] {
        sk.AddLine(*q);
    }
    sk.EndFigure(D2D1_FIGURE_END_CLOSED);
    if sk.Close().is_ok() {
        dc.FillGeometry(&g, br, None);
    }
}
unsafe fn coracao(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, r: f32, cor: Cor) {
    br.SetColor(&tinta(&cor));
    dc.FillEllipse(&ell(pt(c.x - r * 0.5, c.y - r * 0.2), r * 0.55, r * 0.55), br);
    dc.FillEllipse(&ell(pt(c.x + r * 0.5, c.y - r * 0.2), r * 0.55, r * 0.55), br);
    poligono(dc, br, &[pt(c.x - r * 1.02, c.y - r * 0.05), pt(c.x + r * 1.02, c.y - r * 0.05), pt(c.x, c.y + r)]);
}
/// gira o que `f` desenha em volta de `o` (graus)
unsafe fn girado(dc: &ID2D1DeviceContext, graus: f32, o: Ponto, f: impl FnOnce()) {
    let mut old = Default::default();
    dc.GetTransform(&mut old);
    dc.SetTransform(&mat::mul(&mat::rot(graus, o.x, o.y), &old));
    f();
    dc.SetTransform(&old);
}
/// o acessório na cabeça (Personalizar): chapéu de festa, coroa, laço, gorro, boné, auréola, chifrinhos, flor, gorro de
/// Natal (o broto, os fones e os óculos ficam no próprio draw_mascote)
unsafe fn draw_acessorio(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, s_: f32, corpo: RectF, w: f32, h: f32, t: f32) {
    let tt = corpo.top;
    let rd = redondo();
    let cupula = |cor: Cor, ate: f32| {
        // o alto da cabeça coberto (gorro, boné): o corpo recortado até `ate`
        dc.PushAxisAlignedClip(&rf(corpo.left - s_, tt - s_, corpo.right + s_, tt + h * ate), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        br.SetColor(&tinta(&cor));
        let rr = h * 0.48;
        dc.FillRoundedRectangle(&comum::rr(rf(corpo.left - s_ * 0.02, tt - s_ * 0.05, corpo.right + s_ * 0.02, corpo.bottom), rr, rr), br);
        dc.PopAxisAlignedClip();
    };
    match ia().m_acess {
        2 => {
            // chapéu de festa
            let a = pt(c.x + w * 0.06, tt - s_ * 0.40);
            br.SetColor(&tinta(&col(0.33, 0.72, 1.0, 1.0)));
            poligono(dc, br, &[pt(c.x - w * 0.2, tt + h * 0.08), pt(c.x + w * 0.22, tt + h * 0.08), a]);
            br.SetColor(&tinta(&col(1.0, 0.4, 0.55, 1.0)));
            dc.DrawLine(pt(c.x - w * 0.12, tt - s_ * 0.02), pt(c.x + w * 0.16, tt - s_ * 0.06), br, (s_ * 0.04).max(1.0), rd.as_ref());
            dc.DrawLine(pt(c.x - w * 0.03, tt - s_ * 0.2), pt(c.x + w * 0.11, tt - s_ * 0.22), br, (s_ * 0.04).max(1.0), rd.as_ref());
            br.SetColor(&tinta(&col(1.0, 0.85, 0.25, 1.0)));
            dc.FillEllipse(&ell(a, s_ * 0.06, s_ * 0.06), br);
        }
        3 => {
            // coroa
            let (y0, y1, x0, x1) = (tt + h * 0.06, tt - s_ * 0.1, c.x - w * 0.24, c.x + w * 0.24);
            br.SetColor(&tinta(&col(1.0, 0.78, 0.15, 1.0)));
            poligono(dc, br, &[pt(x0, y0), pt(x0, y1), pt(x0 + (x1 - x0) * 0.25, tt - s_ * 0.01), pt(c.x, y1 - s_ * 0.06), pt(x0 + (x1 - x0) * 0.75, tt - s_ * 0.01), pt(x1, y1), pt(x1, y0)]);
            br.SetColor(&tinta(&col(1.0, 0.3, 0.35, 1.0)));
            dc.FillEllipse(&ell(pt(c.x, tt + s_ * 0.01), s_ * 0.035, s_ * 0.035), br);
        }
        5 => {
            // laço
            let o = pt(c.x + w * 0.26, tt + h * 0.06);
            br.SetColor(&tinta(&col(1.0, 0.4, 0.6, 1.0)));
            poligono(dc, br, &[o, pt(o.x - s_ * 0.14, o.y - s_ * 0.09), pt(o.x - s_ * 0.14, o.y + s_ * 0.09)]);
            poligono(dc, br, &[o, pt(o.x + s_ * 0.14, o.y - s_ * 0.09), pt(o.x + s_ * 0.14, o.y + s_ * 0.09)]);
            br.SetColor(&tinta(&col(0.85, 0.25, 0.45, 1.0)));
            dc.FillEllipse(&ell(o, s_ * 0.04, s_ * 0.04), br);
        }
        6 => {
            // gorro
            cupula(col(0.3, 0.5, 0.95, 1.0), 0.26);
            br.SetColor(&tinta(&col(0.22, 0.38, 0.8, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(rf(corpo.left + w * 0.02, tt + h * 0.18, corpo.right - w * 0.02, tt + h * 0.3), s_ * 0.04, s_ * 0.04), br);
            br.SetColor(&tinta(&col(0.95, 0.95, 1.0, 1.0)));
            dc.FillEllipse(&ell(pt(c.x, tt - s_ * 0.06), s_ * 0.07, s_ * 0.07), br);
        }
        7 => {
            // boné
            cupula(col(0.9, 0.25, 0.25, 1.0), 0.24);
            br.SetColor(&tinta(&col(0.75, 0.18, 0.18, 1.0)));
            dc.FillEllipse(&ell(pt(c.x + w * 0.42, tt + h * 0.22), w * 0.28, h * 0.06), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.9)));
            dc.FillEllipse(&ell(pt(c.x, tt + s_ * 0.01), s_ * 0.025, s_ * 0.025), br);
        }
        9 => {
            // auréola
            br.SetColor(&tinta(&col(1.0, 0.85, 0.3, 1.0)));
            dc.DrawEllipse(&ell(pt(c.x, tt - s_ * 0.13 + (t * 2.0).sin() * s_ * 0.02), w * 0.28, s_ * 0.055), br, (s_ * 0.045).max(1.0), None);
        }
        10 => {
            // chifrinhos
            br.SetColor(&tinta(&col(0.95, 0.25, 0.25, 1.0)));
            for l in [-1.0f32, 1.0] {
                poligono(dc, br, &[pt(c.x + l * w * 0.16, tt + h * 0.1), pt(c.x + l * w * 0.36, tt + h * 0.16), pt(c.x + l * w * 0.34, tt - s_ * 0.14)]);
            }
        }
        11 => {
            // florzinha
            let o = pt(c.x + w * 0.24, tt + h * 0.02);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 1.0)));
            for i in 0..5 {
                let a = i as f32 * 1.2566 + t * 0.3;
                dc.FillEllipse(&ell(pt(o.x + a.cos() * s_ * 0.07, o.y + a.sin() * s_ * 0.07), s_ * 0.05, s_ * 0.05), br);
            }
            br.SetColor(&tinta(&col(1.0, 0.8, 0.2, 1.0)));
            dc.FillEllipse(&ell(o, s_ * 0.045, s_ * 0.045), br);
        }
        12 => {
            // gorro de Natal: cone vermelho caído para o lado, barra e pompom brancos
            let a = pt(c.x + w * 0.5, tt - s_ * 0.12 + (t * 1.6).sin() * s_ * 0.02);
            br.SetColor(&tinta(&col(0.88, 0.16, 0.2, 1.0)));
            poligono(dc, br, &[pt(c.x - w * 0.42, tt + h * 0.16), pt(c.x - w * 0.2, tt - s_ * 0.12), pt(c.x + w * 0.12, tt - s_ * 0.2), a, pt(c.x + w * 0.42, tt + h * 0.16)]);
            br.SetColor(&tinta(&col(0.97, 0.97, 0.97, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(rf(c.x - w * 0.47, tt + h * 0.1, c.x + w * 0.47, tt + h * 0.24), s_ * 0.05, s_ * 0.05), br);
            dc.FillEllipse(&ell(a, s_ * 0.07, s_ * 0.07), br);
        }
        _ => {}
    }
}
/// o que cada personagem tem a mais: atrás do corpo (orelhas, barbatanas, olhos de sapo) e na frente (focinho, manchas...)
unsafe fn draw_especie(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, s_: f32, corpo: RectF, w: f32, h: f32, t: f32, ac: Cor, frente: bool) {
    let tt = corpo.top;
    let cy = (corpo.top + corpo.bottom) / 2.0;
    let esc = |k: f32| col(ac.r * k, ac.g * k, ac.b * k, 1.0);
    let rosa = col(1.0, 0.62, 0.72, 1.0);
    let branco = col(1.0, 1.0, 1.0, 1.0);
    let preto = col(0.12, 0.12, 0.14, 1.0);
    let tipo = ia().m_tipo;
    match tipo {
        MT_JARVIS => {
            if !frente {
                // a antena com a luz piscando e os "fones" laterais do capacete
                br.SetColor(&tinta(&col(0.55, 0.58, 0.65, 1.0)));
                dc.DrawLine(pt(c.x, tt + s_ * 0.02), pt(c.x, tt - s_ * 0.14), br, (s_ * 0.05).max(1.0), redondo().as_ref());
                let pis = 0.5 + 0.5 * (t * 4.0).sin();
                br.SetColor(&tinta(&col(0.3, 0.9, 1.0, 0.35 * pis)));
                dc.FillEllipse(&ell(pt(c.x, tt - s_ * 0.16), s_ * 0.09, s_ * 0.09), br);
                br.SetColor(&tinta(&col(0.5, 0.95, 1.0, 1.0)));
                dc.FillEllipse(&ell(pt(c.x, tt - s_ * 0.16), s_ * 0.04, s_ * 0.04), br);
                br.SetColor(&tinta(&col(0.32, 0.34, 0.42, 1.0)));
                for l in [-1.0f32, 1.0] {
                    dc.FillRoundedRectangle(&comum::rr(rf(c.x + l * w * 0.5 - s_ * 0.05, cy - h * 0.2, c.x + l * w * 0.5 + s_ * 0.05, cy + h * 0.1), s_ * 0.04, s_ * 0.04), br);
                }
            } else {
                // o reator no peito, girando e pulsando, e o visor escuro por trás dos olhos
                let r = pt(c.x, cy + h * 0.30);
                let pul = 0.75 + 0.25 * (t * 3.0).sin();
                br.SetColor(&tinta(&col(0.3, 0.9, 1.0, 0.25 * pul)));
                dc.FillEllipse(&ell(r, s_ * 0.13, s_ * 0.13), br);
                br.SetColor(&tinta(&col(0.45, 0.95, 1.0, 0.95)));
                dc.DrawEllipse(&ell(r, s_ * 0.075, s_ * 0.075), br, (s_ * 0.025).max(0.8), None);
                for i in 0..3 {
                    let a = t * 2.0 + i as f32 * 2.094;
                    dc.DrawLine(r, pt(r.x + a.cos() * s_ * 0.07, r.y + a.sin() * s_ * 0.07), br, (s_ * 0.015).max(0.6), None);
                }
                br.SetColor(&tinta(&col(0.85, 1.0, 1.0, 1.0)));
                dc.FillEllipse(&ell(r, s_ * 0.03, s_ * 0.03), br);
                br.SetColor(&tinta(&col(0.05, 0.07, 0.1, 0.9)));
                dc.FillRoundedRectangle(&comum::rr(rf(c.x - w * 0.36, cy - h * 0.25, c.x + w * 0.36, cy + h * 0.10), h * 0.14, h * 0.14), br);
            }
        }
        MT_GATO | MT_RAPOSA => {
            let raposa = tipo == MT_RAPOSA;
            if !frente {
                let k = if raposa { 1.25 } else { 1.0 };
                for l in [-1.0f32, 1.0] {
                    br.SetColor(&tinta(&ac));
                    poligono(dc, br, &[pt(c.x + l * w * 0.42, tt + h * 0.30), pt(c.x + l * w * 0.08, tt + h * 0.10), pt(c.x + l * w * 0.36, tt - s_ * 0.20 * k)]);
                    br.SetColor(if raposa { &preto } else { &rosa });
                    poligono(dc, br, &[pt(c.x + l * w * 0.34, tt + h * 0.22), pt(c.x + l * w * 0.17, tt + h * 0.12), pt(c.x + l * w * 0.33, tt - s_ * 0.09 * k)]);
                }
            } else {
                if raposa {
                    // o focinho branco
                    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.95)));
                    dc.FillEllipse(&ell(pt(c.x, cy + h * 0.24), w * 0.30, h * 0.22), br);
                }
                br.SetColor(if raposa { &preto } else { &rosa }); // o narizinho
                poligono(dc, br, &[pt(c.x - s_ * 0.04, cy + h * 0.08), pt(c.x + s_ * 0.04, cy + h * 0.08), pt(c.x, cy + h * 0.14)]);
                br.SetColor(&tinta(&col(0.1, 0.1, 0.13, 0.55))); // os bigodes
                for l in [-1.0f32, 1.0] {
                    for i in 0..2 {
                        let i = i as f32;
                        dc.DrawLine(pt(c.x + l * w * 0.16, cy + h * (0.14 + i * 0.08)), pt(c.x + l * w * 0.50, cy + h * (0.10 + i * 0.14)), br, (s_ * 0.015).max(0.5), None);
                    }
                }
            }
        }
        MT_CACHORRO => {
            if frente {
                // as orelhas caídas, balançando; o focinho e o nariz
                br.SetColor(&tinta(&esc(0.62)));
                let bal = (t * 2.4).sin() * 6.0;
                for l in [-1.0f32, 1.0] {
                    let o = pt(c.x + l * w * 0.40, tt + h * 0.18);
                    girado(dc, l * (18.0 + bal), o, || dc.FillEllipse(&ell(pt(o.x, o.y + h * 0.26), w * 0.13, h * 0.30), br));
                }
                br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.55)));
                dc.FillEllipse(&ell(pt(c.x, cy + h * 0.22), w * 0.22, h * 0.17), br);
                br.SetColor(&tinta(&preto));
                dc.FillEllipse(&ell(pt(c.x, cy + h * 0.10), s_ * 0.06, s_ * 0.04), br);
            }
        }
        MT_COELHO => {
            if !frente {
                for l in [-1.0f32, 1.0] {
                    let o = rf(c.x + l * w * 0.22 - w * 0.11, tt - s_ * 0.42, c.x + l * w * 0.22 + w * 0.11, tt + h * 0.25);
                    girado(dc, l * 10.0 + (t * 1.8 + l).sin() * 4.0, pt((o.left + o.right) / 2.0, o.bottom), || {
                        br.SetColor(&tinta(&ac));
                        dc.FillRoundedRectangle(&comum::rr(o, w * 0.11, w * 0.11), br);
                        br.SetColor(&tinta(&rosa));
                        dc.FillRoundedRectangle(&comum::rr(rf(o.left + w * 0.05, o.top + s_ * 0.05, o.right - w * 0.05, o.bottom - h * 0.12), w * 0.06, w * 0.06), br);
                    });
                }
            } else {
                br.SetColor(&tinta(&rosa));
                dc.FillEllipse(&ell(pt(c.x, cy + h * 0.10), s_ * 0.04, s_ * 0.03), br);
            }
        }
        MT_PANDA => {
            br.SetColor(&tinta(&preto));
            if !frente {
                for l in [-1.0f32, 1.0] {
                    dc.FillEllipse(&ell(pt(c.x + l * w * 0.34, tt + h * 0.08), w * 0.14, w * 0.14), br);
                }
            } else {
                // as manchas dos olhos (os olhos vêm por cima)
                for l in [-1.0f32, 1.0] {
                    let o = pt(c.x + l * w * 0.21, cy - h * 0.04);
                    girado(dc, l * -25.0, o, || dc.FillEllipse(&ell(o, w * 0.15, h * 0.17), br));
                }
                dc.FillEllipse(&ell(pt(c.x, cy + h * 0.10), s_ * 0.05, s_ * 0.035), br);
            }
        }
        MT_CROCODILO => {
            if !frente {
                // os olhos em cima da cabeça e as escamas nas costas
                br.SetColor(&tinta(&ac));
                for l in [-1.0f32, 1.0] {
                    dc.FillEllipse(&ell(pt(c.x + l * w * 0.21, tt + h * 0.05), w * 0.17, h * 0.2), br);
                }
                br.SetColor(&tinta(&esc(0.75)));
                for i in 0..3 {
                    let i = i as f32;
                    poligono(dc, br, &[pt(corpo.right - w * 0.05, tt + h * (0.25 + i * 0.2)), pt(corpo.right + s_ * 0.07, tt + h * (0.32 + i * 0.2)), pt(corpo.right - w * 0.04, tt + h * (0.40 + i * 0.2))]);
                }
            } else {
                // o focinho comprido com dentinhos e as narinas
                br.SetColor(&tinta(&col((ac.r * 1.15).min(1.0), (ac.g * 1.15).min(1.0), (ac.b * 1.15).min(1.0), 1.0)));
                dc.FillRoundedRectangle(&comum::rr(rf(c.x - w * 0.40, cy + h * 0.06, c.x + w * 0.40, cy + h * 0.40), h * 0.16, h * 0.16), br);
                br.SetColor(&tinta(&preto));
                for l in [-1.0f32, 1.0] {
                    dc.FillEllipse(&ell(pt(c.x + l * w * 0.10, cy + h * 0.12), s_ * 0.025, s_ * 0.02), br);
                }
                br.SetColor(&tinta(&branco));
                for i in 0..4 {
                    let x = c.x - w * 0.27 + i as f32 * w * 0.18;
                    poligono(dc, br, &[pt(x, cy + h * 0.26), pt(x + s_ * 0.05, cy + h * 0.26), pt(x + s_ * 0.025, cy + h * 0.33)]);
                }
            }
        }
        MT_PEIXE => {
            if !frente {
                // o rabo balançando e a barbatana de cima
                let bal = (t * 5.0).sin() * s_ * 0.06;
                br.SetColor(&tinta(&esc(0.8)));
                poligono(dc, br, &[pt(corpo.left + w * 0.06, cy), pt(corpo.left - s_ * 0.26, cy - h * 0.38 + bal), pt(corpo.left - s_ * 0.18, cy + bal * 0.3), pt(corpo.left - s_ * 0.26, cy + h * 0.38 + bal)]);
                poligono(dc, br, &[pt(c.x - w * 0.2, tt + h * 0.08), pt(c.x + w * 0.05, tt - s_ * 0.18), pt(c.x + w * 0.22, tt + h * 0.08)]);
            } else {
                br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.25))); // as escamas
                for i in 0..3 {
                    let d = i as f32 * w * 0.16;
                    curva(dc, br, pt(c.x - w * 0.30 + d, cy + h * 0.18), pt(c.x - w * 0.24 + d, cy + h * 0.28), pt(c.x - w * 0.18 + d, cy + h * 0.18), (s_ * 0.02).max(0.6));
                }
                for i in 0..2 {
                    // bolhinhas subindo
                    let f = (t * 0.45 + i as f32 * 0.5) % 1.0;
                    let r = s_ * (0.03 + 0.02 * i as f32);
                    br.SetColor(&tinta(&col(0.8, 0.95, 1.0, 0.8 * (1.0 - f))));
                    dc.DrawEllipse(&ell(pt(corpo.right + s_ * 0.05 + i as f32 * s_ * 0.08, tt - f * s_ * 0.5), r, r), br, (s_ * 0.015).max(0.6), None);
                }
            }
        }
        MT_SAPO => {
            if !frente {
                br.SetColor(&tinta(&ac));
                for l in [-1.0f32, 1.0] {
                    dc.FillEllipse(&ell(pt(c.x + l * w * 0.23, tt + h * 0.10), w * 0.2, h * 0.24), br);
                }
            } else {
                br.SetColor(&tinta(&col(1.0, 0.95, 0.75, 0.45)));
                dc.FillEllipse(&ell(pt(c.x, cy + h * 0.30), w * 0.30, h * 0.16), br);
            }
        }
        _ => {}
    }
}
/// prog: o que falta do timer (0..1; negativo = o ponteiro só gira, "contando")
unsafe fn draw_mascote(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, s_: f32, hm: Humor, nivel: f32, ad: Adereco, prog: f32) {
    // o mascote com as cores dele mesmo no tema Claro
    let antes = luz_pausa(false);
    draw_mascote_(dc, br, c, s_, hm, nivel, ad, prog);
    luz_pausa(antes);
}
unsafe fn draw_mascote_(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, s_: f32, hm: Humor, nivel: f32, ad: Adereco, prog: f32) {
    let t = (anim::now() / 1000.0) as f32;
    let pi = std::f32::consts::PI;
    let ac = masc_cor();
    let tipo = ia().m_tipo;
    let mistura = |a: Cor, k: f32| col(a.r + (1.0 - a.r) * k, a.g + (1.0 - a.g) * k, a.b + (1.0 - a.b) * k, 1.0);
    let escuro = col(0.10, 0.10, 0.13, 1.0);
    let branco = col(1.0, 1.0, 1.0, 1.0);
    let cor_mao = col(ac.r * 0.78, ac.g * 0.78, ac.b * 0.78, 1.0);
    let rd = redondo();
    let rdr = rd.as_ref();
    // a cena do repouso (só parado e sem adereço)
    let (mut cena, mut e) = (Cena::Nada, 0.0f32);
    if hm == Humor::Parado && ad == Adereco::Nada {
        let d = anim::now() - ia().cena_at;
        if (0.0..CENA_MS).contains(&d) {
            cena = ia().cena;
            e = (d / CENA_MS) as f32;
        }
    }
    let sobe = (e * pi).sin();
    let resp = if hm == Humor::Falando { nivel * 0.05 } else if hm == Humor::Dormindo { (t * 1.1).sin() * 0.04 } else { (t * 2.2).sin() * 0.025 };
    let mut pulo = 0.0;
    if cena == Cena::Pula {
        pulo = (e * pi * 2.0).sin().abs() * s_ * 0.18;
    }
    if hm == Humor::Feliz || ad == Adereco::Festa {
        pulo = (t * 6.0).sin().abs() * s_ * 0.08;
    }
    if ad == Adereco::Musica {
        pulo = (t * 4.5).sin().abs() * s_ * 0.05;
    }
    if hm == Humor::Rindo {
        pulo = (t * 13.0).sin().abs() * s_ * 0.035; // sacode de rir
    }
    if hm == Humor::Carinho {
        pulo = (t * 3.0).sin().abs() * s_ * 0.04;
    }
    let estica = if cena == Cena::Estica { 0.12 * sobe } else { 0.0 };
    let w = s_ * 0.94 * (1.0 - estica * 0.5);
    let h = s_ * 0.80 * (1.0 + resp + estica);
    let cy = c.y + s_ * 0.08 - resp * s_ * 0.3 - pulo - estica * s_ * 0.3;
    let corpo = rf(c.x - w / 2.0, cy - h / 2.0, c.x + w / 2.0, cy + h / 2.0);
    let mut old = Default::default();
    dc.GetTransform(&mut old);
    let traco = (s_ * 0.05).max(1.0);

    draw_especie(dc, br, c, s_, corpo, w, h, t, ac, false);
    // o broto (o acessório padrão, só no feijão)
    if ia().m_acess == 0 && tipo == MT_FEIJAO {
    let balanca = (t * if hm == Humor::Pensando { 4.0 } else { 1.6 }).sin() * if hm == Humor::Falando { 14.0 + nivel * 10.0 } else { 9.0 } + if cena == Cena::Pula { (e * pi * 4.0).sin() * 18.0 } else { 0.0 };
    let base = pt(c.x, corpo.top + s_ * 0.03);
    let ponta = pt(base.x, base.y - s_ * 0.16);
    let gira = mat::rot(balanca, base.x, base.y);
    dc.SetTransform(&mat::mul(&gira, &old));
    br.SetColor(&tinta(&col(0.42, 0.86, 0.46, 1.0)));
    dc.DrawLine(base, ponta, br, traco, rdr);
    for lado in [-1.0f32, 1.0] {
        dc.SetTransform(&mat::mul(&mat::mul(&mat::rot(35.0 * lado, ponta.x, ponta.y), &gira), &old));
        dc.FillEllipse(&ell(pt(ponta.x + lado * s_ * 0.09, ponta.y), s_ * 0.10, s_ * 0.05), br);
    }
    dc.SetTransform(&old);
    }
    let fones = ad == Adereco::Musica || ia().m_acess == 4;
    if fones {
        br.SetColor(&tinta(&col(0.15, 0.15, 0.18, 1.0)));
        curva(dc, br, pt(corpo.left + w * 0.06, cy - h * 0.05), pt(c.x, corpo.top - h * 0.55), pt(corpo.right - w * 0.06, cy - h * 0.05), (s_ * 0.07).max(1.2));
    }
    // o corpo com degradê
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: mistura(ac, if tipo == MT_JARVIS { 0.25 } else { 0.45 }) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(ac.r * 0.85, ac.g * 0.85, ac.b * 0.85, 1.0) }];
    let rr_ = h * 0.48;
    let lg = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok().and_then(|gs| rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, corpo.top), endPoint: pt(0.0, corpo.bottom) }, None, &gs).ok());
    match &lg {
        Some(g) => dc.FillRoundedRectangle(&comum::rr(corpo, rr_, rr_), g),
        None => {
            br.SetColor(&tinta(&ac));
            dc.FillRoundedRectangle(&comum::rr(corpo, rr_, rr_), br);
        }
    }
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.28)));
    dc.FillEllipse(&ell(pt(c.x - w * 0.18, corpo.top + h * 0.22), w * 0.14, h * 0.08), br);
    if tipo != MT_JARVIS {
        br.SetColor(&tinta(&col(1.0, 0.45, 0.55, if matches!(hm, Humor::Carinho | Humor::Rindo) { 0.75 } else { 0.35 }))); // bochechas
        dc.FillEllipse(&ell(pt(c.x - w * 0.30, cy + h * 0.12), s_ * 0.07, s_ * 0.045), br);
        dc.FillEllipse(&ell(pt(c.x + w * 0.30, cy + h * 0.12), s_ * 0.07, s_ * 0.045), br);
    }
    draw_especie(dc, br, c, s_, corpo, w, h, t, ac, true);
    if fones {
        br.SetColor(&tinta(&col(0.15, 0.15, 0.18, 1.0)));
        for lado in [-1.0f32, 1.0] {
            dc.FillRoundedRectangle(&comum::rr(rf(c.x + lado * w * 0.5 - s_ * 0.06, cy - h * 0.18, c.x + lado * w * 0.5 + s_ * 0.06, cy + h * 0.12), s_ * 0.05, s_ * 0.05), br);
        }
    }
    // para onde olhar
    let (ex, ey, rx) = (w * 0.21, cy - h * 0.06, s_ * 0.085);
    let ry = s_ * if hm == Humor::Ouvindo { 0.13 } else { 0.105 };
    let (mut lx, mut ly) = (0.0f32, 0.0f32);
    if hm == Humor::Parado && ad == Adereco::Nada {
        lx = (t * 0.55).sin() * (t * 0.21).sin() * s_ * 0.04;
        ly = (t * 0.37).sin() * s_ * 0.015;
    }
    if cena == Cena::Olha {
        lx = (e * pi * 2.0).sin() * s_ * 0.06;
        ly = -sobe * s_ * 0.01;
    }
    if hm == Humor::Pensando {
        lx = (t * 2.5).cos() * s_ * 0.04;
        ly = -s_ * 0.035;
    }
    let lupa_x = c.x + w * 0.62 + (t * 2.6).sin() * s_ * 0.22;
    if ad == Adereco::Lupa {
        lx = (lupa_x - c.x - s_ * 0.27) / (s_ * 0.45) * s_ * 0.05;
        ly = -s_ * 0.01;
    } else if !matches!(ad, Adereco::Nada | Adereco::Festa | Adereco::Musica) {
        lx = s_ * 0.04;
        ly = s_ * 0.01;
    }
    if ad == Adereco::Teclado {
        // olha o teclado, correndo os olhos pela linha
        lx = (t * 1.3).sin() * s_ * 0.035;
        ly = s_ * 0.035;
    }
    // os olhos
    let mut pisca = 1.0f32;
    let dp = anim::now() - ia().pisca_at;
    if (0.0..220.0).contains(&dp) {
        pisca = ((1.0 - 2.0 * dp / 220.0).abs() as f32).max(0.12);
    } else if hm != Humor::Parado {
        let m = t % 4.1;
        if m < 0.16 {
            pisca = (1.0 - 2.0 * m / 0.16).abs().max(0.12);
        }
    }
    if cena == Cena::Boceja {
        pisca = (1.0 - sobe * 0.9).max(0.12);
    }
    let fechados = matches!(hm, Humor::Feliz | Humor::Rindo | Humor::Carinho) || ad == Adereco::Festa || (ad == Adereco::Musica && t % 3.0 < 1.4);
    let ciano = col(0.6, 0.97, 1.0, 1.0);
    if fechados {
        br.SetColor(if tipo == MT_JARVIS { &ciano } else { &escuro }); // no robô, luzes
        for sx in [-ex, ex] {
            dc.DrawLine(pt(c.x + sx - rx, ey + ry * 0.3), pt(c.x + sx, ey - ry * 0.45), br, traco, rdr);
            dc.DrawLine(pt(c.x + sx, ey - ry * 0.45), pt(c.x + sx + rx, ey + ry * 0.3), br, traco, rdr);
        }
    } else if tipo == MT_JARVIS {
        // o robô: duas luzes ciano no visor, que se apagam ao piscar e ao dormir
        let acesa = if hm == Humor::Dormindo { 0.15 } else { pisca };
        for sx in [-ex, ex] {
            let o = pt(c.x + sx + lx * 0.6, ey + ly * 0.6);
            let (ww, hh) = (rx * 1.05, (ry * 0.42 * acesa).max(traco * 0.6));
            br.SetColor(&tinta(&col(0.3, 0.9, 1.0, 0.30)));
            dc.FillRoundedRectangle(&comum::rr(rf(o.x - ww * 1.3, o.y - hh * 2.0, o.x + ww * 1.3, o.y + hh * 2.0), hh * 2.0, hh * 2.0), br);
            br.SetColor(&tinta(&ciano));
            dc.FillRoundedRectangle(&comum::rr(rf(o.x - ww, o.y - hh, o.x + ww, o.y + hh), hh, hh), br);
        }
    } else if hm == Humor::Dormindo {
        // dormindo: olhos fechados
        br.SetColor(&tinta(&escuro));
        for sx in [-ex, ex] {
            curva(dc, br, pt(c.x + sx - rx, ey), pt(c.x + sx, ey + ry * 0.7), pt(c.x + sx + rx, ey), traco);
        }
    } else {
        // o formato dos olhos (Personalizar)
        let olhos = ia().m_olhos;
        let (mut kx, mut ky) = match olhos {
            1 => (0.78, 1.3),
            3 => (1.28, 1.28),
            _ => (1.0f32, 1.0f32),
        };
        if hm == Humor::Surpreso {
            kx *= 1.15;
            ky *= 1.25;
        }
        let (erx, ery) = (rx * kx, ry * ky);
        let claro = ac.r * 0.3 + ac.g * 0.59 + ac.b * 0.11 > 0.72; // corpo branco/amarelo: o olho ganha contorno
        for sx in [-ex, ex] {
            let o = pt(c.x + sx, ey);
            if olhos == 4 {
                // tracinho: só um traço escuro que pisca
                br.SetColor(&tinta(&escuro));
                let (ww, hh) = (erx * 0.95, (ery * 0.32 * pisca).max(traco * 0.75));
                dc.FillRoundedRectangle(&comum::rr(rf(o.x - ww + lx * 0.5, o.y - hh, o.x + ww + lx * 0.5, o.y + hh), hh, hh), br);
                continue;
            }
            br.SetColor(&tinta(&branco));
            let q = rf(o.x - erx, o.y - ery * pisca, o.x + erx, o.y + ery * pisca);
            if olhos == 2 {
                dc.FillRectangle(&q, br);
            } else {
                dc.FillEllipse(&ell(o, erx, ery * pisca), br);
            }
            if claro {
                br.SetColor(&tinta(&col(0.1, 0.1, 0.13, 0.45)));
                if olhos == 2 {
                    dc.DrawRectangle(&q, br, (traco * 0.5).max(0.6), None);
                } else {
                    dc.DrawEllipse(&ell(o, erx, ery * pisca), br, (traco * 0.5).max(0.6), None);
                }
            }
            if pisca > 0.3 {
                let pr = rx * if olhos == 3 { 0.72 } else { 0.58 } * if hm == Humor::Surpreso { 0.7 } else { 1.0 };
                let pv = pr.min(ery * pisca * 0.8);
                let pp = pt(o.x + lx, o.y + ly + ery * 0.12);
                br.SetColor(&tinta(&escuro));
                if olhos == 2 {
                    dc.FillRectangle(&rf(pp.x - pr, pp.y - pv, pp.x + pr, pp.y + pv), br);
                } else {
                    dc.FillEllipse(&ell(pp, pr, pv), br);
                }
                br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.9)));
                dc.FillEllipse(&ell(pt(pp.x - pr * 0.35, pp.y - pr * 0.32), pr * 0.28, pr * 0.28), br);
            }
        }
        if hm == Humor::Erro {
            br.SetColor(&tinta(&escuro));
            dc.DrawLine(pt(c.x - ex - rx, ey - ry - s_ * 0.02), pt(c.x - ex + rx, ey - ry - s_ * 0.07), br, traco * 0.9, rdr);
            dc.DrawLine(pt(c.x + ex + rx, ey - ry - s_ * 0.02), pt(c.x + ex - rx, ey - ry - s_ * 0.07), br, traco * 0.9, rdr);
        }
    }
    if matches!(hm, Humor::Bravo | Humor::Surpreso) {
        // sobrancelhas: bravas (\ /) ou lá em cima
        br.SetColor(&tinta(&escuro));
        for sx in [-ex, ex] {
            let dentro = if sx < 0.0 { 1.0 } else { -1.0 };
            if hm == Humor::Bravo {
                dc.DrawLine(pt(c.x + sx - dentro * rx, ey - ry - s_ * 0.07), pt(c.x + sx + dentro * rx, ey - ry - s_ * 0.01), br, traco, rdr);
            } else {
                curva(dc, br, pt(c.x + sx - rx, ey - ry * 1.45 - s_ * 0.03), pt(c.x + sx, ey - ry * 1.45 - s_ * 0.08), pt(c.x + sx + rx, ey - ry * 1.45 - s_ * 0.03), traco * 0.9);
            }
        }
    }
    if ia().m_acess == 8 {
        // óculos
        let (orr, lw) = (rx * 1.55, (traco * 0.8).max(0.9));
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.18)));
        for sx in [-ex, ex] {
            dc.FillEllipse(&ell(pt(c.x + sx, ey), orr, orr), br);
        }
        br.SetColor(&tinta(&col(0.1, 0.1, 0.13, 1.0)));
        for sx in [-ex, ex] {
            dc.DrawEllipse(&ell(pt(c.x + sx, ey), orr, orr), br, lw, None);
        }
        dc.DrawLine(pt(c.x - ex + orr, ey), pt(c.x + ex - orr, ey), br, lw, None);
    }
    draw_acessorio(dc, br, c, s_, corpo, w, h, t);
    // a boca
    let my = cy + h * 0.20;
    let cor_boca = if tipo == MT_JARVIS { col(0.5, 0.95, 1.0, 1.0) } else { escuro };
    br.SetColor(&tinta(&cor_boca));
    if tipo == MT_JARVIS && hm == Humor::Falando {
        // falando: um equalizador
        for i in -2..=2 {
            let hh = s_ * (0.015 + 0.05 * (t * 11.0 + i as f32 * 1.3).sin().abs() * (0.4 + nivel));
            let x = c.x + i as f32 * s_ * 0.035;
            dc.FillRectangle(&rf(x - s_ * 0.012, my - hh, x + s_ * 0.012, my + hh), br);
        }
    } else if hm == Humor::Dormindo {
        dc.FillEllipse(&ell(pt(c.x, my), s_ * 0.03, s_ * 0.035), br);
    } else if hm == Humor::Surpreso {
        dc.FillEllipse(&ell(pt(c.x, my + s_ * 0.01), s_ * 0.05, s_ * 0.065), br);
    } else if hm == Humor::Rindo {
        // boca aberta de rir, com a linguinha
        let ab = s_ * (0.06 + 0.02 * (t * 13.0).sin().abs());
        dc.FillEllipse(&ell(pt(c.x, my + s_ * 0.01), s_ * 0.11, ab), br);
        br.SetColor(&tinta(&col(1.0, 0.45, 0.5, 1.0)));
        dc.FillEllipse(&ell(pt(c.x, my + s_ * 0.01 + ab * 0.5), s_ * 0.05, ab * 0.4), br);
    } else if hm == Humor::Bravo {
        curva(dc, br, pt(c.x - s_ * 0.08, my + s_ * 0.02), pt(c.x, my - s_ * 0.04), pt(c.x + s_ * 0.08, my + s_ * 0.02), traco);
    } else if cena == Cena::Boceja && sobe > 0.25 {
        dc.FillEllipse(&ell(pt(c.x, my), s_ * 0.07, s_ * 0.09 * sobe), br);
    } else if hm == Humor::Falando || hm == Humor::Ouvindo || ad == Adereco::Sino {
        let abre = if hm == Humor::Falando { s_ * (0.025 + 0.09 * nivel.clamp(0.0, 1.0)) } else { s_ * 0.045 };
        dc.FillEllipse(&ell(pt(c.x, my), if hm == Humor::Falando { s_ * 0.085 } else { s_ * 0.05 }, abre), br);
    } else if hm == Humor::Pensando || ad == Adereco::Lupa {
        dc.DrawLine(pt(c.x - s_ * 0.02, my), pt(c.x + s_ * 0.09, my - s_ * 0.02), br, traco * 0.9, rdr);
    } else {
        let feliz = hm == Humor::Feliz || ad == Adereco::Festa;
        let mw = s_ * if feliz { 0.13 } else { 0.10 };
        let cur = if hm == Humor::Erro { -s_ * 0.05 } else { s_ * if feliz || ad != Adereco::Nada { 0.09 } else { 0.06 } };
        curva(dc, br, pt(c.x - mw, my - cur * 0.3), pt(c.x, my + cur), pt(c.x + mw, my - cur * 0.3), traco);
    }
    // os braços (posições; desenhados por cima do adereço, no fim)
    let ombro_e = pt(c.x - w * 0.40, cy + h * 0.08);
    let ombro_d = pt(c.x + w * 0.40, cy + h * 0.08);
    let mut mao_e = pt(ombro_e.x - s_ * 0.10, ombro_e.y + s_ * 0.17);
    let mut mao_d = pt(ombro_d.x + s_ * 0.10, ombro_d.y + s_ * 0.17);
    let sobe_mao = |o: Ponto, lado: f32, k: f32| pt(o.x + lado * s_ * 0.16, o.y - s_ * 0.30 * k);
    match ad {
        Adereco::Nada => {
            match hm {
                Humor::Ouvindo => mao_d = pt(c.x + w * 0.52, ey + s_ * 0.02),
                Humor::Pensando => mao_d = pt(c.x + w * 0.12, cy + h * 0.42),
                Humor::Falando => {
                    let g = (t * 6.0).sin() * s_ * 0.08 * (0.4 + nivel);
                    mao_e = pt(ombro_e.x - s_ * 0.16, ombro_e.y + s_ * 0.06 + g);
                    mao_d = pt(ombro_d.x + s_ * 0.16, ombro_d.y + s_ * 0.06 - g);
                }
                Humor::Feliz => {
                    mao_e = sobe_mao(ombro_e, -1.0, 1.0);
                    mao_d = sobe_mao(ombro_d, 1.0, 1.0);
                }
                Humor::Erro => {
                    mao_e = pt(ombro_e.x - s_ * 0.04, ombro_e.y + s_ * 0.22);
                    mao_d = pt(ombro_d.x + s_ * 0.04, ombro_d.y + s_ * 0.22);
                }
                Humor::Rindo => {
                    // mãos na barriga
                    mao_e = pt(c.x - w * 0.18, cy + h * 0.38);
                    mao_d = pt(c.x + w * 0.18, cy + h * 0.38);
                }
                Humor::Carinho => {
                    // abraçadinho
                    mao_e = pt(c.x - w * 0.12, cy + h * 0.22);
                    mao_d = pt(c.x + w * 0.12, cy + h * 0.22);
                }
                Humor::Surpreso => {
                    mao_e = sobe_mao(ombro_e, -1.0, 0.55);
                    mao_d = sobe_mao(ombro_d, 1.0, 0.55);
                }
                Humor::Bravo => {
                    // mãos na cintura
                    mao_e = pt(ombro_e.x + s_ * 0.02, ombro_e.y + s_ * 0.12);
                    mao_d = pt(ombro_d.x - s_ * 0.02, ombro_d.y + s_ * 0.12);
                }
                Humor::Parado | Humor::Dormindo => {}
            }
            match cena {
                Cena::Acena => mao_d = pt(ombro_d.x + s_ * 0.18 + (e * pi * 6.0).sin() * s_ * 0.07, ombro_d.y - s_ * 0.28 * (sobe * 2.0).min(1.0)),
                Cena::Estica => {
                    mao_e = sobe_mao(ombro_e, -0.4, sobe * 1.3);
                    mao_d = sobe_mao(ombro_d, 0.4, sobe * 1.3);
                }
                Cena::Boceja => mao_e = pt(c.x - s_ * 0.05 + (1.0 - sobe) * (ombro_e.x - c.x), my * sobe + mao_e.y * (1.0 - sobe)),
                _ => {}
            }
        }
        Adereco::Festa | Adereco::Fogo => {
            mao_d = sobe_mao(ombro_d, 1.0, 1.1);
            if ad == Adereco::Festa {
                mao_e = sobe_mao(ombro_e, -1.0, 1.1);
            }
        }
        Adereco::Abrir | Adereco::Aponta => mao_d = pt(ombro_d.x + s_ * 0.26, ombro_d.y - s_ * 0.06),
        Adereco::Teclado => {
            // as duas mãos batendo nas teclas, uma de cada vez
            let topo = cy + h * 0.40;
            let bate = (t * 11.0).sin();
            mao_e = pt(c.x - w * 0.2 + (t * 3.1).sin() * s_ * 0.03, topo - bate.max(0.0) * s_ * 0.07);
            mao_d = pt(c.x + w * 0.2 + (t * 2.3).cos() * s_ * 0.03, topo - (-bate).max(0.0) * s_ * 0.07);
        }
        _ => mao_d = pt(ombro_d.x + s_ * 0.16, ombro_d.y + s_ * 0.02),
    }
    let alvo = pt(mao_d.x + s_ * 0.20, mao_d.y - s_ * 0.04);
    let onda = |p: Ponto, r: f32, a: f32| {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, a)));
        curva(dc, br, pt(p.x, p.y - r), pt(p.x + r * 0.9, p.y), pt(p.x, p.y + r), (s_ * 0.04).max(1.0));
    };
    // os adereços e efeitos
    match ad {
        Adereco::Nada => {
            if hm == Humor::Ouvindo {
                for i in 0..3 {
                    onda(pt(mao_d.x + s_ * 0.08 + i as f32 * s_ * 0.08, ey), s_ * (0.06 + i as f32 * 0.04), (0.35 + 0.6 * nivel) * (1.0 - i as f32 * 0.25));
                }
            }
            if hm == Humor::Pensando {
                for i in 0..3 {
                    let f = (t * 0.8 + i as f32 / 3.0) % 1.0;
                    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.85 * (f * pi).sin())));
                    dc.FillEllipse(&ell(pt(c.x + w * 0.45 + f * s_ * 0.3, corpo.top - f * s_ * 0.35), s_ * (0.03 + 0.03 * f), s_ * (0.03 + 0.03 * f)), br);
                }
            }
            if hm == Humor::Erro {
                br.SetColor(&tinta(&col(0.55, 0.8, 1.0, 0.9)));
                dc.FillEllipse(&ell(pt(corpo.right - w * 0.08, corpo.top + h * 0.2 + (t % 1.2) * s_ * 0.1), s_ * 0.04, s_ * 0.06), br);
            }
            if hm == Humor::Dormindo {
                // os "z" subindo
                for i in 0..3 {
                    let f = (t * 0.35 + i as f32 / 3.0) % 1.0;
                    let (zs, lw) = (s_ * (0.07 + 0.06 * f), (s_ * 0.03).max(0.8));
                    let z0 = pt(c.x + w * 0.42 + f * s_ * 0.35, corpo.top - f * s_ * 0.45);
                    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.9 * (f * pi).sin())));
                    dc.DrawLine(z0, pt(z0.x + zs, z0.y), br, lw, rdr);
                    dc.DrawLine(pt(z0.x + zs, z0.y), pt(z0.x, z0.y + zs), br, lw, rdr);
                    dc.DrawLine(pt(z0.x, z0.y + zs), pt(z0.x + zs, z0.y + zs), br, lw, rdr);
                }
            }
            if hm == Humor::Carinho {
                // coraçõezinhos subindo
                for i in 0..3 {
                    let f = (t * 0.5 + i as f32 / 3.0) % 1.0;
                    coracao(dc, br, pt(c.x + (i as f32 - 1.0) * s_ * 0.35 + (t * 2.0 + i as f32).sin() * s_ * 0.05, corpo.top - f * s_ * 0.5), s_ * (0.07 + 0.04 * f), col(1.0, 0.35, 0.5, (f * pi).sin()));
                }
            }
            if hm == Humor::Bravo {
                // fumacinha
                for i in 0..2 {
                    let f = (t * 0.9 + i as f32 * 0.5) % 1.0;
                    let r = s_ * (0.04 + 0.05 * f);
                    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.5 * (1.0 - f))));
                    dc.FillEllipse(&ell(pt(c.x + if i == 1 { 1.0 } else { -1.0 } * w * 0.35, corpo.top - f * s_ * 0.3), r, r), br);
                }
            }
            if hm == Humor::Rindo {
                // lagriminha de rir
                br.SetColor(&tinta(&col(0.55, 0.8, 1.0, 0.85)));
                dc.FillEllipse(&ell(pt(c.x - ex - rx * 1.1, ey + ry * 0.4 + (t % 0.9) * s_ * 0.12), s_ * 0.03, s_ * 0.045), br);
            }
        }
        Adereco::Lupa => {
            let lente = pt(lupa_x + s_ * 0.08, cy - h * 0.12);
            mao_d = pt(lente.x - s_ * 0.21, lente.y + s_ * 0.21);
            br.SetColor(&tinta(&col(0.55, 0.36, 0.2, 1.0)));
            dc.DrawLine(mao_d, pt(lente.x - s_ * 0.13, lente.y + s_ * 0.13), br, (s_ * 0.07).max(1.4), rdr);
            br.SetColor(&tinta(&col(0.75, 0.9, 1.0, 0.35)));
            dc.FillEllipse(&ell(lente, s_ * 0.19, s_ * 0.19), br);
            br.SetColor(&tinta(&col(0.85, 0.85, 0.9, 1.0)));
            dc.DrawEllipse(&ell(lente, s_ * 0.19, s_ * 0.19), br, (s_ * 0.06).max(1.2), None);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.7)));
            dc.FillEllipse(&ell(pt(lente.x - s_ * 0.05, lente.y - s_ * 0.05), s_ * 0.035, s_ * 0.035), br);
            if t % 1.8 < 0.5 {
                sym(dc, br, "sparkles", rf(lente.x + s_ * 0.12, lente.y - s_ * 0.32, lente.x + s_ * 0.30, lente.y - s_ * 0.14), col(1.0, 0.85, 0.3, 1.0));
            }
        }
        Adereco::Relogio => {
            let pul = 1.0 + 0.06 * (1.0 - (t % 1.0) * 5.0).max(0.0);
            let r = s_ * 0.22 * pul;
            let cc = pt(alvo.x + s_ * 0.04, alvo.y - s_ * 0.02);
            br.SetColor(&tinta(&ORANGE));
            dc.FillEllipse(&ell(cc, r * 1.15, r * 1.15), br);
            br.SetColor(&tinta(&branco));
            dc.FillEllipse(&ell(cc, r, r), br);
            br.SetColor(&tinta(&escuro));
            for i in [0, 3, 6, 9] {
                let a = i as f32 / 12.0 * 2.0 * pi;
                dc.FillEllipse(&ell(pt(cc.x + a.sin() * r * 0.78, cc.y - a.cos() * r * 0.78), r * 0.07, r * 0.07), br);
            }
            let ang = if prog >= 0.0 { prog * 2.0 * pi } else { (t % 2.0) / 2.0 * 2.0 * pi };
            dc.DrawLine(cc, pt(cc.x + ang.sin() * r * 0.75, cc.y - ang.cos() * r * 0.75), br, (r * 0.14).max(1.0), rdr);
            dc.DrawLine(cc, pt(cc.x + (ang / 12.0).sin() * r * 0.45, cc.y - (ang / 12.0).cos() * r * 0.45), br, (r * 0.18).max(1.0), rdr);
            br.SetColor(&tinta(&ORANGE));
            dc.FillEllipse(&ell(cc, r * 0.1, r * 0.1), br);
        }
        Adereco::Prancheta => {
            let pr = rf(alvo.x - s_ * 0.13, alvo.y - s_ * 0.24, alvo.x + s_ * 0.17, alvo.y + s_ * 0.16);
            br.SetColor(&tinta(&col(0.62, 0.42, 0.24, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(pr, s_ * 0.03, s_ * 0.03), br);
            let pp = rf(pr.left + s_ * 0.03, pr.top + s_ * 0.05, pr.right - s_ * 0.03, pr.bottom - s_ * 0.03);
            br.SetColor(&tinta(&branco));
            dc.FillRectangle(&pp, br);
            br.SetColor(&tinta(&col(0.45, 0.45, 0.5, 1.0)));
            dc.FillRectangle(&rf((pr.left + pr.right) / 2.0 - s_ * 0.05, pr.top - s_ * 0.01, (pr.left + pr.right) / 2.0 + s_ * 0.05, pr.top + s_ * 0.04), br);
            let fase = (t % 2.4) / 2.4;
            for i in 0..3 {
                let ly2 = pp.top + (i as f32 + 0.7) * (pp.bottom - pp.top) / 3.4;
                let feito = fase > (i + 1) as f32 * 0.25;
                br.SetColor(&tinta(&if feito { col(0.2, 0.75, 0.3, 1.0) } else { col(0.6, 0.6, 0.65, 1.0) }));
                if feito {
                    dc.DrawLine(pt(pp.left + s_ * 0.02, ly2), pt(pp.left + s_ * 0.04, ly2 + s_ * 0.025), br, (s_ * 0.03).max(1.0), rdr);
                    dc.DrawLine(pt(pp.left + s_ * 0.04, ly2 + s_ * 0.025), pt(pp.left + s_ * 0.08, ly2 - s_ * 0.03), br, (s_ * 0.03).max(1.0), rdr);
                } else {
                    dc.DrawRectangle(&rf(pp.left + s_ * 0.02, ly2 - s_ * 0.02, pp.left + s_ * 0.06, ly2 + s_ * 0.02), br, (s_ * 0.015).max(0.7), None);
                }
                br.SetColor(&tinta(&col(0.75, 0.75, 0.8, 1.0)));
                dc.DrawLine(pt(pp.left + s_ * 0.10, ly2), pt(pp.right - s_ * 0.02, ly2), br, (s_ * 0.02).max(0.8), None);
            }
            let linha = ((fase / 0.25) as i32).min(2) as f32;
            let lap = pt(pp.left + s_ * 0.06 + (t * 14.0).sin() * s_ * 0.015, pp.top + (linha + 0.7) * (pp.bottom - pp.top) / 3.4);
            br.SetColor(&tinta(&col(1.0, 0.8, 0.2, 1.0)));
            dc.DrawLine(pt(lap.x + s_ * 0.03, lap.y - s_ * 0.03), pt(lap.x + s_ * 0.13, lap.y - s_ * 0.13), br, (s_ * 0.045).max(1.2), rdr);
            mao_d = pt(lap.x + s_ * 0.12, lap.y - s_ * 0.12);
        }
        Adereco::Sino => {
            let ang = (t * 12.0).sin() * 28.0;
            let topo = pt(alvo.x + s_ * 0.02, alvo.y - s_ * 0.22);
            dc.SetTransform(&mat::mul(&mat::rot(ang, topo.x, topo.y), &old));
            br.SetColor(&tinta(&col(1.0, 0.78, 0.15, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(rf(topo.x - s_ * 0.12, topo.y + s_ * 0.03, topo.x + s_ * 0.12, topo.y + s_ * 0.24), s_ * 0.1, s_ * 0.08), br);
            dc.FillRectangle(&rf(topo.x - s_ * 0.15, topo.y + s_ * 0.19, topo.x + s_ * 0.15, topo.y + s_ * 0.24), br);
            br.SetColor(&tinta(&col(0.8, 0.55, 0.05, 1.0)));
            dc.FillEllipse(&ell(pt(topo.x, topo.y + s_ * 0.27), s_ * 0.04, s_ * 0.04), br);
            dc.SetTransform(&old);
            for i in 0..2 {
                onda(pt(topo.x + s_ * 0.2 + i as f32 * s_ * 0.07, topo.y + s_ * 0.12), s_ * (0.06 + i as f32 * 0.04), 0.8 - i as f32 * 0.3);
            }
            mao_d = pt(topo.x - s_ * 0.12, topo.y + s_ * 0.3);
        }
        Adereco::Caderno => {
            let l = rf(alvo.x - s_ * 0.16, alvo.y - s_ * 0.16, alvo.x + s_ * 0.22, alvo.y + s_ * 0.12);
            br.SetColor(&tinta(&col(0.95, 0.95, 0.92, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(l, s_ * 0.03, s_ * 0.03), br);
            let meio = (l.left + l.right) / 2.0;
            br.SetColor(&tinta(&col(0.7, 0.7, 0.75, 1.0)));
            dc.DrawLine(pt(meio, l.top), pt(meio, l.bottom), br, (s_ * 0.02).max(0.8), None);
            let fase = (t % 2.0) / 2.0;
            for i in 0..3 {
                let yy = l.top + (i + 1) as f32 * (l.bottom - l.top) / 4.2;
                let k = (fase * 3.0 - i as f32).clamp(0.0, 1.0);
                br.SetColor(&tinta(&col(0.35, 0.45, 0.85, 1.0)));
                dc.DrawLine(pt(meio + s_ * 0.03, yy), pt(meio + s_ * 0.03 + (l.right - l.left) * 0.38 * k, yy), br, (s_ * 0.025).max(0.8), None);
                br.SetColor(&tinta(&col(0.6, 0.6, 0.65, 1.0)));
                dc.DrawLine(pt(l.left + s_ * 0.03, yy), pt(meio - s_ * 0.03, yy), br, (s_ * 0.02).max(0.8), None);
            }
            mao_d = pt(l.right - s_ * 0.02, l.top + ((fase * 3.0).floor().min(2.0) + 1.0) * (l.bottom - l.top) / 4.2);
        }
        Adereco::Musica => {
            for i in 0..3 {
                let f = (t * 0.6 + i as f32 / 3.0) % 1.0;
                let x = c.x + w * 0.5 + f * s_ * 0.25;
                let y = corpo.top - f * s_ * 0.4;
                sym(dc, br, "music.note", rf(x, y, x + s_ * 0.2, y + s_ * 0.24), col(1.0, 1.0, 1.0, (f * pi).sin()));
            }
        }
        Adereco::Abrir => {
            let f = (t * 1.5) % 1.0;
            for i in 0..4 {
                let a = i as f32 * pi / 2.0 + t * 2.0;
                let d = s_ * (0.08 + 0.18 * f);
                br.SetColor(&tinta(&col(1.0, 0.9, 0.4, 1.0 - f)));
                dc.FillEllipse(&ell(pt(mao_d.x + s_ * 0.1 + a.cos() * d, mao_d.y + a.sin() * d), s_ * 0.035, s_ * 0.035), br);
            }
            sym(dc, br, "sparkles", rf(mao_d.x + s_ * 0.06, mao_d.y - s_ * 0.12, mao_d.x + s_ * 0.26, mao_d.y + s_ * 0.08), col(1.0, 0.85, 0.3, 0.9));
        }
        Adereco::Fogo => {
            let fl = 1.0 + 0.12 * (t * 13.0).sin() + 0.06 * (t * 23.0).sin();
            let f0 = pt(mao_d.x, mao_d.y - s_ * 0.12);
            br.SetColor(&tinta(&col(1.0, 0.45, 0.1, 1.0)));
            dc.FillEllipse(&ell(f0, s_ * 0.09, s_ * 0.14 * fl), br);
            br.SetColor(&tinta(&col(1.0, 0.85, 0.25, 1.0)));
            dc.FillEllipse(&ell(pt(f0.x, f0.y + s_ * 0.04), s_ * 0.05, s_ * 0.08 * fl), br);
        }
        Adereco::Volume => {
            sym(dc, br, "speaker.fill", rf(alvo.x - s_ * 0.1, alvo.y - s_ * 0.14, alvo.x + s_ * 0.12, alvo.y + s_ * 0.12), branco);
            for i in 0..3 {
                onda(pt(alvo.x + s_ * 0.14 + i as f32 * s_ * 0.07, alvo.y - s_ * 0.01), s_ * (0.05 + i as f32 * 0.035), 0.5 + 0.5 * (t * 8.0 - i as f32).sin());
            }
        }
        Adereco::Calendario => {
            let pg = rf(alvo.x - s_ * 0.13, alvo.y - s_ * 0.2, alvo.x + s_ * 0.15, alvo.y + s_ * 0.1);
            br.SetColor(&tinta(&branco));
            dc.FillRoundedRectangle(&comum::rr(pg, s_ * 0.03, s_ * 0.03), br);
            br.SetColor(&tinta(&RED));
            dc.FillRectangle(&rf(pg.left, pg.top, pg.right, pg.top + s_ * 0.08), br);
            let f = (t % 1.6) / 1.6;
            if f < 0.5 {
                let k = (f * 2.0 * pi * 0.5).cos();
                br.SetColor(&tinta(&col(0.93, 0.93, 0.95, 1.0)));
                dc.FillRectangle(&rf(pg.left, pg.top + s_ * 0.08, pg.right, pg.top + s_ * 0.08 + (pg.bottom - pg.top - s_ * 0.08) * k), br);
            }
            br.SetColor(&tinta(&escuro));
            dc.FillRectangle(&rf(pg.left + s_ * 0.07, pg.top + s_ * 0.13, pg.right - s_ * 0.07, pg.top + s_ * 0.16), br);
            dc.FillRectangle(&rf(pg.left + s_ * 0.07, pg.top + s_ * 0.19, pg.right - s_ * 0.1, pg.top + s_ * 0.22), br);
        }
        Adereco::Pc => {
            let g0 = pt(alvo.x + s_ * 0.02, alvo.y - s_ * 0.04);
            dc.SetTransform(&mat::mul(&mat::rot(t * 120.0, g0.x, g0.y), &old));
            sym(dc, br, "gearshape.fill", rf(g0.x - s_ * 0.16, g0.y - s_ * 0.16, g0.x + s_ * 0.16, g0.y + s_ * 0.16), col(0.8, 0.82, 0.88, 1.0));
            dc.SetTransform(&old);
        }
        Adereco::Festa => {
            for i in 0..10 {
                let f = (t * 0.7 + i as f32 * 0.137) % 1.0;
                let x = c.x + (i as f32 * 2.3 + t).sin() * s_ * 0.7;
                let cor = match i % 3 {
                    0 => col(1.0, 0.3, 0.4, 1.0 - f * 0.5),
                    1 => col(1.0, 0.85, 0.2, 1.0 - f * 0.5),
                    _ => col(0.3, 0.8, 1.0, 1.0 - f * 0.5),
                };
                br.SetColor(&tinta(&cor));
                let y = corpo.top - s_ * 0.4 + f * s_ * 1.1;
                dc.FillRectangle(&rf(x, y, x + s_ * 0.05, y + s_ * 0.03), br);
            }
        }
        Adereco::Aponta => {}
        Adereco::Teclado => {
            // o tecladinho na frente da barriga, com as teclas acendendo no ritmo das mãos
            let (kw, kh) = (w * 1.12, s_ * 0.2);
            let kb = rf(c.x - kw / 2.0, cy + h * 0.36, c.x + kw / 2.0, cy + h * 0.36 + kh);
            br.SetColor(&tinta(&col(0.12, 0.12, 0.16, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(kb, kh * 0.22, kh * 0.22), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.18)));
            dc.DrawRoundedRectangle(&comum::rr(kb, kh * 0.22, kh * 0.22), br, (s_ * 0.015).max(0.6), None);
            let n = 7;
            let pad = kh * 0.14;
            let kx = (kw - 2.0 * pad) / n as f32;
            let ky = (kh - 2.0 * pad) / 2.0;
            let passo = (t * 11.0 / std::f32::consts::PI) as i32;
            let acesas = [(passo * 5 + 2).rem_euclid(14), (passo * 3 + 9).rem_euclid(14)];
            let ac_ = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
            for k in 0..14 {
                let (row, i) = (k / n, k % n);
                let r = rf(kb.left + pad + i as f32 * kx + kx * 0.1, kb.top + pad + row as f32 * ky + ky * 0.12, kb.left + pad + (i + 1) as f32 * kx - kx * 0.1, kb.top + pad + (row + 1) as f32 * ky - ky * 0.12);
                br.SetColor(&tinta(&if acesas.contains(&(k as i32)) { ac_ } else { col(1.0, 1.0, 1.0, 0.26) }));
                dc.FillRoundedRectangle(&comum::rr(r, kx * 0.15, kx * 0.15), br);
            }
        }
    }
    // os braços por cima do adereço (a mão segura)
    br.SetColor(&tinta(&cor_mao));
    for (o, m) in [(ombro_e, mao_e), (ombro_d, mao_d)] {
        dc.DrawLine(o, m, br, (s_ * 0.085).max(1.4), rdr);
        dc.FillEllipse(&ell(m, s_ * 0.062, s_ * 0.062), br);
    }
}
/// a próxima cena do repouso (a ilha parada, o timer fechado ou o Início da aba): metade das vezes só pisca
fn sorteia_cena() {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let mut n = N.load(Ordering::Relaxed);
    if n == 0 {
        n = unsafe { GetTickCount() };
    }
    n = n.wrapping_mul(1103515245).wrapping_add(12345);
    N.store(n, Ordering::Relaxed);
    let a = ia();
    if (n >> 16) % 10 < 5 {
        a.pisca_at = anim::now();
        return;
    }
    a.cena = match (n >> 8) % 5 {
        0 => Cena::Olha,
        1 => Cena::Acena,
        2 => Cena::Estica,
        3 => Cena::Pula,
        _ => Cena::Boceja,
    };
    a.cena_at = anim::now();
}

/// a aba Assistente: as cinco listas em fichas no alto e a lista escolhida embaixo (4 linhas; a roda rola). Clique no
/// círculo marca a tarefa/o hábito de hoje; botão direito apaga o item. Os itens novos vêm pela voz (Win+J)
const IA_LINHAS: usize = 4;
/// o Início (saudação, nível, resumo do dia); as listas são 0 Conversa, 1 Tarefas, 2 Lembretes, 3 Hábitos, 4 Memória
/// (um mapa), 6 Rotinas; 7 Personalizar só no painel
const SUB_INICIO: usize = 5;
const SUB_MEMORIA: usize = 4;
const SUB_ROTINAS: usize = 6;
const SUB_PERSONALIZAR: usize = 7;
/// a ordem das fichas na tela: o Início primeiro
const SUB_ORDEM: [usize; 7] = [SUB_INICIO, 0, 1, 2, 3, 4, SUB_ROTINAS];
/// linhas à vista nas listas (no painel, mais)
fn linhas() -> usize {
    let n = ia().linhas;
    if n == 0 { IA_LINHAS } else { n }
}
fn ia_qtd(sub: usize) -> usize {
    let d = crate::assistente::dados();
    match sub {
        SUB_INICIO => 0,
        0 => ia().hist.len() * 2,
        1 => d.tarefas.len(),
        2 => d.lembretes.iter().filter(|l| !l.avisado).count(),
        3 => d.habitos.len(),
        SUB_MEMORIA => d.memoria.len(),
        SUB_ROTINAS => d.rotinas.len(),
        _ => 0,
    }
}
/// a ordem das tarefas na tela: abertas primeiro (índices na lista de verdade)
fn ia_ordem_tarefas() -> Vec<usize> {
    let t = &crate::assistente::dados().tarefas;
    let mut v: Vec<usize> = (0..t.len()).filter(|&i| !t[i].feita).collect();
    v.extend((0..t.len()).rev().filter(|&i| t[i].feita));
    v
}
fn ia_ordem_lembretes() -> Vec<usize> {
    let l = &crate::assistente::dados().lembretes;
    (0..l.len()).filter(|&i| !l[i].avisado).collect()
}
/// a resposta guardada sem as linhas @ (a conversa mostra só a fala)
fn sem_comandos(t: &str) -> String {
    t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('@')).collect::<Vec<_>>().join(" ")
}
/// o Início: o mascote grande com o nível, a saudação e o resumo do dia (agenda, tarefas, hábitos, próximo lembrete)
unsafe fn draw_inicio(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, l: f32, r: f32, y: f32) {
    let f = fonts();
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    if ia().mascote {
        draw_mascote(dc, br, pt(l + 24.0, y + 26.0), 38.0, Humor::Parado, 0.0, Adereco::Nada, -1.0);
    } else {
        br.SetColor(&tinta(&col(ac.r, ac.g, ac.b, 0.25)));
        dc.FillEllipse(&ell(pt(l + 24.0, y + 26.0), 18.0, 18.0), br);
        sym(dc, br, "sparkles", rf(l + 14.0, y + 16.0, l + 34.0, y + 36.0), WHITE);
    }
    let xp = crate::assistente::xp();
    text(dc, br, &format!("{} {}", tr("Nv"), crate::assistente::nivel(xp)), &f.small_c, rf(l, y + 50.0, l + 48.0, y + 62.0), WHITE);
    draw_progress(dc, br, rf(l + 6.0, y + 64.0, l + 42.0, y + 67.0), crate::assistente::progresso_nivel(xp));
    let x = l + 58.0;
    let hora = unsafe { comum::windows::Win32::System::SystemInformation::GetLocalTime() }.wHour;
    let oi = if hora < 12 { "Bom dia" } else if hora < 18 { "Boa tarde" } else { "Boa noite" };
    let nome = crate::assistente::primeiro_nome();
    text(dc, br, &format!("{}{}!", tr(oi), if nome.is_empty() { String::new() } else { format!(", {nome}") }), &f.title, rf(x, y, r, y + 17.0), WHITE);
    let linha = |yy: f32, s_: &str, c: Cor, t: String| {
        sym(dc, br, s_, rf(x, yy + 2.0, x + 11.0, yy + 13.0), c);
        text(dc, br, &t, &f.sub, rf(x + 16.0, yy, r, yy + 15.0), GRAY);
    };
    let rs = crate::assistente::resumo();
    linha(y + 19.0, "calendar", RED, if rs.eventos_hoje == 0 { tr("Agenda livre hoje") } else { format!("{} {}{}", rs.eventos_hoje, tr(if rs.eventos_hoje == 1 { "evento hoje" } else { "eventos hoje" }), if rs.proximo_evento.is_empty() { String::new() } else { format!(" · {}", rs.proximo_evento) }) });
    linha(y + 34.0, "checklist", GREEN, format!("{} {}", rs.tarefas_abertas, tr(if rs.tarefas_abertas == 1 { "tarefa aberta" } else { "tarefas abertas" })));
    linha(y + 49.0, "calendar.badge.clock", ORANGE, format!("{}/{} {}", rs.habitos_hoje, rs.habitos, tr("hábitos hoje")));
    linha(y + 64.0, "bell.badge.fill", ac, if rs.proximo_lembrete.is_empty() { tr("Nenhum lembrete") } else { rs.proximo_lembrete.clone() });
}
unsafe fn draw_assist(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, y0: f32) {
    let a = ia();
    let f = fonts();
    let (l, r) = (b.left + 10.0, b.right - 10.0);
    const NOMES: [&str; 8] = ["Conversa", "Tarefas", "Lembretes", "Hábitos", "Memória", "Início", "Rotinas", "Personalizar"];
    const ICONES: [&str; 8] = ["captions.bubble.fill", "checklist", "bell.badge.fill", "calendar.badge.clock", "pin.fill", "sparkles", "arrow.counterclockwise", "slider.horizontal.3"];
    if a.sub == SUB_PERSONALIZAR || a.sub == SUB_CONTROLE || a.sub == SUB_AJUSTES {
        a.sub = SUB_INICIO; // Personalizar só no painel
    }
    a.linhas = IA_LINHAS;
    for (i, &sub) in SUB_ORDEM.iter().enumerate() {
        // fichas com os símbolos; o nome da escolhida à direita
        let rr_ = rf(l + i as f32 * 28.0, y0, l + i as f32 * 28.0 + 25.0, y0 + 18.0);
        let on = a.sub == sub;
        if on || hover(HitId::IaSub, i as i32) {
            chip(dc, br, rr_, chip_r(18.0), if on { 1.0 } else { 0.0 });
        }
        sym(dc, br, ICONES[sub], around((rr_.left + rr_.right) / 2.0, (rr_.top + rr_.bottom) / 2.0, 12.0, 11.0), if on { WHITE } else { GRAY });
        add_hit(HitId::IaSub, rr_, i as i32);
    }
    text(dc, br, &tr(NOMES[a.sub]), &f.small_r, rf(l + SUB_ORDEM.len() as f32 * 28.0, y0, r, y0 + 18.0), WHITE);
    if a.sub == SUB_INICIO {
        draw_inicio(dc, br, l, r, y0 + 22.0);
        return;
    }
    if a.sub == SUB_MEMORIA {
        draw_memoria(dc, br, rf(l, y0 + 22.0, r, y0 + 22.0 + IA_LINHAS as f32 * 20.0));
        return;
    }
    draw_lista(dc, br, l, r, y0 + 22.0);
}
/// uma lista do assistente (conversa, tarefas, lembretes, hábitos, rotinas) a partir de y0; linhas() linhas à vista
unsafe fn draw_lista(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, l: f32, r: f32, y0: f32) {
    let a = ia();
    let f = fonts();
    let row_h = 20.0;
    let mut y = y0;
    let n = ia_qtd(a.sub);
    let top = a.rol[a.sub].min(n.saturating_sub(linhas()));
    a.rol[a.sub] = top;
    if n == 0 {
        const VAZIO: [&str; 7] = ["Aperte Win+J e fale com a IA.", "Sem tarefas. Diga: “anota comprar pão”.", "Sem lembretes. Diga: “me lembra às 15h de ligar pro João”.", "Sem hábitos. Diga: “cria o hábito beber água”.", "Nada guardado. Diga: “lembra que eu prefiro respostas curtas”.", "", "Sem rotinas. Diga: “quando eu disser bom dia, toca minha playlist”."];
        text(dc, br, &tr(VAZIO[a.sub.min(6)]), &f.small_c, rf(l, y + 18.0, r, y + 36.0), GRAY);
        return;
    }
    if n > linhas() {
        // barrinha de rolagem fina à direita
        let (t0, t1) = (y, y + linhas() as f32 * row_h - 2.0);
        let th = ((t1 - t0) * linhas() as f32 / n as f32).max(10.0);
        let ty = t0 + (t1 - t0 - th) * top as f32 / (n - linhas()).max(1) as f32;
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.30)));
        dc.FillRoundedRectangle(&comum::rr(rf(r - 3.0, ty, r, ty + th), 1.5, 1.5), br);
    }
    let rr_max = r - if n > linhas() { 7.0 } else { 0.0 };
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    let circulo = |rw: RectF, feito: bool, k: usize| {
        let cc = pt(rw.left + 9.0, (rw.top + rw.bottom) / 2.0);
        if feito {
            br.SetColor(&tinta(&GREEN));
            dc.FillEllipse(&ell(cc, 6.0, 6.0), br);
            br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.85)));
            draw_polyline(dc, br, &[pt(cc.x - 3.0, cc.y), pt(cc.x - 1.0, cc.y + 2.5), pt(cc.x + 3.2, cc.y - 2.5)], 1.5, false, None);
        } else {
            br.SetColor(&tinta(&if hover(HitId::IaItem, k as i32) { ac } else { GRAY }));
            dc.DrawEllipse(&ell(cc, 5.5, 5.5), br, 1.3, None);
        }
    };
    let d = crate::assistente::dados();
    let hoje = crate::assistente::hoje();
    for k in top..n.min(top + linhas()) {
        let rw = rf(l, y, rr_max, y + row_h - 2.0);
        if hover(HitId::IaItem, k as i32) {
            chip(dc, br, rw, chip_r(row_h - 2.0) * 0.8, 0.0);
        }
        let t: String;
        let (mut dir, mut cor, mut tx) = (String::new(), WHITE, rw.left + 6.0);
        let (mut dir_cor, mut atrasada) = (GRAY, false);
        let mut riscada = false;
        match a.sub {
            0 => {
                let (u, rsp) = &a.hist[k / 2];
                let eu = k % 2 == 0;
                t = if eu { u.clone() } else { sem_comandos(rsp) };
                cor = if eu { GRAY } else { WHITE };
                text(dc, br, &if eu { tr("Você") } else { a.nome.clone() }, &f.small, rf(tx, rw.top, tx + 58.0, rw.bottom), if eu { GRAY2 } else { ac });
                tx += 60.0;
            }
            1 => {
                let x = &d.tarefas[ia_ordem_tarefas()[k]];
                circulo(rw, x.feita, k);
                tx += 16.0;
                t = x.texto.clone();
                cor = if x.feita { GRAY2 } else { WHITE };
                riscada = x.feita;
                if !x.prazo.is_empty() {
                    let (dd, at) = crate::assistente::prazo_texto(&x.prazo, x.feita);
                    dir = dd;
                    atrasada = at;
                    if at {
                        dir_cor = RED;
                    }
                }
            }
            2 => {
                let x = &d.lembretes[ia_ordem_lembretes()[k]];
                dir = if x.quando.get(..10) == Some(hoje.as_str()) { x.quando[11..].to_string() } else { format!("{}/{} {}", &x.quando[8..10], &x.quando[5..7], &x.quando[11..]) };
                sym(dc, br, "bell.badge.fill", rf(rw.left + 3.0, rw.top + 3.0, rw.left + 14.0, rw.bottom - 3.0), ORANGE);
                tx += 16.0;
                t = x.texto.clone();
            }
            3 => {
                let x = &d.habitos[k];
                circulo(rw, x.dias.contains(&hoje), k);
                tx += 16.0;
                t = x.nome.clone();
                let seq = crate::assistente::sequencia(x);
                dir = format!("{seq} {}", if seq == 1 { tr("dia") } else { tr("dias") });
            }
            _ => {
                // as rotinas
                let ro = &d.rotinas[k];
                sym(dc, br, "arrow.counterclockwise", rf(rw.left + 3.0, rw.top + 3.0, rw.left + 14.0, rw.bottom - 3.0), ORANGE);
                t = format!("“{}” → {}", ro.gatilho, ro.acao);
                tx += 16.0;
            }
        }
        let t = t.replace(['\r', '\n', '\t'], " ");
        let dw = if dir.is_empty() { 0.0 } else if atrasada { 92.0 } else { 64.0 };
        if !dir.is_empty() {
            text(dc, br, &dir, &f.small_r, rf(rw.right - dw - 4.0, rw.top, rw.right - 4.0, rw.bottom), dir_cor);
        }
        text(dc, br, &t, &f.sub, rf(tx, rw.top, rw.right - dw - 6.0, rw.bottom), cor);
        if riscada {
            br.SetColor(&tinta(&GRAY2));
            let my = (rw.top + rw.bottom) / 2.0;
            dc.DrawLine(pt(tx, my), pt((rw.right - dw - 6.0).min(tx + 6.5 * t.chars().count() as f32), my), br, 1.0, None);
        }
        add_hit(HitId::IaItem, rw, k as i32);
        y += row_h;
    }
}
/// clique num item (marca a tarefa ou o hábito de hoje) e botão direito (apaga)
fn ia_item(k: usize, apagar: bool) {
    let a = ia();
    let d = crate::assistente::dados();
    let mut mudou = false;
    match a.sub {
        1 => {
            if let Some(&i) = ia_ordem_tarefas().get(k) {
                if apagar {
                    d.tarefas.remove(i);
                } else {
                    d.tarefas[i].feita = !d.tarefas[i].feita;
                    if d.tarefas[i].feita {
                        crate::assistente::ganha_xp(10);
                    }
                }
                mudou = true;
            }
        }
        2 => {
            if let (true, Some(&i)) = (apagar, ia_ordem_lembretes().get(k)) {
                d.lembretes.remove(i);
                mudou = true;
            }
        }
        3 => {
            if k < d.habitos.len() {
                if apagar {
                    d.habitos.remove(k);
                } else {
                    let h0 = crate::assistente::hoje();
                    let dias = &mut d.habitos[k].dias;
                    match dias.iter().position(|x| *x == h0) {
                        Some(p) => {
                            dias.remove(p);
                        }
                        None => {
                            dias.push(h0);
                            crate::assistente::ganha_xp(8);
                        }
                    }
                }
                mudou = true;
            }
        }
        SUB_MEMORIA => {
            if apagar && k < d.memoria.len() {
                d.memoria.remove(k);
                mudou = true;
            }
        }
        SUB_ROTINAS => {
            if apagar && k < d.rotinas.len() {
                d.rotinas.remove(k);
                mudou = true;
            }
        }
        _ => {
            if apagar {
                a.hist.clear();
                conversa_limpa();
            }
        }
    }
    if mudou {
        crate::assistente::salva();
    }
}
unsafe fn draw_ia(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let a = ia();
    let f = fonts();
    let top = b.top + if notch() { st.bar_pt } else { 0.0 };
    let cy = top + IA_ROW / 2.0 - if notch() { 2.0 } else { 0.0 };
    let now = (anim::now() / 1000.0) as f32;
    let falando = crate::voz::falando();
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    let oc = if a.fase == IaFase::Ouvindo { RED } else if a.erro { ORANGE } else { ac };
    let ox = b.left + 16.0 + if a.mascote { 21.0 } else { 12.0 }; // com o mascote: um palco maior à esquerda
    let lv = if a.fase == IaFase::Ouvindo || (a.fase == IaFase::Resposta && falando) { a.bars[0].max(a.bars[2]).max(a.bars[4]) } else { 0.0 };
    let pulse = 0.5 + 0.5 * (now * if a.fase == IaFase::Pensando { 6.0 } else { 2.5 }).sin();
    br.SetColor(&tinta(&col(oc.r, oc.g, oc.b, 0.16 + 0.10 * pulse)));
    dc.FillEllipse(&ell(pt(ox, cy), 13.0 + lv * 3.0, 13.0 + lv * 3.0), br);
    let branco = col(1.0, 1.0, 1.0, 1.0);
    if a.mascote {
        // o mascote no lugar da bolinha, com o humor da fase
        let hm = match a.fase {
            IaFase::Ouvindo if anim::now() - a.fase_at < 650.0 => Humor::Surpreso,
            IaFase::Ouvindo => Humor::Ouvindo,
            IaFase::Pensando => Humor::Pensando,
            _ if a.erro => Humor::Erro,
            _ if falando => Humor::Falando,
            _ if !a.feito.is_empty() => Humor::Feliz,
            _ => Humor::Parado,
        };
        let ad = if a.fase == IaFase::Resposta && !a.erro { a.adereco } else { Adereco::Nada };
        let hm = if ad != Adereco::Nada && hm == Humor::Feliz { Humor::Parado } else { hm }; // com adereço, a cara de quem está fazendo
        let hm = match a.emocao {
            Some(e) if ad == Adereco::Nada && a.fase == IaFase::Resposta && !a.erro && matches!(hm, Humor::Falando | Humor::Parado | Humor::Feliz) => e,
            _ => hm,
        };
        let prog = if ad == Adereco::Relogio && st.t_run && st.t_total > 0.0 { (timer_left() / st.t_total) as f32 } else { -1.0 };
        draw_mascote(dc, br, pt(ox, cy + 1.0), 38.0, hm, lv, ad, prog);
    } else {
        br.SetColor(&tinta(&col(oc.r, oc.g, oc.b, 0.95)));
        dc.FillEllipse(&ell(pt(ox, cy), 10.0, 10.0), br);
        if a.fase == IaFase::Ouvindo {
            sym(dc, br, "microphone.fill", rf(ox - 5.0, cy - 6.0, ox + 5.0, cy + 6.0), branco);
        } else if a.erro {
            sym(dc, br, "info.circle.fill", rf(ox - 6.0, cy - 6.0, ox + 6.0, cy + 6.0), branco);
        } else {
            sym(dc, br, if falando { "waveform" } else { "sparkles" }, rf(ox - 6.0, cy - 6.0, ox + 6.0, cy + 6.0), branco);
        }
    }
    if a.fase == IaFase::Resposta {
        add_hit(HitId::IaMic, rf(ox - 13.0, cy - 13.0, ox + 13.0, cy + 13.0), 0); // a bolinha: falar de novo
    }
    // o X
    let xr = rf(b.right - 34.0, cy - 10.0, b.right - 14.0, cy + 10.0);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if st.press_hit == HitId::IaX { 0.22 } else if hover(HitId::IaX, 0) { 0.13 } else { 0.08 })));
    dc.FillEllipse(&ell(pt((xr.left + xr.right) / 2.0, cy), 10.0, 10.0), br);
    let cx = (xr.left + xr.right) / 2.0;
    let k = 3.6;
    br.SetColor(&tinta(&if hover(HitId::IaX, 0) { WHITE } else { GRAY }));
    draw_strokes(dc, br, &[(pt(cx - k, cy - k), pt(cx + k, cy + k)), (pt(cx - k, cy + k), pt(cx + k, cy - k))], 1.6, None);
    add_hit(HitId::IaX, xr, 0);
    let mut zr = xr.left - 10.0;
    if st.on {
        // abrir o assistente inteiro (como o ↗ do app do vídeo): a ilha aberta na aba Assistente, ou o painel
        let er = rf(xr.left - 26.0, cy - 10.0, xr.left - 6.0, cy + 10.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hover(HitId::IaExp, 0) { 0.13 } else { 0.08 })));
        dc.FillEllipse(&ell(pt((er.left + er.right) / 2.0, cy), 10.0, 10.0), br);
        sym(dc, br, "sidebar.left", around((er.left + er.right) / 2.0, cy, 11.0, 10.0), if hover(HitId::IaExp, 0) { WHITE } else { GRAY });
        add_hit(HitId::IaExp, er, 0);
        zr = er.left - 8.0;
    }
    // barrinhas (ouvindo: o microfone; falando: a voz) ou os três pontinhos (pensando)
    let zl = zr - 30.0;
    if a.fase == IaFase::Pensando {
        // os pontinhos pulando em onda, nas cores da Siri, e as luzes em órbita do mascote
        pensando_pontos(dc, br, zl + 6.0, cy + 2.0, 1.0);
        if a.mascote {
            orbita(dc, br, pt(ox, cy - 1.0), 24.0);
        }
    } else if a.fase == IaFase::Ouvindo || falando {
        br.SetColor(&tinta(&if a.fase == IaFase::Ouvindo { RED } else { ac }));
        let mut x = zl + 2.0;
        for i in 0..5 {
            let h = (a.bars[i] * 18.0).max(3.0);
            dc.FillRoundedRectangle(&comum::rr(rf(x, cy - h / 2.0, x + 3.0, cy + h / 2.0), 1.5, 1.5), br);
            x += 5.5;
        }
    }
    // o texto da linha
    let linha = rf(ox + if a.mascote { 50.0 } else { 23.0 }, cy - 9.0, zl - 6.0, cy + 9.0);
    match a.fase {
        IaFase::Ouvindo => {
            let n = a.ouvido.chars().count();
            if n == 0 {
                text(dc, br, &tr("Ouvindo…"), &f.title, linha, GRAY);
            } else {
                // o fim do que está sendo dito fica à vista
                let t = if n > 44 { format!("…{}", a.ouvido.chars().skip(n - 43).collect::<String>()) } else { a.ouvido.clone() };
                text(dc, br, &t, &f.title, linha, WHITE);
            }
        }
        IaFase::Pensando => text(dc, br, &a.ouvido.clone(), &f.title, linha, WHITE),
        _ => {
            if !a.feito.is_empty() {
                text(dc, br, &a.feito.clone(), &f.title, linha, GREEN);
            } else {
                text(dc, br, &a.ouvido.clone(), &f.sub, linha, GRAY);
            }
            if let (Some(tf), false) = (a.tf_resp.as_ref(), a.resp.is_empty()) {
                let e = if anim::reduce_motion() { 1.0 } else { anim::ease_out((((anim::now() - a.fase_at - 60.0) / 260.0).clamp(0.0, 1.0)) as f32) };
                let y = top + IA_ROW - 2.0 + (1.0 - e) * 6.0;
                br.SetColor(&tinta(&col(1.0, 1.0, 1.0, e)));
                dc.DrawText(&w(&a.resp), tf, &rf(b.left + 16.0, y, b.right - 16.0, y + a.resp_h), br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    }
}
// ---- a Memória como um mapa (o "cérebro" do app do vídeo): a pessoa no meio, as categorias em volta e cada lembrança
// pendurada na sua; passar o ponteiro mostra a lembrança inteira, botão direito apaga. A categoria vem da própria IA
// ("@remember [People] ...") ou, sem ela, de palavras do texto. (O mesmo do C++.)
const MEM_CAT: [(&str, Cor); 6] = [
    ("Pessoas", col(1.0, 0.42, 0.62, 1.0)),
    ("Trabalho", col(0.38, 0.62, 1.0, 1.0)),
    ("Gostos", col(1.0, 0.72, 0.25, 1.0)),
    ("Saúde", col(0.32, 0.82, 0.5, 1.0)),
    ("Lugares", col(0.3, 0.8, 0.88, 1.0)),
    ("Outras coisas", col(0.72, 0.72, 0.78, 1.0)),
];
fn mem_cat(m: &str) -> usize {
    let tem = |x: &str, l: &[&str]| l.iter().any(|w| x.contains(w));
    if let (Some(rest), true) = (m.strip_prefix('['), m.contains(']')) {
        let tag = format!(" {}", simples(&rest[..rest.find(']').unwrap_or(0)]));
        if tem(&tag, &[" people", " pesso", " person", " family", " famil"]) {
            return 0;
        }
        if tem(&tag, &[" work", " trabalh", " job"]) {
            return 1;
        }
        if tem(&tag, &[" like", " gosto", " prefer"]) {
            return 2;
        }
        if tem(&tag, &[" health", " saude"]) {
            return 3;
        }
        if tem(&tag, &[" place", " lugar"]) {
            return 4;
        }
        if tem(&tag, &[" other", " outr"]) {
            return 5;
        }
    }
    let t = format!(" {} ", simples(m));
    if tem(&t, &[" mae ", " pai ", " esposa", " marido", " namorad", " filh", " irma", " amig", " familia", " avo ", " tia ", " tio ", " primo", " prima", " mother", " father", " wife", " husband", " girlfriend", " boyfriend", " son ", " daughter", " sister", " brother", " friend", " family"]) {
        return 0;
    }
    if tem(&t, &[" trabalh", " empresa", " cnpj", " cliente", " emprego", " chefe", " reuniao", " escritorio", " projeto", " negocio", " empreend", " work", " job ", " company", " boss", " client", " office", " business"]) {
        return 1;
    }
    if tem(&t, &[" saude", " alerg", " remedio", " medic", " dieta", " academia", " treino", " dorm", " peso ", " vegetarian", " vegan", " health", " allerg", " gym", " sleep"]) {
        return 3;
    }
    if tem(&t, &[" gosta", " prefer", " favorit", " adora", " odeia", " curte", " like", " love", " hate", " enjoy"]) {
        return 2;
    }
    if tem(&t, &[" mora ", " cidade", " endereco", " bairro", " casa ", " lives", " city", " address", " home "]) {
        return 4;
    }
    5
}
/// sem a etiqueta [Categoria] do começo
fn mem_texto(m: &str) -> String {
    if m.starts_with('[') {
        if let Some(z) = m.find(']') {
            return m[z + 1..].trim_start().to_string();
        }
    }
    m.to_string()
}
unsafe fn draw_memoria(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF) {
    let f = fonts();
    let mem = &crate::assistente::dados().memoria;
    if mem.is_empty() {
        let my = (r.top + r.bottom) / 2.0;
        text(dc, br, &tr("Nada guardado. Diga: “lembra que eu prefiro respostas curtas”."), &f.small_c, rf(r.left, my - 9.0, r.right, my + 9.0), GRAY);
        return;
    }
    let pi = std::f32::consts::PI;
    let grande = r.right - r.left > 400.0;
    let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0 - if grande { 10.0 } else { 3.0 });
    let n = mem.len().min(if grande { 48 } else { 24 });
    let cat: Vec<usize> = mem[..n].iter().map(|m| mem_cat(m)).collect();
    let mut usadas = [0usize; 6];
    for &k in &cat {
        usadas[k] += 1;
    }
    let cs: Vec<usize> = (0..6).filter(|&k| usadas[k] > 0).collect();
    let rx = (r.right - r.left) * if grande { 0.24 } else { 0.30 };
    let ry = (r.bottom - r.top) * if grande { 0.24 } else { 0.20 };
    let lr = (r.right - r.left).min(r.bottom - r.top) * if grande { 0.17 } else { 0.24 };
    let mut pc = [pt(0.0, 0.0); 6];
    let mut ang = [0.0f32; 6];
    for (j, &k) in cs.iter().enumerate() {
        let a = -pi / 2.0 + j as f32 / cs.len() as f32 * 2.0 * pi + if cs.len() > 1 { 0.35 } else { 0.0 };
        ang[k] = a;
        pc[k] = pt(cx + a.cos() * rx, cy + a.sin() * ry);
    }
    // as lembranças num leque virado para fora da categoria (achatado: a área é larga)
    let mut vistos = [0usize; 6];
    let pf: Vec<Ponto> = cat
        .iter()
        .map(|&k| {
            let (m, j) = (usadas[k], vistos[k]);
            vistos[k] += 1;
            let esp = (2.6 / m.max(1) as f32).min(0.55);
            let a = ang[k] + (j as f32 - (m as f32 - 1.0) / 2.0) * esp;
            let d = lr * (0.85 + 0.3 * (j % 2) as f32);
            pt(pc[k].x + a.cos() * d * 1.6, pc[k].y + a.sin() * d)
        })
        .collect();
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.22)));
    for &k in &cs {
        dc.DrawLine(pt(cx, cy), pc[k], br, 1.2, None);
    }
    for i in 0..n {
        let c = MEM_CAT[cat[i]].1;
        br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.32)));
        dc.DrawLine(pc[cat[i]], pf[i], br, 0.9, None);
    }
    let st = s();
    let hov = if st.hover_hit == HitId::IaItem && st.tab == TAB_IA && ia().sub == SUB_MEMORIA && (st.hover_arg as usize) < n && st.hover_arg >= 0 { st.hover_arg } else { -1 };
    for i in 0..n {
        let c = MEM_CAT[cat[i]].1;
        let rr = if i as i32 == hov { 4.5 } else { 3.0 };
        br.SetColor(&tinta(&c));
        dc.FillEllipse(&ell(pf[i], rr, rr), br);
        if grande {
            let mut t = mem_texto(&mem[i]);
            if t.chars().count() > 24 {
                t = format!("{}…", t.chars().take(23).collect::<String>());
            }
            let esq = pf[i].x < cx;
            let q = if esq { rf(pf[i].x - 140.0, pf[i].y - 7.0, pf[i].x - 6.0, pf[i].y + 7.0) } else { rf(pf[i].x + 6.0, pf[i].y - 7.0, pf[i].x + 140.0, pf[i].y + 7.0) };
            text(dc, br, &t, if esq { &f.small_r } else { &f.small }, q, if i as i32 == hov { WHITE } else { GRAY });
        }
        add_hit(HitId::IaItem, rf(pf[i].x - 7.0, pf[i].y - 7.0, pf[i].x + 7.0, pf[i].y + 7.0), i as i32);
    }
    for &k in &cs {
        let c = MEM_CAT[k].1;
        br.SetColor(&tinta(&col(c.r, c.g, c.b, 0.25)));
        dc.FillEllipse(&ell(pc[k], 9.0, 9.0), br);
        br.SetColor(&tinta(&c));
        dc.FillEllipse(&ell(pc[k], 5.0, 5.0), br);
        if grande || hov < 0 {
            text(dc, br, &tr(MEM_CAT[k].0), &f.small_c, rf(pc[k].x - 60.0, pc[k].y + 7.0, pc[k].x + 60.0, pc[k].y + 20.0), WHITE);
        }
    }
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.16)));
    dc.FillEllipse(&ell(pt(cx, cy), 11.0, 11.0), br);
    br.SetColor(&tinta(&WHITE));
    dc.FillEllipse(&ell(pt(cx, cy), 6.0, 6.0), br);
    let nome = crate::assistente::primeiro_nome();
    if grande || hov < 0 {
        text(dc, br, &if nome.is_empty() { tr("Você") } else { nome }, &f.small_c, rf(cx - 60.0, cy + 8.0, cx + 60.0, cy + 21.0), WHITE);
    }
    if hov >= 0 {
        // a lembrança sob o ponteiro, inteira, embaixo
        let cap = rf(r.left, r.bottom - 18.0, r.right, r.bottom);
        chip(dc, br, cap, chip_r(18.0), 1.0);
        text(dc, br, &mem_texto(&mem[hov as usize]), &f.sub, rf(cap.left + 8.0, cap.top + 1.0, cap.right - 8.0, cap.bottom - 1.0), WHITE);
    } else if grande {
        text(dc, br, &format!("{} {}", mem.len(), tr(if mem.len() == 1 { "lembrança" } else { "lembranças" })), &f.small_r, rf(r.right - 160.0, r.bottom - 14.0, r.right, r.bottom), GRAY);
    }
}

// ---- o volume do app que está tocando (pedido de 01/12/2026: "diminuir o volume do Spotify diretamente"): as sessões de
// áudio do Windows (o mesmo do Mixer de Volume) cujo processo tem o nome no AUMID da mídia ("Spotify.exe",
// "SpotifyAB.SpotifyMusic_...!Spotify", "Chrome", "MSEdge"...). Lido no máximo 1x por segundo. (O mesmo do C++.)
#[derive(Default)]
struct AppVolume {
    aumid: String,
    nome: String,
    v: f32,
    tem: bool,
    mudo: bool,
    /// nenhuma sessão do app no mixer: a barra mexe no volume geral do Windows (para o volume nunca sumir do painel)
    geral: bool,
    at: u64,
}
static APPVOL: Global<Option<AppVolume>> = Global::new(None);
fn av() -> &'static mut AppVolume {
    APPVOL.get().get_or_insert_with(AppVolume::default)
}
fn sessoes_do_app(aumid: &str, mut f: impl FnMut(&ISimpleAudioVolume, &str)) -> usize {
    let alvo = aumid.to_lowercase();
    let mut achou = 0;
    if alvo.is_empty() {
        return 0;
    }
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return 0 };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else { return 0 };
        let Ok(mg) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return 0 };
        let Ok(se) = mg.GetSessionEnumerator() else { return 0 };
        for i in 0..se.GetCount().unwrap_or(0) {
            let Ok(c) = se.GetSession(i) else { continue };
            let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
            let pid = c2.GetProcessId().unwrap_or(0);
            let mut nome = String::new();
            if pid != 0 {
                if let Ok(ph) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut b = [0u16; 260];
                    let mut n = b.len() as u32;
                    if QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
                        let full = String::from_utf16_lossy(&b[..n as usize]);
                        nome = full.rsplit('\\').next().unwrap_or("").to_string();
                        if nome.to_lowercase().ends_with(".exe") {
                            nome.truncate(nome.len() - 4);
                        }
                    }
                    let _ = CloseHandle(ph);
                }
            }
            let pkg_match = c2.GetSessionIdentifier().ok().map(|sid| {
                let s_low = sid.to_string().unwrap_or_default().to_lowercase();
                CoTaskMemFree(Some(sid.0 as *const _));
                let pkg = alvo.split('!').next().unwrap_or(&alvo);
                !pkg.is_empty() && s_low.contains(pkg)
            }).unwrap_or(false);
            if (nome.chars().count() >= 3 && alvo.contains(&nome.to_lowercase())) || pkg_match {
                if let Ok(sv) = c.cast::<ISimpleAudioVolume>() {
                    f(&sv, &nome);
                    achou += 1;
                }
            }
        }
    }
    achou
}
/// o volume geral do Windows (o alto-falante padrão): a reserva quando o app não tem sessão no mixer
fn volume_geral() -> Option<comum::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume> {
    unsafe {
        let en = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}
// Keep session enumeration and cross-process audio calls off the render thread.
static VOLUME_RESULT: std::sync::Mutex<Option<AppVolume>> = std::sync::Mutex::new(None);
fn read_player_volume(aumid: String, at: u64) -> AppVolume {
    let mut result = AppVolume { aumid, at, ..Default::default() };
    sessoes_do_app(&result.aumid, |sv, name| unsafe {
        if result.tem { return; }
        result.v = sv.GetMasterVolume().unwrap_or(1.0);
        result.mudo = sv.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        result.nome = name.to_string();
        result.tem = true;
    });
    if !result.tem && !result.aumid.is_empty() {
        if let Some(ev) = volume_geral() {
            unsafe {
                result.v = ev.GetMasterVolumeLevelScalar().unwrap_or(1.0);
                result.mudo = ev.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            }
            result.tem = true;
            result.geral = true;
        }
    }
    result
}
fn app_vol_le() {
    static WORKER: std::sync::OnceLock<std::sync::mpsc::SyncSender<(String, u64)>> = std::sync::OnceLock::new();
    let id = &s().m.aumid;
    let a = av();
    let now = unsafe { GetTickCount64() };
    if a.aumid != *id {
        *a = AppVolume { aumid: id.clone(), ..Default::default() };
    }
    if id.is_empty() || now.saturating_sub(a.at) < 1000 || s().foto.is_some() { return; }
    let sender = WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            for (id, at) in rx {
                let value = read_player_volume(id, at);
                *VOLUME_RESULT.lock().unwrap() = Some(value);
                post(WM_IL_VOLUME_READY, 0, 0);
            }
            if com.is_ok() { unsafe { CoUninitialize() }; }
        });
        tx
    });
    if sender.try_send((id.clone(), now)).is_ok() { a.at = now; }
}
/// o Spotify tocando com o slider de volume dele achado pela UI Automation: o volume vai para o próprio app
fn spotify_no_comando() -> bool {
    s().m.has && s().m.aumid.to_lowercase().contains("spotify") && crate::spotify::ativo()
}
fn app_vol_poe(v: f32) {
    let v = v.clamp(0.0, 1.0);
    px_vol_pede(v); // a barra mostra o valor pedido até o app confirmar (sem pular de volta no arrasto)
    if spotify_no_comando() {
        crate::spotify::pede_volume(v);
        return;
    }
    let n = sessoes_do_app(&s().m.aumid.clone(), |sv, _| unsafe {
        let _ = sv.SetMasterVolume(v, std::ptr::null());
        if v > 0.0 {
            let _ = sv.SetMute(false, std::ptr::null());
        }
    });
    let n = if n == 0 {
        volume_geral().map_or(0, |ev| unsafe {
            let _ = ev.SetMasterVolumeLevelScalar(v, std::ptr::null());
            if v > 0.0 {
                let _ = ev.SetMute(false, std::ptr::null());
            }
            1
        })
    } else {
        n
    };
    if n > 0 {
        let a = av();
        a.v = v;
        a.mudo = false;
        a.at = unsafe { GetTickCount64() };
    }
}
fn app_vol_mudo() {
    if spotify_no_comando() {
        // pela API não há "mudo": vai a 0 e volta ao volume de antes
        static ANTES: Global<f32> = Global::new(0.5);
        let cur = crate::spotify::volume().unwrap_or(0.5);
        if cur > 0.005 {
            *ANTES.get() = cur;
            crate::spotify::pede_volume(0.0);
        } else {
            crate::spotify::pede_volume(ANTES.get().max(0.1));
        }
        return;
    }
    let m = !av().mudo;
    let mut n = sessoes_do_app(&s().m.aumid.clone(), |sv, _| unsafe {
        let _ = sv.SetMute(m, std::ptr::null());
    });
    if n == 0 {
        if let Some(ev) = volume_geral() {
            n = unsafe { ev.SetMute(m, std::ptr::null()) }.is_ok() as usize;
        }
    }
    if n > 0 {
        av().mudo = m;
        av().at = unsafe { GetTickCount64() };
    }
}
/// o clique ou o arrasto na barra do volume: a fração pela barra de verdade (a área de clique tem folga dos lados, e o
/// volume saía deslocado; 01/12/2026)
fn app_vol_do_ponto(p: Ponto) {
    if notch() && s().hub_music {
        if let Some(h) = s().hits.iter().find(|h| h.id == HitId::AppVol && h.r.right > h.r.left).copied() {
            app_vol_poe((p.x - h.r.left) / (h.r.right - h.r.left));
            return;
        }
    }
    if let Some(f) = px_vol_fracao(p) {
        app_vol_poe(f);
    } else if let Some(h) = s().hits.iter().find(|h| h.id == HitId::AppVol && h.r.right > h.r.left).copied() {
        app_vol_poe((p.x - h.r.left) / (h.r.right - h.r.left));
    }
}

// ---- o visual premium do painel (aprovado pelo usuário em 01/12/2026, artboards "Início" e "Música"): ícones em
// quadradinhos com degradê, manchas de cor no fundo, o campo com a borda da Siri, cartões e a música tingida pela capa
/// as cores dos quadradinhos de cada seção (de cima para baixo), na ordem de SECOES
const SECAO_COR: [(u32, u32); 20] = [
    (0xff9f5a, 0xff6a3d),
    (0x5aa9ff, 0x2f6bff),
    (0xff7ab8, 0xe0438f),
    (0x4fd88a, 0x1fae5c),
    (0xffcf4a, 0xff9d00),
    (0xff8a5c, 0xff4d4d),
    (0xfc5c7d, 0xc42b6a),
    (0xfc5c7d, 0xc42b6a),
    (0xffcf4a, 0xff9d00),
    (0x5aa9ff, 0x2f6bff),
    (0x5aa9ff, 0x2f6bff),
    (0x8e8e9a, 0x5b5b66),
    (0x5ac8fa, 0x2f8fff),
    (0xb18cff, 0x7a4dff),
    (0x5ac8fa, 0x2f8fff),
    (0xb18cff, 0x7a4dff),
    (0x5aa9ff, 0x2f6bff),
    (0x8e8e9a, 0x5b5b66),
    (0xb9e957, 0x2a7348),
    (0x38bdf8, 0x2563eb),
];
const fn hexcor(h: u32, a: f32) -> Cor {
    col(((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0, a)
}
fn clarear(c: Cor, k: f32) -> Cor {
    col(c.r + (1.0 - c.r) * k, c.g + (1.0 - c.g) * k, c.b + (1.0 - c.b) * k, c.a)
}
/// as fontes grandes do painel (o "Boa tarde" e o título da música), guardadas por tamanho e peso
fn fonte_painel(tam: f32, peso: DWRITE_FONT_WEIGHT) -> IDWriteTextFormat {
    static F: Global<Option<HashMap<(u32, i32), IDWriteTextFormat>>> = Global::new(None);
    let m = F.get().get_or_insert_with(HashMap::new);
    m.entry(((tam * 10.0) as u32, peso.0)).or_insert_with(|| fmt(tam, peso, DWRITE_TEXT_ALIGNMENT_LEADING, false)).clone()
}
/// um degradê linear de p0 a p1
unsafe fn degrade(dc: &ID2D1DeviceContext, p0: Ponto, p1: Ponto, stops: &[(f32, Cor)]) -> Option<ID2D1LinearGradientBrush> {
    let rt: ID2D1RenderTarget = dc.cast().ok()?;
    let st: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|&(p, c)| D2D1_GRADIENT_STOP { position: p, color: c }).collect();
    let gs = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
    rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: p0, endPoint: p1 }, None, &gs).ok()
}
/// uma mancha radial suave (a cor no centro, sumindo até a borda da elipse)
unsafe fn mancha(dc: &ID2D1DeviceContext, c: Ponto, rx: f32, ry: f32, cor: Cor) {
    let Ok(rt) = dc.cast::<ID2D1RenderTarget>() else { return };
    if let Some(brush) = radial(&rt, &[(0.0, cor), (1.0, col(cor.r, cor.g, cor.b, 0.0))], c, pt(0.0, 0.0), rx, ry) {
        draw_radial_spot(dc, &brush, c, rx, ry);
    }
}
unsafe fn draw_radial_spot(dc: &ID2D1DeviceContext, brush: &ID2D1RadialGradientBrush, center: Ponto, rx: f32, ry: f32) {
    // Clip beyond the transparent edge to avoid visible antialiasing arcs.
    let (x, y) = (center.x, center.y);
    dc.PushAxisAlignedClip(&rf(x - rx - 1.0, y - ry - 1.0, x + rx + 1.0, y + ry + 1.0), D2D1_ANTIALIAS_MODE_ALIASED);
    dc.FillRectangle(&rf(x - rx - 12.0, y - ry - 12.0, x + rx + 12.0, y + ry + 12.0), brush);
    dc.PopAxisAlignedClip();
}
/// o ícone da seção: o símbolo SF branco num quadradinho arredondado com degradê
unsafe fn quadradinho(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, cores: (u32, u32), simb: &str) {
    let w = r.right - r.left;
    if notch() && s().mode == Mode::Open {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.08)));
        dc.FillRoundedRectangle(&comum::rr(r, 8.0, 8.0), br);
        sym(dc, br, simb, around((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, w * 0.58, w * 0.58), WHITE);
        return;
    }
    let (a, b) = (hexcor(cores.0, 1.0), hexcor(cores.1, 1.0));
    let meio = col((a.r + b.r) / 2.0, (a.g + b.g) / 2.0, (a.b + b.b) / 2.0, 1.0);
    let c = pt((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    match visual_ilha() {
        0 if painel_wacos_aberto() => {
            br.SetColor(&tinta(&hexcor(0x171c20, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(r, w * 0.2, w * 0.2), br);
            br.SetColor(&tinta(&hexcor(0x30373d, 1.0)));
            dc.DrawRoundedRectangle(&comum::rr(r, w * 0.2, w * 0.2), br, 0.8, None);
            sym(dc, br, simb, around(c.x, c.y, w * 0.58, w * 0.58), acento_wacos());
        }
        1 => {
            match degrade(dc, pt(r.left, r.top), pt(r.right, r.bottom), &[(0.0, a), (1.0, b)]) {
                Some(g) => dc.FillRoundedRectangle(&comum::rr(r, w * 0.29, w * 0.29), &g),
                None => {
                    br.SetColor(&tinta(&b));
                    dc.FillRoundedRectangle(&comum::rr(r, w * 0.29, w * 0.29), br);
                }
            }
            sym(dc, br, simb, around(c.x, c.y, w * 0.58, w * 0.58), WHITE);
        }
        2 => {
            // vazado: o contorno e o símbolo na cor
            br.SetColor(&tinta(&alfa(meio, 0.85)));
            dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.6, r.top + 0.6, r.right - 0.6, r.bottom - 0.6), w * 0.26, w * 0.26), br, 1.2, None);
            sym(dc, br, simb, around(c.x, c.y, w * 0.52, w * 0.52), clarear(meio, 0.2));
        }
        3 => {
            br.SetColor(&tinta(&meio));
            dc.FillEllipse(&ell(c, w / 2.0, w / 2.0), br);
            sym(dc, br, simb, around(c.x, c.y, w * 0.52, w * 0.52), WHITE);
        }
        _ => {
            // (estilo Apple: a cor chapada dos ícones do Ajustes, sem degradê)
            br.SetColor(&tinta(&meio));
            dc.FillRoundedRectangle(&comum::rr(r, w * 0.23, w * 0.23), br);
            sym(dc, br, simb, around(c.x, c.y, w * 0.58, w * 0.58), WHITE);
        }
    }
}
/// a cor da capa para o painel: viva o bastante para aparecer no preto (capa sem cor: a de destaque do WacOS)
fn cor_da_capa() -> Cor {
    let mut tc = s().m.tint;
    tc.a = 1.0;
    let sat = tc.r.max(tc.g).max(tc.b) - tc.r.min(tc.g).min(tc.b);
    if sat < 0.12 {
        let ac = ui::accent();
        tc = col(tc.r * 0.4 + ac.r * 0.6, tc.g * 0.4 + ac.g * 0.6, tc.b * 0.4 + ac.b * 0.6, 1.0);
    }
    let lum = tc.r * 0.3 + tc.g * 0.59 + tc.b * 0.11;
    if lum < 0.35 {
        tc = clarear(tc, 0.35 - lum);
    }
    tc
}
/// a cor da capa com transição devagar quando a faixa muda (sem animação com o "reduzir movimento")
fn cor_da_capa_suave() -> Cor {
    static C: Global<Option<(Cor, f64)>> = Global::new(None);
    let alvo = cor_da_capa();
    let agora = anim::now();
    let g = C.get().get_or_insert((alvo, agora));
    if anim::reduce_motion() {
        *g = (alvo, agora);
        return alvo;
    }
    let k = (1.0 - (-((agora - g.1).max(0.0)) / 600.0).exp()) as f32;
    let c = &mut g.0;
    *c = col(c.r + (alvo.r - c.r) * k, c.g + (alvo.g - c.g) * k, c.b + (alvo.b - c.b) * k, 1.0);
    g.1 = agora;
    *c
}
/// o fundo do painel: manchas grandes e suaves (no Início, a cor do mascote e um roxo; na Música, a cor da capa)
unsafe fn draw_manchas(dc: &ID2D1DeviceContext, b: RectF) {
    let (x0, y0) = (b.left, b.top);
    dc.PushAxisAlignedClip(&b, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    // as manchas andam devagar em órbitas largas e respiram (pedido de 01/12/2026: "o fundo se mexer"); a música
    // pulsa um tiquinho com o som
    let t = if anim::reduce_motion() || s().foto.is_some() || !px_fundo_animado() { 0.0 } else { (anim::now() / 1000.0) as f32 };
    let vai = |i: f32, ax: f32, ay: f32| pt((t * (0.11 + 0.03 * i) + i * 1.9).sin() * ax + (t * 0.07 + i).cos() * ax * 0.4, (t * (0.09 + 0.025 * i) + i * 2.7).cos() * ay);
    let resp = |i: f32| 1.0 + 0.09 * (t * (0.35 + 0.1 * i) + i * 1.3).sin();
    let v = visual_ilha();
    if v == 3 {
        // Meia-noite: um azul-marinho largo e quieto atrás de tudo
        mancha(dc, pt(x0 + 330.0, y0 + 60.0), 520.0, 300.0, col(0.10, 0.16, 0.42, 0.85));
        mancha(dc, pt(x0 + 330.0, y0 + 380.0), 520.0, 260.0, col(0.06, 0.10, 0.30, 0.75));
    }
    if s().tab == TAB_HOME && s().m.has && v != 2 {
        let tc = cor_da_capa_suave();
        let k = if v == 1 { 1.45 } else { 1.0 };
        let quente = clarear(col((tc.r * 1.1).min(1.0), tc.g * 0.85, tc.b * 0.7, 1.0), 0.15); // o tom mais quente da capa
        let batida = if s().m.playing { 1.0 + 0.06 * s().bars.iter().fold(0.0f32, |a, b| a.max(*b)) } else { 1.0 };
        let (d0, d1, d2) = (vai(0.0, 90.0, 50.0), vai(1.0, 80.0, 60.0), vai(2.0, 100.0, 45.0));
        // (02/12/2026, estilo Apple: só a Música se tinge com a capa, como o Apple Music; as outras páginas ficam lisas)
        mancha(dc, pt(x0 + 326.0 + d0.x, y0 + 74.0 + d0.y), 237.0 * resp(0.0) * batida, 207.0 * resp(0.0) * batida, col(tc.r, tc.g, tc.b, 0.40 * k));
        mancha(dc, pt(x0 + 593.0 + d1.x, y0 + 319.0 + d1.y), 178.0 * resp(1.0), 155.0 * resp(1.0), col(quente.r, quente.g, quente.b, 0.20 * k));
        mancha(dc, pt(x0 + 81.0 + d2.x, y0 + 356.0 + d2.y), 155.0 * resp(2.0), 133.0 * resp(2.0), col(tc.r * 0.5, tc.g * 0.5, tc.b * 0.5, 0.30 * k));
    } else if v == 1 {
        let mc = if ia().mascote { masc_cor() } else { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
        let (d0, d1, d2) = (vai(0.0, 110.0, 40.0), vai(1.0, 90.0, 55.0), vai(2.0, 120.0, 50.0));
        mancha(dc, pt(x0 + 415.0 + d0.x, y0 + 37.0 + d0.y), 193.0 * resp(0.0), 155.0 * resp(0.0), col(mc.r, mc.g, mc.b, 0.28));
        mancha(dc, pt(x0 + 615.0 + d1.x, y0 + 333.0 + d1.y), 155.0 * resp(1.0), 141.0 * resp(1.0), col(0.47, 0.35, 1.0, 0.20));
        mancha(dc, pt(x0 + 120.0 + d2.x, y0 + 300.0 + d2.y), 150.0 * resp(2.0), 120.0 * resp(2.0), col(0.24, 0.72, 1.0, 0.12));
    }
    dc.PopAxisAlignedClip();
}

// ---- o visualizador (como o artboard "Música" aprovado): 24 barras largas com o topo arredondado, cada uma no degradê da
// cor escura da capa embaixo para uma versão clara em cima (mais clara nas barras altas), subida rápida e queda lenta,
// e o reflexo espelhado de ~26 px a 22% sumindo para baixo; o espectro de verdade (espectro.rs) ou, sem ele, as
// barrinhas da ilha balançando
unsafe fn draw_visualizer(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF) {
    const N: usize = 24;
    static SUAVE: Global<[f32; N]> = Global::new([0.0; N]);
    let st = s();
    let mut e = [0.0f32; crate::espectro::N];
    let vivo = crate::espectro::bandas(&mut e);
    let t = (anim::now() / 1000.0) as f32;
    let suave = SUAVE.get();
    for k in 0..N {
        // as 48 faixas viram 24 (o maior de cada par)
        let alvo = if vivo {
            e[k * 2].max(e[k * 2 + 1])
        } else if st.m.playing {
            (st.bars[k % 4] * (0.55 + 0.45 * (t * 3.1 + k as f32 * 0.7).sin()) * (1.0 - k as f32 * 0.015)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let v = &mut suave[k];
        *v = if anim::reduce_motion() || st.foto.is_some() {
            alvo
        } else if alvo > *v {
            *v + (alvo - *v) * 0.55
        } else {
            *v + (alvo - *v) * 0.12
        };
    }
    let tc = cor_da_capa_suave();
    let escuro = col(tc.r * 0.7, tc.g * 0.7, tc.b * 0.7, 1.0);
    let refl = 19.0; // ~26 px na tela
    let chao = r.bottom - refl - 2.0;
    let max_h = (chao - r.top).clamp(10.0, 86.0); // ~96 px no artboard; o painel tem mais altura, as barras crescem um pouco
    let gap = 3.0; // ~4 px
    let bw = ((r.right - r.left) - gap * (N as f32 - 1.0)) / N as f32;
    let raio = 3.0f32.min(bw / 2.0);
    // uma barra: topo arredondado (raio 3) e pé quase reto
    let barra = |x: f32, y0: f32, y1: f32, b: &ID2D1Brush, cima: bool| {
        let h = y1 - y0;
        if h <= 0.0 {
            return;
        }
        dc.FillRoundedRectangle(&comum::rr(rf(x, y0, x + bw, y1), raio.min(h / 2.0), raio.min(h / 2.0)), b);
        // o lado reto: cobre o arredondado de baixo (barras) ou de cima (reflexo)
        let q = raio.min(h / 2.0);
        if h > 2.0 * q {
            let faixa = if cima { rf(x, y1 - q, x + bw, y1) } else { rf(x, y0, x + bw, y0 + q) };
            dc.FillRectangle(&faixa, b);
        }
    };
    let mut alturas = [0.0f32; N];
    for k in 0..N {
        let v = suave[k];
        let h = (v * max_h).max(3.0);
        alturas[k] = h;
        let x = r.left + k as f32 * (bw + gap);
        let claro = clarear(tc, 0.25 + 0.35 * v); // mais clara nas barras altas (até ~45-60% de branco)
        if painel_wacos_aberto() {
            br.SetColor(&tinta(&clarear(tc, 0.24 + 0.3 * v)));
            barra(x, chao - h, chao, &br.cast().unwrap(), true);
        } else {
            match degrade(dc, pt(0.0, chao), pt(0.0, chao - h), &[(0.0, escuro), (1.0, claro)]) {
                Some(g) => barra(x, chao - h, chao, &g.cast().unwrap(), true),
                None => {
                    br.SetColor(&tinta(&claro));
                    barra(x, chao - h, chao, &br.cast().unwrap(), true);
                }
            }
        }
    }
    // o reflexo espelhado, 22% de opacidade, sumindo para baixo
    if !painel_wacos_aberto() {
        if let Some(mask) = degrade(dc, pt(0.0, chao + 2.0), pt(0.0, chao + 2.0 + refl), &[(0.0, col(1.0, 1.0, 1.0, 0.22)), (1.0, col(1.0, 1.0, 1.0, 0.0))]) {
            layer_op(dc, 1.0, None, Some(mask.cast().unwrap()), rf(r.left, chao + 2.0, r.right, chao + 2.0 + refl));
            br.SetColor(&tinta(&clarear(tc, 0.3)));
            for k in 0..N {
                let x = r.left + k as f32 * (bw + gap);
                barra(x, chao + 2.0, chao + 2.0 + alturas[k] / max_h * refl, &br.cast().unwrap(), false);
            }
            dc.PopLayer();
        }
    }
}

/// o nome do app que toca, para "TOCANDO NO SPOTIFY" (o processo da sessão de áudio; senão, o AUMID)
fn nome_do_app_tocando() -> String {
    // os conhecidos pelo nome de sempre (o AUMID do Chrome é "Chrome.UserData.Profile1", o do Edge "MSEdge"...)
    let aumid = s().m.aumid.to_lowercase();
    const CONHECIDOS: [(&str, &str); 13] = [
        ("spotify", "Spotify"),
        ("simpmusic", "SimpMusic"),
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("vlc", "VLC"),
        ("zunemusic", "Media Player"),
        ("applemusic", "Apple Music"),
        ("deezer", "Deezer"),
        ("tidal", "TIDAL"),
    ];
    if let Some((_, n)) = CONHECIDOS.iter().find(|(k, _)| aumid.contains(k)) {
        return n.to_string();
    }
    app_vol_le();
    let mut n = av().nome.clone();
    if n.is_empty() {
        // o resto: o último pedaço do AUMID, só até o primeiro ponto ("App.Algo!Main" -> "App")
        let ultimo = s().m.aumid.rsplit(['!', '\\']).next().unwrap_or("").trim_end_matches(".exe").to_string();
        let pfn = s().m.aumid.split('!').next().unwrap_or("").to_string();
        n = if s().m.aumid.contains('!') { pfn.split(['.', '_']).nth(1).unwrap_or(&pfn).to_string() } else { ultimo.split('.').next().unwrap_or(&ultimo).to_string() };
    }
    if let Some(c) = n.get(..1) {
        n = c.to_uppercase() + &n[1..];
    }
    n
}

// ---- a Música do painel: a capa grande com uma sombra colorida e borrada, a etiqueta "TOCANDO NO ...", o título em
// extra-negrito, a linha do tempo com a bolinha brilhante, o play num círculo branco grande com sombra colorida, o volume
// do próprio app à direita e o visualizador embaixo
unsafe fn draw_musica_grande(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    let st = s();
    let f = fonts();
    let (l, r, tp) = (ca.left, ca.right, ca.top);
    let ch = ca.bottom - ca.top;
    let compact_h = ch < 300.0;
    let has = st.m.has;
    let wacos = painel_wacos_aberto();
    let tc = if wacos { acento_wacos() } else { cor_da_capa_suave() };
    let claro = if wacos { hexcor(0xa6afb5, 1.0) } else { clarear(tc, 0.7) };
    // a capa e a sombra colorida embaixo dela
    let art_sz = if compact_h { 108.0 } else { 148.0 };
    let art = rf(l, tp + 4.0, l + art_sz, tp + 4.0 + art_sz);
    if has && !wacos {
        mancha(dc, pt((art.left + art.right) / 2.0, art.bottom - 2.0), art_sz * 0.56, art_sz * 0.23, col(tc.r, tc.g, tc.b, 0.62));
    }
    draw_art(dc, br, art, if compact_h { 12.0 } else { 16.0 });
    if has {
        add_hit(HitId::Art, art, 0);
    }
    let x = art.right + 18.0;
    // a etiqueta em pílula
    if has {
        let et = format!("{} {}", tr("Tocando no"), nome_do_app_tocando()).to_uppercase();
        let fe = fonte_painel(9.0, DWRITE_FONT_WEIGHT_BOLD);
        let ew = largura_texto(&et, &fe) + 16.0;
        let pr = rf(x, tp + if compact_h { 2.0 } else { 10.0 }, (x + ew).min(r), tp + if compact_h { 18.0 } else { 27.0 });
        if wacos {
            text(dc, br, &et, &f.small, rf(pr.left, pr.top, pr.right, pr.bottom), acento_wacos());
        } else {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.10)));
            dc.FillRoundedRectangle(&comum::rr(pr, 7.5, 7.5), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.12)));
            dc.DrawRoundedRectangle(&comum::rr(pr, 7.5, 7.5), br, 0.8, None);
            text(dc, br, &et, &fe, rf(pr.left + 8.0, pr.top, pr.right - 4.0, pr.bottom), clarear(tc, 0.8));
        }
    }
    text(dc, br, &if has { st.m.title.clone() } else { tr("Nada tocando") }, &fonte_painel(22.0, DWRITE_FONT_WEIGHT_EXTRA_BOLD), rf(x, tp + 32.0, r, tp + 62.0), WHITE);
    if has {
        text(dc, br, &st.m.artist.clone(), &fonte_painel(12.0, DWRITE_FONT_WEIGHT_NORMAL), rf(x, tp + 63.0, r, tp + 81.0), claro);
    }
    // a linha do tempo com a bolinha brilhante
    let len = if st.m.len > 1.0 { st.m.len } else { crate::letra::duracao() };
    let tl = has && len > 1.0;
    let pos = if has { boring_media_pos().min(len.max(0.0)) } else { 0.0 };
    let ty = tp + if compact_h { 78.0 } else { 106.0 };
    let trk = rf(x, ty - 1.8, r, ty + 1.8);
    br.SetColor(&tinta(&if wacos { hexcor(0x343b40, 1.0) } else { col(1.0, 1.0, 1.0, 0.16) }));
    dc.FillRoundedRectangle(&comum::rr(trk, 1.8, 1.8), br);
    if tl {
        let fr = (pos / len) as f32;
        let kx = trk.left + (trk.right - trk.left) * fr;
        if wacos {
            br.SetColor(&tinta(&acento_wacos()));
            dc.FillRoundedRectangle(&comum::rr(rf(trk.left, trk.top, kx, trk.bottom), 1.8, 1.8), br);
        } else if let Some(g) = degrade(dc, pt(trk.left, 0.0), pt(trk.right, 0.0), &[(0.0, WHITE), (1.0, clarear(tc, 0.8))]) {
            dc.FillRoundedRectangle(&comum::rr(rf(trk.left, trk.top, kx, trk.bottom), 1.8, 1.8), &g);
        }
        let quente = hover(HitId::Seek, 0);
        if wacos {
            br.SetColor(&tinta(&acento_wacos()));
            dc.FillEllipse(&ell(pt(kx, ty), if quente { 5.4 } else { 4.6 }, if quente { 5.4 } else { 4.6 }), br);
        } else {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.25)));
            dc.FillEllipse(&ell(pt(kx, ty), 8.0, 8.0), br);
            br.SetColor(&tinta(&WHITE));
            dc.FillEllipse(&ell(pt(kx, ty), if quente { 5.6 } else { 4.8 }, if quente { 5.6 } else { 4.8 }), br);
        }
        add_hit(HitId::Seek, rf(trk.left, ty - 8.0, trk.right, ty + 8.0), 0);
        let tempo = if wacos { hexcor(0x9aa3a9, 1.0) } else { clarear(tc, 0.6) };
        text(dc, br, &clock_floor(pos), &f.small, rf(x, ty + 7.0, x + 80.0, ty + 21.0), tempo);
        text(dc, br, &format!("−{}", clock_floor(len - pos)), &f.small_r, rf(r - 80.0, ty + 7.0, r, ty + 21.0), tempo);
    }
    // os botões: a letra à esquerda, anterior / play grande / próxima no meio, o volume à direita
    let cy = art.bottom + if compact_h { 24.0 } else { 36.0 };
    let cx = (l + r) / 2.0 - 30.0;
    let ink = if has { WHITE } else { GRAY2 };
    let lr_ = around(l + 16.0, cy, 32.0, 32.0);
    if wacos {
        if hover(HitId::Shuf, 0) {
            chip(dc, br, around(l + 16.0, cy, 32.0, 32.0), 6.0, 1.0);
        }
        sym(dc, br, "captions.bubble.fill", around(l + 16.0, cy, 14.0, 13.0), if has && st.letra_on && crate::letra::tem() { acento_wacos() } else { hexcor(0x9aa3a9, 1.0) });
    } else {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hover(HitId::Shuf, 0) { 0.14 } else { 0.08 })));
        dc.FillEllipse(&ell(pt(l + 16.0, cy), 16.0, 16.0), br);
        sym(dc, br, "captions.bubble.fill", around(l + 16.0, cy, 14.0, 13.0), if has && st.letra_on && crate::letra::tem() { tc } else { clarear(tc, 0.85) });
    }
    if has {
        add_hit(HitId::Shuf, lr_, 0);
    }
    // o aleatório e o repetir (só quando o app deixa trocar um deles e cabem antes do volume)
    if has && (st.m.can_shuffle || st.m.can_repeat) && cx + 120.0 < r - 136.0 {
        for (id, bx) in [(HitId::Embaralha, cx - 104.0), (HitId::Repete, cx + 104.0)] {
            let live = if id == HitId::Embaralha { st.m.can_shuffle } else { st.m.can_repeat };
            let rr = around(bx, cy, 32.0, 32.0);
            if live && (hover(id, 0) || st.press_hit == id) {
                chip(dc, br, rr, 16.0, if st.press_hit == id { 2.0 } else { 1.0 });
            }
            let aceso = if id == HitId::Embaralha { st.m.shuffle } else { st.m.repeat != 0 };
            let c = if !live { col(1.0, 1.0, 1.0, 0.3) } else if aceso { tc } else { clarear(tc, 0.85) };
            modo_simbolo(dc, br, id, st.m.repeat == 1, pt(bx, cy), 17.0, c);
            if live {
                add_hit(id, rr, 0);
            }
        }
    }
    for (id, bx) in [(HitId::Prev, cx - 56.0), (HitId::Next, cx + 56.0)] {
        let rr = around(bx, cy, 34.0, 34.0);
        if has && (hover(id, 0) || st.press_hit == id) {
            chip(dc, br, rr, 17.0, if st.press_hit == id { 2.0 } else { 1.0 });
        }
        let sr = around(bx, cy, 26.0, 15.0);
        if id == HitId::Prev {
            let mut old = Default::default();
            dc.GetTransform(&mut old);
            dc.SetTransform(&mat::mul(&mat::scale(-1.0, 1.0, bx, cy), &old));
            sym(dc, br, "forward.fill", sr, ink);
            dc.SetTransform(&old);
        } else {
            sym(dc, br, "forward.fill", sr, ink);
        }
        if has {
            add_hit(id, rr, 0);
        }
    }
    if has && !wacos {
        mancha(dc, pt(cx, cy + 10.0), 40.0, 22.0, col(tc.r, tc.g, tc.b, 0.5)); // a sombra colorida do play
    }
    let play_fill = if wacos {
        if !has { hexcor(0x30373d, 1.0) } else if hover(HitId::Play, 0) || st.press_hit == HitId::Play { hexcor(0xc9f274, 1.0) } else { acento_wacos() }
    } else if has {
        col(1.0, 1.0, 1.0, if hover(HitId::Play, 0) || st.press_hit == HitId::Play { 0.88 } else { 1.0 })
    } else {
        col(1.0, 1.0, 1.0, 0.25)
    };
    br.SetColor(&tinta(&play_fill));
    dc.FillEllipse(&ell(pt(cx, cy), 23.5, 23.5), br);
    let escuro = if wacos { if has { hexcor(0x111417, 1.0) } else { hexcor(0xa6afb5, 1.0) } } else { col(tc.r * 0.15, tc.g * 0.12, tc.b * 0.12, 1.0) };
    if st.m.playing {
        sym(dc, br, "pause.fill", around(cx, cy, 15.0, 18.0), escuro);
    } else {
        sym(dc, br, "play.fill", around(cx + 1.8, cy, 16.0, 18.0), escuro);
    }
    if has {
        add_hit(HitId::Play, around(cx, cy, 47.0, 47.0), 0);
    }
    // o volume do app (o Spotify, o navegador...): o alto-falante liga/desliga o som, a barra arrasta
    let a = av();
    if has && s().m.aumid.to_lowercase().contains("spotify") {
        crate::spotify::acompanha(); // acha o slider do próprio Spotify e lê o volume dele de vez em quando
    }
    let sp = has && spotify_no_comando();
    // com mídia, o volume sempre aparece: o do Spotify (UIA), o do app no mixer ou, sem sessão, o geral do Windows
    if has {
        let lido = if sp { crate::spotify::volume().unwrap_or(if a.tem && !a.mudo { a.v } else { 0.5 }) } else if !a.tem { 1.0 } else if a.mudo { 0.0 } else { a.v };
        let v = px_vol_mostra(lido);
        let mudo = if sp { v < 0.005 } else { a.mudo };
        let ic = rf(r - 128.0, cy - 9.0, r - 108.0, cy + 9.0);
        if hover(HitId::AppMute, 0) {
            chip(dc, br, ic, 6.0, 1.0);
        }
        let s_ = if mudo || v < 0.01 { "speaker.slash.fill" } else if v < 0.34 { "speaker.wave.1.fill" } else if v < 0.67 { "speaker.wave.2.fill" } else { "speaker.wave.3.fill" };
        sym(dc, br, s_, around((ic.left + ic.right) / 2.0, cy, 14.0, 11.0), if wacos { hexcor(0xa6afb5, 1.0) } else { clarear(tc, 0.85) });
        add_hit(HitId::AppMute, ic, 0);
        let vr = rf(r - 100.0, cy - 1.8, r, cy + 1.8);
        px().vol_barra = xf_rect(vr);
        let ativo = hover(HitId::AppVol, 0) || st.press_hit == HitId::AppVol;
        // a barra engrossa e a bolinha cresce com mola no hover/arrasto; o valor anda com mola (o Spotify vai de 0,1 em 0,1)
        let q = mola(K_VOL, if ativo { 1.0 } else { 0.0 });
        let vv = mola_k(K_VOL + 1, v, 0.28, 0.8, 0.002, None).clamp(0.0, 1.0);
        let esp = 1.8 + 1.2 * q.max(0.0);
        let vr = rf(vr.left, cy - esp, vr.right, cy + esp);
        br.SetColor(&tinta(&if wacos { hexcor(0x343b40, 1.0) } else { col(1.0, 1.0, 1.0, 0.16) }));
        dc.FillRoundedRectangle(&comum::rr(vr, esp, esp), br);
        let kx = vr.left + (vr.right - vr.left) * vv;
        br.SetColor(&tinta(&if wacos { acento_wacos() } else { WHITE }));
        dc.FillRoundedRectangle(&comum::rr(rf(vr.left, vr.top, kx.max(vr.left + 2.0 * esp), vr.bottom), esp, esp), br);
        let kr = 3.2 + 3.0 * q.max(0.0);
        if !wacos {
            mancha(dc, pt(kx, cy), kr * 2.4, kr * 2.4, col(1.0, 1.0, 1.0, 0.25 * q.clamp(0.0, 1.0)));
        }
        dc.FillEllipse(&ell(pt(kx, cy), kr, kr), br);
        add_hit(HitId::AppVol, rf(vr.left - 6.0, cy - 11.0, vr.right + 6.0, cy + 11.0), 0);
    }
    // a letra (se ligada), biblioteca SimpMusic e visualizador embaixo
    let mut vt = cy + if compact_h { 26.0 } else { 32.0 };
    if has && letra_h() > 0.0 {
        text(dc, br, &crate::letra::texto(pos), &f.letra, rf(l, vt, r, vt + 32.0), col(1.0, 1.0, 1.0, 0.95));
        vt += 34.0;
    }
    let simp = simpmusic::items();
    if !simp.is_empty() && ca.bottom - vt >= 52.0 {
        text(dc, br, "SimpMusic", &f.small, rf(l + 2.0, vt, r, vt + 14.0), GRAY);
        let row_t = vt + 16.0;
        let row_b = (row_t + 38.0).min(ca.bottom);
        let cols = if compact_h { 3 } else { 4 };
        let show_n = simp.len().min(cols);
        let gap = 8.0;
        let cw = ((r - l) - gap * (show_n as f32 - 1.0)) / show_n as f32;
        for (i, item) in simp.iter().take(show_n).enumerate() {
            let left = l + i as f32 * (cw + gap);
            let card = rf(left, row_t, left + cw, row_b);
            let hot = hover(HitId::SimpItem, i as i32);
            cartao(dc, br, card, 10.0, hot);
            let glyph = match &item.kind {
                simpmusic::SimpKind::Album => "square.stack.fill",
                simpmusic::SimpKind::Playlist => "music.note.list",
                simpmusic::SimpKind::Song => "music.note",
            };
            sym(dc, br, glyph, rf(card.left + 8.0, card.top + 11.0, card.left + 22.0, card.top + 25.0), WHITE);
            text(dc, br, &item.title, &f.small, rf(card.left + 26.0, card.top + 4.0, card.right - 8.0, card.top + 20.0), WHITE);
            text(dc, br, &item.subtitle, &f.small, rf(card.left + 26.0, card.top + 19.0, card.right - 8.0, card.bottom - 3.0), GRAY);
            add_hit(HitId::SimpItem, card, i as i32);
        }
        vt = row_b + 6.0;
    }
    if ca.bottom - vt >= 18.0 {
        draw_visualizer(dc, br, rf(l, vt, r, ca.bottom));
    }
}



// ---- o painel (ilha_tamanho=grande, pedido de 01/12/2026: "a ilha se expanda igual à do vídeo"): a ilha aberta vira o
// app do assistente, com a barra lateral (mascote, nome, estado, nível e as seções) e a seção escolhida à direita. Cada
// seção é uma aba ou lista que já existe, desenhada maior (hitxf leva os cliques junto com a escala).
const SECOES: [(&str, &str, usize, usize); 21] = [
    ("Início", "sparkles", TAB_IA, SUB_INICIO),
    ("Conversa", "captions.bubble.fill", TAB_IA, 0),
    ("Memória", "pin.fill", TAB_IA, SUB_MEMORIA),
    ("Tarefas", "checklist", TAB_IA, 1),
    ("Lembretes", "bell.badge.fill", TAB_IA, 2),
    ("Hábitos", "calendar.badge.clock", TAB_IA, 3),
    ("Rotinas", "arrow.counterclockwise", TAB_IA, SUB_ROTINAS),
    ("Música", "music.note", TAB_HOME, 0),
    ("Timer", "timer", TAB_TIMER, 0),
    ("Copiados", "paperclip", TAB_CLIP, 0),
    ("Estante", "folder.fill", TAB_SHELF, 0),
    ("Meu PC", "desktopcomputer", TAB_STATS, 0),
    ("Claude", "claude.spark", TAB_CLAUDE, 0),
    ("Controles", "switch.2", TAB_IA, SUB_CONTROLE),
    ("Personalizar", "slider.horizontal.3", TAB_IA, SUB_PERSONALIZAR),
    ("Vozes", "waveform", TAB_IA, SUB_VOZES),
    ("Temas", "circle.lefthalf.filled", TAB_IA, SUB_TEMAS),
    ("Guia", "info.circle.fill", TAB_IA, SUB_GUIA),
    ("Ajustes da Ilha", "gearshape.fill", TAB_IA, SUB_AJUSTES),
    ("Flow", "flow.logo", TAB_FLOW, 0),
    ("T3 Code", "bolt.fill", TAB_T3, 0),
];
fn secao_visivel(i: usize) -> bool {
    let (_, _, tab, sub) = SECOES[i];
    if px_pagina_oculta(i) {
        return false; // escondida nos Ajustes da Ilha
    }
    if tab == TAB_CLAUDE {
        return claude_on();
    }
    if tab == TAB_T3 {
        let st = s();
        return st.t3.server_alive || !st.t3.threads.is_empty() || st.tab == TAB_T3;
    }
    if tab == TAB_FLOW {
        let st = s();
        return st.flow.available || st.flow.running || st.tab == TAB_FLOW;
    }
    if tab != TAB_IA {
        return true;
    }
    if sub == SUB_AJUSTES || sub == SUB_CONTROLE {
        return true;
    }
    let assist = ia().on || s().painel_estilo == "assistente";
    if sub == SUB_PERSONALIZAR { assist && ia().mascote } else { assist }
}
fn secao_atual() -> Option<usize> {
    let (tab, sub) = (s().tab, ia().sub);
    (0..SECOES.len()).find(|&i| SECOES[i].2 == tab && (tab != TAB_IA || SECOES[i].3 == sub))
}
fn ir_secao(i: usize) {
    if i >= SECOES.len() || !secao_visivel(i) {
        return;
    }
    let (_, _, tab, sub) = SECOES[i];
    if tab == TAB_IA && sub == SUB_AJUSTES {
        close();
        shell::open_settings("ilha");
        return;
    }
    if tab == TAB_IA {
        ia().sub = sub;
    }
    let st = s();
    if st.tab != tab {
        set_tab(tab);
    } else {
        st.tab_at = anim::now();
        start_frames();
        update_timers();
    }
}
/// desenha `f` com escala k a partir do canto (x, y); os cliques vão junto
unsafe fn escalado_xy(dc: &ID2D1DeviceContext, sx: f32, sy: f32, x: f32, y: f32, f: impl FnOnce()) {
    let m = mat::mul(&mat::scale(sx, sy, 0.0, 0.0), &mat::trans(x, y));
    let mut cur = Default::default();
    dc.GetTransform(&mut cur);
    let antes = ia().hitxf;
    dc.SetTransform(&mat::mul(&m, &cur));
    ia().hitxf = Some(match antes {
        Some(a) => mat::mul(&m, &a),
        None => m,
    });
    f();
    dc.SetTransform(&cur);
    ia().hitxf = antes;
}

unsafe fn escalado(dc: &ID2D1DeviceContext, k: f32, x: f32, y: f32, f: impl FnOnce()) {
    let m = mat::mul(&mat::scale(k, k, 0.0, 0.0), &mat::trans(x, y));
    let mut cur = Default::default();
    dc.GetTransform(&mut cur);
    let antes = ia().hitxf;
    dc.SetTransform(&mat::mul(&m, &cur));
    ia().hitxf = Some(match antes {
        Some(a) => mat::mul(&m, &a),
        None => m,
    });
    f();
    dc.SetTransform(&cur);
    ia().hitxf = antes;
}
/// Meu PC: os gráficos de CPU, memória e rede (a aba Sistema) e embaixo o disco, a memória, a bateria e o tempo ligado
unsafe fn draw_painel_pc(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    let f = fonts();
    let k = ((ca.right - ca.left) / OPEN_W).min(1.5);
    escalado(dc, k, ca.left, ca.top, || draw_stats(dc, br, rf(0.0, 0.0, OPEN_W, BODY_H), 0.0));
    let mut y = ca.top + BODY_H * k + 6.0;
    let mut linha = |s_: &str, nome: &str, fr: f32, val: String, c: Cor| {
        sym(dc, br, s_, rf(ca.left + 2.0, y + 4.0, ca.left + 16.0, y + 17.0), c);
        text(dc, br, &tr(nome), &f.sub, rf(ca.left + 24.0, y, ca.left + 130.0, y + 21.0), WHITE);
        if fr >= 0.0 {
            draw_progress(dc, br, rf(ca.left + 130.0, y + 9.0, ca.right - 150.0, y + 12.0), fr.clamp(0.0, 1.0));
        }
        text(dc, br, &val, &f.small_r, rf(ca.right - 146.0, y + 3.0, ca.right, y + 18.0), GRAY);
        y += 24.0;
    };
    let (mut livre, mut total) = (0u64, 0u64);
    if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut livre), Some(&mut total), None).is_ok() && total > 0 {
        let (gl, gt) = (livre as f64 / 1073741824.0, total as f64 / 1073741824.0);
        linha("internaldrive.fill", "Disco (C:)", (1.0 - gl / gt) as f32, format!("{} GB {} {} GB", gl as i64, tr("livres de"), gt as i64), col(0.6, 0.62, 0.7, 1.0));
    }
    let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if GlobalMemoryStatusEx(&mut ms).is_ok() {
        let usado = (ms.ullTotalPhys - ms.ullAvailPhys) as f64 / 1073741824.0;
        linha("rectangle.split.3x1.fill", "Memória em uso", ms.dwMemoryLoad as f32 / 100.0, format!("{usado:.1} {} {:.0} GB", tr("de"), ms.ullTotalPhys as f64 / 1073741824.0), GREEN);
    }
    let mut ps = SYSTEM_POWER_STATUS::default();
    if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 {
        let carregando = ps.ACLineStatus == 1;
        linha(
            if carregando { "battery.100percent.bolt" } else { "battery.50percent" },
            "Bateria",
            ps.BatteryLifePercent as f32 / 100.0,
            format!("{}%{}", ps.BatteryLifePercent, if carregando { format!(" · {}", tr("carregando")) } else { String::new() }),
            if ps.BatteryLifePercent < 20 { RED } else { GREEN },
        );
    }
    let up = GetTickCount64() / 60000;
    linha("hourglass", "Ligado há", -1.0, format!("{} h {} min", up / 60, up % 60), ORANGE);
}
/// o campo do visual do mascote que a grade do Personalizar mostra (0 personagem, 1 olhos, 2 acessório)
fn campo_masc(q: u8) -> &'static mut usize {
    let a = ia();
    match q {
        0 => &mut a.m_tipo,
        1 => &mut a.m_olhos,
        _ => &mut a.m_acess,
    }
}
/// Personalizar: o mascote grande com a expressão escolhida, as cores embaixo e, ao lado, o personagem, os olhos e o
/// acessório (salva na hora)
unsafe fn draw_personalizar(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    const HUM: [&str; 12] = ["Repouso", "Ouvindo", "Pensando", "Falando", "Feliz", "Rindo", "Carinho", "Surpreso", "Bravo", "Triste", "Dormindo", "Festa"];
    const HMS: [Humor; 12] = [Humor::Parado, Humor::Ouvindo, Humor::Pensando, Humor::Falando, Humor::Feliz, Humor::Rindo, Humor::Carinho, Humor::Surpreso, Humor::Bravo, Humor::Erro, Humor::Dormindo, Humor::Feliz];
    let f = fonts();
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    let (pw, cr) = (172.0, if s().theme == Theme::Leopard { 6.0 } else { 14.0 });
    let card = rf(ca.left, ca.top, ca.left + pw, ca.bottom);
    chip(dc, br, card, cr, 0.0);
    let now = (anim::now() / 1000.0) as f32;
    let hp = ia().prev_humor.min(11);
    let nivel = if hp == 1 || hp == 3 { ((now * 9.0).sin() * (now * 3.3).sin()).abs() * 0.8 } else { 0.0 };
    draw_mascote(dc, br, pt((card.left + card.right) / 2.0, ca.top + 66.0), 78.0, HMS[hp], nivel, if hp == 11 { Adereco::Festa } else { Adereco::Nada }, -1.0);
    let (cw3, y) = ((pw - 16.0 - 8.0) / 3.0, ca.top + 136.0);
    for i in 0..12 {
        let x0 = card.left + 8.0 + (i % 3) as f32 * (cw3 + 4.0);
        let r = rf(x0, y + (i / 3) as f32 * 23.0, x0 + cw3, y + (i / 3) as f32 * 23.0 + 19.0);
        let on = i == hp;
        if on {
            br.SetColor(&tinta(&col(ac.r, ac.g, ac.b, 0.35)));
            dc.FillRoundedRectangle(&comum::rr(r, 6.0, 6.0), br);
        } else if hover(HitId::MHumor, i as i32) {
            chip(dc, br, r, 6.0, 1.0);
        }
        text(dc, br, &tr(HUM[i]), &f.small_c, rf(r.left, r.top + 2.0, r.right, r.bottom), if on { WHITE } else { GRAY });
        add_hit(HitId::MHumor, r, i as i32);
    }
    // a cor do corpo, embaixo das expressões (a 1ª: a cor natural do bicho, ou a de destaque no feijão)
    let ycor = y + 4.0 * 23.0 + 6.0;
    text(dc, br, &tr("Cor"), &f.small, rf(card.left + 10.0, ycor, card.right - 8.0, ycor + 14.0), GRAY);
    let salva = ia().m_cor;
    for i in 0..MASC_COR.len() {
        ia().m_cor = i;
        let c = masc_cor();
        ia().m_cor = salva;
        let o = pt(card.left + 15.0 + i as f32 * 17.8, ycor + 26.0);
        if i == salva {
            br.SetColor(&tinta(&WHITE));
            dc.DrawEllipse(&ell(o, 8.2, 8.2), br, 1.6, None);
        } else if hover(HitId::MCor, i as i32) {
            br.SetColor(&tinta(&GRAY));
            dc.DrawEllipse(&ell(o, 8.2, 8.2), br, 1.1, None);
        }
        br.SetColor(&tinta(&c));
        dc.FillEllipse(&ell(o, 6.2, 6.2), br);
        if i == 0 && ia().m_tipo == MT_FEIJAO {
            sym(dc, br, "sparkles", around(o.x, o.y, 7.0, 7.0), col(1.0, 1.0, 1.0, 0.9));
        }
        add_hit(HitId::MCor, rf(o.x - 9.0, o.y - 9.0, o.x + 9.0, o.y + 9.0), i as i32);
    }
    // personagem, olhos e acessório: miniaturas do próprio mascote
    let (x, rr_) = (card.right + 16.0, ca.right);
    let mut yy = ca.top;
    let mut grade = |titulo: &str, nomes: &[&str], qual: u8, id: HitId| {
        let atual = *campo_masc(qual);
        let hv = if s().hover_hit == id { s().hover_arg } else { -1 };
        let nome = if hv >= 0 && (hv as usize) < nomes.len() { nomes[hv as usize] } else { nomes[atual.min(nomes.len() - 1)] };
        text(dc, br, &format!("{} · {}", tr(titulo), tr(nome)), &f.small, rf(x, yy, rr_, yy + 14.0), GRAY);
        yy += 18.0;
        let (cw, chh, gap) = (46.0, 42.0, 4.0);
        let cols = (((rr_ - x + gap) / (cw + gap)) as usize).max(1);
        for i in 0..nomes.len() {
            let x0 = x + (i % cols) as f32 * (cw + gap);
            let y0 = yy + (i / cols) as f32 * (chh + gap);
            let r = rf(x0, y0, x0 + cw, y0 + chh);
            chip(dc, br, r, 10.0, if hover(id, i as i32) { 1.0 } else { 0.0 });
            if i == atual {
                br.SetColor(&tinta(&ac));
                dc.DrawRoundedRectangle(&comum::rr(r, 10.0, 10.0), br, 1.6, None);
            }
            *campo_masc(qual) = i;
            draw_mascote(dc, br, pt((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0 + 3.0), 22.0, Humor::Parado, 0.0, Adereco::Nada, -1.0);
            *campo_masc(qual) = atual;
            add_hit(id, r, i as i32);
        }
        yy += nomes.len().div_ceil(cols) as f32 * (chh + gap) + 2.0;
    };
    grade("Personagem", &MASC_TIPO_NOME, 0, HitId::MTipo);
    grade("Olhos", &MASC_OLHOS_NOME, 1, HitId::MOlhos);
    grade("Acessório", &MASC_ACESS_NOME, 2, HitId::MAcess);
}
/// a largura de um texto numa fonte (o cursor do campo de escrever)
fn largura_texto(t: &str, tf: &IDWriteTextFormat) -> f32 {
    if t.is_empty() {
        return 0.0;
    }
    unsafe {
        if let Ok(lay) = ui::dw().CreateTextLayout(&w(t), tf, 4000.0, 100.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() {
                return m.widthIncludingTrailingWhitespace;
            }
        }
    }
    0.0
}
/// o campo "Escreva ou fale com ...": borda de 1,5 pt no degradê laranja→rosa→roxo→azul, que gira devagar quando a IA
/// ouve ou pensa (como a luz da Siri), o texto com o cursor, o botão de mandar e o microfone redondo laranja→rosa
unsafe fn draw_entrada(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF) {
    let a = ia();
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    let (h, cy, cxr) = (r.bottom - r.top, (r.top + r.bottom) / 2.0, (r.left + r.right) / 2.0);
    let rad = h / 2.0;
    let ouv = a.fase == IaFase::Ouvindo && a.no_painel;
    let viva = a.no_painel && matches!(a.fase, IaFase::Ouvindo | IaFase::Pensando) && !anim::reduce_motion();
    let v = visual_ilha();
    let wacos = painel_wacos_aberto();
    let fundo = if wacos {
        hexcor(0x171c20, 1.0)
    } else {
        match v {
            1 => col(0.07, 0.07, 0.094, 1.0),
            2 => col(1.0, 1.0, 1.0, 0.02),
            3 => alfa(NAVY, 0.16),
            _ => col(1.0, 1.0, 1.0, 0.09),
        }
    };
    br.SetColor(&tinta(&fundo));
    dc.FillRoundedRectangle(&comum::rr(r, rad, rad), br);
    if wacos {
        br.SetColor(&tinta(&if a.digitando || viva { acento_wacos() } else { hexcor(0x343b40, 1.0) }));
        dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rad, rad), br, 1.0, None);
    } else if v == 2 && !a.digitando && !viva {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.18)));
        dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rad, rad), br, 1.0, None);
    }
    if a.digitando && !viva && v != 1 && !wacos {
        br.SetColor(&tinta(&alfa(ac, 0.85)));
        dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.6, r.top + 0.6, r.right - 0.6, r.bottom - 0.6), rad, rad), br, 1.3, None);
    }
    let ang = if viva { (anim::now() / 1000.0) as f32 * 1.6 } else { 0.0 };
    let raio = (r.right - r.left) / 2.0;
    let (p0, p1) = (pt(cxr - ang.cos() * raio, cy - ang.sin() * raio), pt(cxr + ang.cos() * raio, cy + ang.sin() * raio));
    let siri = [(0.0, hexcor(0xff8a3d, 1.0)), (0.33, hexcor(0xff4fa3, 1.0)), (0.66, hexcor(0x7a5cff, 1.0)), (1.0, hexcor(0x3db8ff, 1.0))];
    if !wacos {
        if let Some(g) = (viva || v == 1).then(|| degrade(dc, p0, p1, &siri)).flatten() {
            dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.55, r.top + 0.55, r.right - 0.55, r.bottom - 0.55), rad, rad), &g, if a.digitando || viva { 1.5 } else { 1.1 }, None);
        }
    }
    // o microfone: redondo, laranja→rosa, com um brilho rosa embaixo (pulsa ouvindo)
    let mr = (h - 8.0) / 2.0 * if ouv && !anim::reduce_motion() { 1.0 + 0.06 * ((anim::now() / 1000.0) as f32 * 6.0).sin() } else { 1.0 };
    let mc = pt(r.right - h / 2.0 - 1.0, cy);
    // o microfone: Premium no degradê laranja→rosa; Apple cinza (vermelho ouvindo, como o ditado do iPhone); Grafite
    // vazado; Meia-noite na cor de destaque
    let quente_m = hover(HitId::IaMic, 0);
    match v {
        1 => {
            mancha(dc, pt(mc.x, mc.y + 5.0), mr * 1.7, mr * 1.1, hexcor(0xff4fa3, 0.35));
            if let Some(g) = degrade(dc, pt(mc.x - mr, mc.y - mr), pt(mc.x + mr, mc.y + mr), &[(0.0, hexcor(0xff8a3d, 1.0)), (1.0, hexcor(0xff4fa3, 1.0))]) {
                dc.FillEllipse(&ell(mc, mr, mr), &g);
            }
        }
        2 if !ouv => {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if quente_m { 0.6 } else { 0.35 })));
            dc.DrawEllipse(&ell(mc, mr - 0.5, mr - 0.5), br, 1.0, None);
        }
        3 if !ouv => {
            br.SetColor(&tinta(&alfa(ac, if quente_m { 1.0 } else { 0.85 })));
            dc.FillEllipse(&ell(mc, mr, mr), br);
        }
        _ => {
            br.SetColor(&tinta(&if ouv { hexcor(0xff3b30, 1.0) } else { col(1.0, 1.0, 1.0, if quente_m { 0.20 } else { 0.12 }) }));
            dc.FillEllipse(&ell(mc, mr, mr), br);
        }
    }
    sym(dc, br, "microphone.fill", around(mc.x, mc.y, h * 0.4, h * 0.4), WHITE);
    let mic = around(mc.x, mc.y, h - 6.0, h - 6.0);
    add_hit(HitId::IaMic, mic, 0);
    // mandar: só com algo escrito
    let mut fim_txt = mic.left - 8.0;
    if !a.escrito.is_empty() {
        let env = around(mic.left - h / 2.0, cy, h - 10.0, h - 10.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hover(HitId::Enviar, 0) { 0.22 } else { 0.12 })));
        dc.FillEllipse(&ell(pt((env.left + env.right) / 2.0, cy), (h - 10.0) / 2.0, (h - 10.0) / 2.0), br);
        sym(dc, br, "chevron.right", around((env.left + env.right) / 2.0 + 1.0, cy, h * 0.28, h * 0.32), WHITE);
        add_hit(HitId::Enviar, env, 0);
        fim_txt = env.left - 8.0;
    }
    let trr = rf(r.left + 16.0, r.top, fim_txt, r.bottom);
    let (mut t, mut c) = (a.escrito.clone(), WHITE);
    if ouv {
        t = if a.ouvido.is_empty() { tr("Ouvindo…") } else { a.ouvido.clone() };
        c = if a.ouvido.is_empty() { GRAY } else { WHITE };
    } else if t.is_empty() && !a.digitando {
        t = format!("{} {}…", tr("Escreva ou fale com"), a.nome);
        c = col(1.0, 1.0, 1.0, 0.45);
    }
    // o texto com o cursor, a seleção e a rolagem até o cursor (ilha_painel.rs)
    let _ = (&mut t, ac);
    if a.digitando && a.escrito.is_empty() {
        px_campo_texto(dc, br, trr, cy, "", c);
    } else {
        px_campo_texto(dc, br, trr, cy, &t, c);
    }
    add_hit(HitId::Entrada, rf(r.left, r.top, fim_txt, r.bottom), 0);
}

/// as sugestões do Início (mandam a frase para a IA)
const SUGESTOES: [&str; 3] = ["Tocar minha playlist de foco", "O que tenho amanhã?", "Timer de 25 min"];

/// um cartão claro com a borda fina (os mini-cartões do Início)
/// o tema do painel (página Temas, ajuste ilha_visual): 0 Apple (o padrão desde 02/12/2026), 1 Premium (o visual de 01/12,
/// manchas e degradês), 2 Grafite (preto, só contornos, ícones vazados), 3 Meia-noite (azul-marinho, ícones redondos,
/// a seleção cheia na cor de destaque). Na foto, --painel=ilha:notch:painel-x~grafite escolhe o tema sem gravar nada
fn visual_ilha() -> u8 {
    if let Some(v) = *VISUAL_FOTO.get() {
        return v;
    }
    if is_sobrio() && s().mode == Mode::Open { return 2; }
    match shell::setting("ilha_visual", "apple").as_str() {
        "premium" => 1,
        "grafite" => 2,
        "meianoite" => 3,
        "claro" => 4,
        _ => 0,
    }
}
static VISUAL_FOTO: Global<Option<u8>> = Global::new(None);
const VISUAIS: [(&str, &str); 5] = [("apple", "WacOS"), ("premium", "Premium"), ("grafite", "Grafite"), ("meianoite", "Meia-noite"), ("claro", "Claro")];
/// o tema Claro (4, pedido de 02/12/2026: "um tema branco"): em vez de redesenhar cada página, toda cor do painel passa
/// por tinta(). Ligado (só com o painel grande aberto), os tons neutros se invertem (o preto do fundo vira branco, o
/// texto branco vira quase preto, os véus brancos dos cartões viram véus escuros, como o Ajustes claro do iPhone) e as
/// cores vivas ficam. O mascote, as capas e as bolhas azuis do chat ficam de fora
static LUZ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn tinta(c: &Cor) -> Cor {
    if !LUZ.load(std::sync::atomic::Ordering::Relaxed) {
        return *c;
    }
    let (mx, mn) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    if mx - mn < 0.14 {
        // neutro: inverte (o branco puro vira o quase preto do texto do iOS)
        let f = |x: f32| (1.0 - x).clamp(0.11, 0.97);
        Cor { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
    } else if (c.r + c.g + c.b) / 3.0 > 0.72 {
        // cor viva clarinha (o texto de destaque clareado): escurece para ler no branco
        Cor { r: c.r * 0.72, g: c.g * 0.72, b: c.b * 0.72, a: c.a }
    } else {
        *c
    }
}
/// liga/desliga a tinta clara por um trecho (o mascote e as prévias desenham com as cores de verdade)
fn luz_pausa(on: bool) -> bool {
    LUZ.swap(on, std::sync::atomic::Ordering::Relaxed)
}
/// a cor dos cartões no Meia-noite
const NAVY: Cor = Cor { r: 0.42, g: 0.52, b: 1.0, a: 1.0 };
unsafe fn cartao(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, rad: f32, quente: bool) {
    if notch() && s().mode == Mode::Open {
        hub_card(dc, br, r, quente);
        return;
    }
    if painel_wacos_aberto() {
        let rr = rad.min(9.0);
        let fundo = if quente { 0x20262b } else { 0x171c20 };
        let contorno = if quente { 0x4a555d } else { 0x30373d };
        br.SetColor(&tinta(&hexcor(fundo, 1.0)));
        dc.FillRoundedRectangle(&comum::rr(r, rr, rr), br);
        br.SetColor(&tinta(&hexcor(contorno, 1.0)));
        dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rr, rr), br, 0.8, None);
        return;
    }
    match visual_ilha() {
        1 => {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if quente { 0.075 } else { 0.045 })));
            dc.FillRoundedRectangle(&comum::rr(r, rad, rad), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.07)));
            dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.4, r.top + 0.4, r.right - 0.4, r.bottom - 0.4), rad, rad), br, 0.8, None);
        }
        2 => {
            let rr_ = rad.min(10.0);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if quente { 0.05 } else { 0.015 })));
            dc.FillRoundedRectangle(&comum::rr(r, rr_, rr_), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if quente { 0.28 } else { 0.14 })));
            dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rr_, rr_), br, 1.0, None);
        }
        3 => {
            br.SetColor(&tinta(&alfa(NAVY, if quente { 0.20 } else { 0.13 })));
            dc.FillRoundedRectangle(&comum::rr(r, rad.min(16.0), rad.min(16.0)), br);
        }
        _ => {
            // (estilo Apple: o cinza dos grupos do Ajustes do iPhone, sem contorno)
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if quente { 0.11 } else { 0.075 })));
            dc.FillRoundedRectangle(&comum::rr(r, rad.min(12.0), rad.min(12.0)), br);
        }
    }
}

/// o Início do painel: o mascote grande com halo, a data, "Boa tarde, Alex." e a frase do dia; o campo de escrever; as
/// sugestões; embaixo o cartão da música tingido pela capa e os cartões de tarefas, hábito e o próximo compromisso
unsafe fn draw_inicio_grande(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, ca: RectF) {
    let st = s();
    let f = fonts();
    let a = ia();
    let wacos = painel_wacos_aberto();
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    let (l, r) = (ca.left, ca.right);
    let y = ca.top + 2.0;
    // o mascote com o halo da cor dele
    let mc = if wacos { acento_wacos() } else if a.mascote { masc_cor() } else { ac };
    if !painel_wacos_aberto() {
        mancha(dc, pt(l + 31.0, y + 33.0), 44.0, 44.0, col(mc.r, mc.g, mc.b, 0.5));
    }
    if a.mascote {
        draw_mascote(dc, br, pt(l + 31.0, y + 33.0), 50.0, Humor::Parado, 0.0, Adereco::Nada, -1.0);
    } else {
        sym(dc, br, "sparkles", around(l + 31.0, y + 33.0, 30.0, 30.0), WHITE);
    }
    let x = l + 72.0;
    // a data em caixa alta, na cor de destaque
    let hoje = comum::windows::Win32::System::SystemInformation::GetLocalTime();
    let pt_br = comum::idioma::pt();
    const DIAS: [&str; 7] = ["domingo", "segunda", "terça", "quarta", "quinta", "sexta", "sábado"];
    const DAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    const MESES: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let (dw, mm) = ((hoje.wDayOfWeek as usize).min(6), (hoje.wMonth as usize).clamp(1, 12) - 1);
    let data = if pt_br { format!("{}, {} de {}", DIAS[dw], hoje.wDay, MESES[mm]) } else { format!("{}, {} {}", DAYS[dw], MONTHS[mm], hoje.wDay) }.to_uppercase();
    text(dc, br, &data, &f.small, rf(x, y + 4.0, r, y + 18.0), if wacos { mc } else { clarear(mc, 0.35) });
    let oi = if hoje.wHour < 12 { "Bom dia" } else if hoje.wHour < 18 { "Boa tarde" } else { "Boa noite" };
    let nome = crate::assistente::primeiro_nome();
    text(dc, br, &format!("{}{}.", tr(oi), if nome.is_empty() { String::new() } else { format!(", {nome}") }), &fonte_painel(25.0, DWRITE_FONT_WEIGHT_EXTRA_BOLD), rf(x, y + 18.0, r, y + 50.0), WHITE);
    // a frase do dia, montada com o resumo
    let rs = crate::assistente::resumo();
    let tarefas = match rs.tarefas_abertas {
        0 => tr("Nenhuma tarefa aberta"),
        1 => tr("Você tem 1 tarefa aberta"),
        n => format!("{} {n} {}", tr("Você tem"), tr("tarefas abertas")),
    };
    let frase = if rs.proximo_evento.is_empty() { format!("{tarefas} {}", tr("e a agenda livre hoje.")) } else { format!("{tarefas} · {} {}.", tr("a seguir:"), rs.proximo_evento) };
    text(dc, br, &frase, &f.sub, rf(x, y + 50.0, r, y + 66.0), col(0.73, 0.73, 0.77, 1.0));
    // o campo de escrever
    draw_entrada(dc, br, rf(l, y + 80.0, r, y + 110.0));
    // as sugestões
    let mut sx = l;
    for (i, s_) in SUGESTOES.iter().enumerate() {
        let t = tr(s_);
        let w = largura_texto(&t, &f.small) + 22.0;
        if sx + w > r {
            break;
        }
        let q = rf(sx, y + 120.0, sx + w, y + 142.0);
        let quente = hover(HitId::Sugestao, i as i32);
        if wacos {
            br.SetColor(&tinta(&hexcor(if quente { 0x252c31 } else { 0x171c20 }, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(q, 7.0, 7.0), br);
            br.SetColor(&tinta(&hexcor(if quente { 0x59636a } else { 0x30373d }, 1.0)));
            dc.DrawRoundedRectangle(&comum::rr(rf(q.left + 0.5, q.top + 0.5, q.right - 0.5, q.bottom - 0.5), 7.0, 7.0), br, 0.8, None);
        } else {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if quente { 0.10 } else { 0.05 })));
            dc.FillRoundedRectangle(&comum::rr(q, 11.0, 11.0), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.10)));
            dc.DrawRoundedRectangle(&comum::rr(rf(q.left + 0.4, q.top + 0.4, q.right - 0.4, q.bottom - 0.4), 11.0, 11.0), br, 0.8, None);
        }
        text(dc, br, &t, &f.small, rf(q.left + 11.0, q.top, q.right - 4.0, q.bottom), if wacos && quente { acento_wacos() } else { col(0.9, 0.9, 0.93, 1.0) });
        if a.on {
            add_hit(HitId::Sugestao, q, i as i32);
        }
        sx += w + 6.0;
    }
    // embaixo: o cartão da música à esquerda e os mini-cartões à direita
    let (g0, g1) = (y + 154.0, ca.bottom);
    let mid = (l + r) / 2.0;
    let k1 = rf(l, g0, mid - 5.0, g1);
    let tc = if wacos { acento_wacos() } else { cor_da_capa_suave() };
    let has = st.m.has;
    add_hit(HitId::Painel, k1, 7); // o cartão inteiro abre a Música (os botões por cima ganham)
    let media_bg = if painel_wacos_aberto() {
        hexcor(0x171c20, 1.0)
    } else if has {
        col(tc.r * 0.16 + 0.03, tc.g * 0.16 + 0.02, tc.b * 0.16 + 0.02, 1.0)
    } else {
        col(1.0, 1.0, 1.0, 0.045)
    };
    br.SetColor(&tinta(&media_bg));
    let media_rad = if painel_wacos_aberto() { 9.0 } else { 15.0 };
    dc.FillRoundedRectangle(&comum::rr(k1, media_rad, media_rad), br);
    if has && !painel_wacos_aberto() {
        dc.PushAxisAlignedClip(&k1, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        mancha(dc, pt(k1.left + (k1.right - k1.left) * 0.2, k1.top + (k1.bottom - k1.top) * 0.1), (k1.right - k1.left) * 0.9, (k1.bottom - k1.top) * 0.75, col(tc.r, tc.g, tc.b, 0.5));
        dc.PopAxisAlignedClip();
    }
    let capa = rf(k1.left + 12.0, k1.top + 12.0, k1.left + 55.0, k1.top + 55.0);
    if has && st.art.is_some() && !painel_wacos_aberto() {
        mancha(dc, pt((capa.left + capa.right) / 2.0, capa.bottom), 30.0, 12.0, col(tc.r, tc.g, tc.b, 0.5));
    }
    draw_art(dc, br, capa, 9.0);
    let tx = capa.right + 10.0;
    if has {
        text(dc, br, &format!("{} {}", tr("Tocando no"), nome_do_app_tocando()).to_uppercase(), &f.small, rf(tx, capa.top - 1.0, k1.right - 10.0, capa.top + 13.0), clarear(tc, 0.65));
        text(dc, br, &st.m.title.clone(), &f.title, rf(tx, capa.top + 13.0, k1.right - 10.0, capa.top + 29.0), WHITE);
        text(dc, br, &st.m.artist.clone(), &f.small, rf(tx, capa.top + 29.0, k1.right - 10.0, capa.top + 43.0), clarear(tc, 0.7));
    } else {
        text(dc, br, &tr("Nada tocando"), &f.title, rf(tx, capa.top + 13.0, k1.right - 10.0, capa.top + 29.0), GRAY);
    }
    // as barrinhas e o botão branco de pausar
    let (bb, pr) = (k1.bottom - 12.0, 13.5);
    let mut bandas = [0.0f32; crate::espectro::N];
    let vivo = crate::espectro::bandas(&mut bandas);
    let t = (anim::now() / 1000.0) as f32;
    for i in 0..9 {
        let v = if vivo { bandas[i * 4 + 2] } else if st.m.playing { st.bars[i % 4] * (0.6 + 0.4 * (t * 3.0 + i as f32).sin()) } else { 0.12 };
        let h = 4.0 + v.clamp(0.0, 1.0) * 24.0;
        let bx = k1.left + 12.0 + i as f32 * 6.5;
        br.SetColor(&tinta(&if i % 2 == 0 { clarear(tc, 0.35) } else { clarear(tc, 0.5) }));
        dc.FillRoundedRectangle(&comum::rr(rf(bx, bb - h, bx + 3.8, bb), 1.9, 1.9), br);
    }
    let pc = pt(k1.right - 12.0 - pr, bb - pr);
    let home_play_fill = if wacos {
        if has { if hover(HitId::Play, 0) { hexcor(0xc9f274, 1.0) } else { acento_wacos() } } else { hexcor(0x30373d, 1.0) }
    } else if has {
        col(1.0, 1.0, 1.0, if hover(HitId::Play, 0) { 0.88 } else { 1.0 })
    } else {
        col(1.0, 1.0, 1.0, 0.25)
    };
    br.SetColor(&tinta(&home_play_fill));
    dc.FillEllipse(&ell(pc, pr, pr), br);
    let escuro = if wacos { hexcor(0x111417, 1.0) } else { col(tc.r * 0.15, tc.g * 0.1, tc.b * 0.1, 1.0) };
    sym(dc, br, if st.m.playing { "pause.fill" } else { "play.fill" }, around(pc.x + if st.m.playing { 0.0 } else { 1.0 }, pc.y, 10.0, 12.0), escuro);
    if has {
        add_hit(HitId::Play, around(pc.x, pc.y, pr * 2.0, pr * 2.0), 0);
    }
    // à direita: tarefas abertas e o maior hábito em sequência; embaixo, o "A seguir"
    let (x2, mid2) = (mid + 5.0, (mid + 5.0 + r) / 2.0);
    let alto = (g1 - g0 - 9.0) * 0.55;
    let c1 = rf(x2, g0, mid2 - 4.5, g0 + alto);
    let c2 = rf(mid2 + 4.5, g0, r, g0 + alto);
    let c3 = rf(x2, g0 + alto + 9.0, r, g1);
    let d = crate::assistente::dados();
    let (hab, seq) = d.habitos.iter().map(|h| (h.nome.clone(), crate::assistente::sequencia(h))).max_by_key(|x| x.1).unwrap_or_default();
    let mini = |c: RectF, cor: usize, simb: &str, valor: String, rotulo: String, sec: i32| {
        let quente = hover(HitId::Painel, sec);
        cartao(dc, br, c, 13.0, quente);
        quadradinho(dc, br, rf(c.left + 11.0, c.top + 11.0, c.left + 32.0, c.top + 32.0), SECAO_COR[cor], simb);
        text(dc, br, &valor, &fonte_painel(18.0, DWRITE_FONT_WEIGHT_EXTRA_BOLD), rf(c.left + 11.0, c.top + 36.0, c.right - 8.0, c.top + 58.0), WHITE);
        text(dc, br, &rotulo, &f.small, rf(c.left + 11.0, c.top + 58.0, c.right - 8.0, c.top + 72.0), col(0.66, 0.66, 0.71, 1.0));
        add_hit(HitId::Painel, c, sec);
    };
    mini(c1, 3, "checklist", rs.tarefas_abertas.to_string(), tr(if rs.tarefas_abertas == 1 { "tarefa aberta" } else { "tarefas abertas" }), 3);
    if hab.is_empty() {
        mini(c2, 5, "calendar.badge.clock", format!("{}/{}", rs.habitos_hoje, rs.habitos), tr("hábitos hoje"), 5);
    } else {
        mini(c2, 5, "calendar.badge.clock", format!("{seq} {}", tr(if seq == 1 { "dia" } else { "dias" })), format!("{} “{hab}”", tr("sequência em")), 5);
    }
    cartao(dc, br, c3, 13.0, false);
    let qy = (c3.top + c3.bottom) / 2.0;
    quadradinho(dc, br, rf(c3.left + 11.0, qy - 10.5, c3.left + 32.0, qy + 10.5), SECAO_COR[1], "calendar");
    let (linha1, linha2) = if rs.proximo_evento.is_empty() {
        (tr("Agenda livre hoje"), tr("nenhum compromisso pela frente"))
    } else {
        // "HH:MM título": quanto falta
        let pe = rs.proximo_evento.clone();
        let (hora, titulo) = pe.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((String::new(), pe.clone()));
        let falta = match (hora.get(0..2).and_then(|x| x.parse::<i32>().ok()), hora.get(3..5).and_then(|x| x.parse::<i32>().ok())) {
            (Some(hh), Some(mi)) if hora.len() == 5 => {
                let m = hh * 60 + mi - (hoje.wHour as i32 * 60 + hoje.wMinute as i32);
                if m <= 0 { String::new() } else if m < 60 { format!(" · {} {m} min", tr("em")) } else { format!(" · {} {} h", tr("em"), (m + 30) / 60) }
            }
            _ => String::new(),
        };
        (format!("{} {titulo}", tr("A seguir:")), format!("{}, {hora}{falta}", tr("hoje")))
    };
    text(dc, br, &linha1, &f.title, rf(c3.left + 42.0, qy - 15.0, c3.right - 10.0, qy + 1.0), WHITE);
    text(dc, br, &linha2, &f.small, rf(c3.left + 42.0, qy + 1.0, c3.right - 10.0, qy + 15.0), col(0.66, 0.66, 0.71, 1.0));
}

const PANEL_CONTENT_TOP_INSET: f32 = 52.0;
const HUB_DETAIL_BAR_H: f32 = 50.0;
const HUB_DETAIL_BODY_H: f32 = 360.0;
const HUB_DETAIL_TOTAL_H: f32 = HUB_DETAIL_BAR_H + HUB_DETAIL_BODY_H;
const HUB_GAP: f32 = 10.0;
const HUB_PAD: f32 = 14.0;
const HUB_MUSIC_ARG: i32 = -1;
const HUB_BACK_ARG: i32 = -2;

#[derive(Clone, Copy)]
struct ExpandedLayout {
    viewport_h: f32,
    max_scroll: f32,
}

fn hub_grid_height() -> f32 {
    let st = s();
    let media_h = if st.m.has { 146.0 } else { 112.0 };
    let left = media_h + HUB_GAP + 94.0;
    let right = 72.0 * 3.0 + HUB_GAP * 2.0;
    HUB_PAD * 2.0 + left.max(right)
}

/// Shared work-area cap for every expanded panel content view.
fn boring_header_h() -> f32 { s().bar_pt.max(36.0) }
fn expanded_max_viewport_h() -> f32 {
    let st = s();
    if st.foto.is_some() || st.wnd.0.is_null() {
        return HUB_DETAIL_TOTAL_H;
    }
    unsafe {
        let mon = mon_ilha();
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return HUB_DETAIL_TOTAL_H;
        }
        let scale = sc().max(0.5);
        let start_y = mi.rcMonitor.top + (DESVIO_Y.load(Ordering::Relaxed) as f32 * scale).round() as i32;
        let available = (mi.rcWork.bottom - start_y) as f32 / scale;
        let chrome = top_off() + if notch() { boring_header_h() + 12.0 } else { head_h() + 6.0 };
        ((available - chrome) / (panel_z() * panel_h_scale()).max(0.1)).max(0.0)
    }
}

fn hub_layout() -> ExpandedLayout {
    let st = s();
    let music = st.hub_music && st.tab == TAB_HOME;
    let content_h = if music { HUB_DETAIL_TOTAL_H } else { hub_grid_height() };
    let height_limit = if notch() {
        let scale = if (ia().panel_z - PANEL_Z_MEDIO).abs() < 0.01 { 0.75 } else { 1.0 };
        expanded_max_viewport_h() * scale
    } else {
        expanded_max_viewport_h()
    };
    let viewport_h = content_h.min(height_limit);
    let max_scroll = if music {
        (HUB_DETAIL_BODY_H - (viewport_h - HUB_DETAIL_BAR_H).max(0.0)).clamp(0.0, HUB_DETAIL_BODY_H)
    } else {
        (content_h - viewport_h).max(0.0)
    };
    ExpandedLayout { viewport_h, max_scroll }
}

// Keep live text measurement and painting in the same font and DIP coordinate space.
fn flow_live_text_format() -> IDWriteTextFormat {
    let tf = fonte_painel(11.5, DWRITE_FONT_WEIGHT_NORMAL);
    unsafe {
        let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    tf
}

fn flow_live_size(preview: &str, extra_w: f32) -> (f32, f32) {
    let preview = preview.trim();
    let min_w = 344.0 + extra_w;
    let max_w = (420.0 + extra_w).min(WMAX0 - 20.0);
    if preview.is_empty() {
        return (min_w, 52.0);
    }
    let tf = flow_live_text_format();
    let measured_w = unsafe {
        ui::dw().CreateTextLayout(&w(preview), &tf, (max_w - 32.0).max(1.0), 16384.0)
            .ok().and_then(|layout| {
                let mut metrics = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut metrics).ok().map(|_| metrics.width.ceil())
            }).unwrap_or(min_w - 32.0)
    };
    let width = (measured_w + 32.0).clamp(min_w, max_w);
    let text_h = flow_wrapped_text_h(preview, &tf, width - 32.0);
    // Leave room for the header, bottom padding and the existing spring overshoot.
    let max_body = (HMAX0 - top_off() - if notch() { s().bar_pt } else { 0.0 } - 16.0).max(70.0);
    (width, (54.0 + text_h).clamp(70.0, max_body))
}

fn flow_live_visible_text(preview: &str, tf: &IDWriteTextFormat, width: f32, height: f32) -> String {
    if flow_wrapped_text_h(preview, tf, width) <= height {
        return preview.to_owned();
    }
    // A long dictation can outgrow the viewport. Keep its newest text visible;
    // only shorten the rendered copy, never the Flow snapshot or history.
    let mut offsets: Vec<usize> = preview.char_indices().map(|(i, _)| i).collect();
    offsets.push(preview.len());
    let mut lo = 0;
    let mut hi = offsets.len() - 1;
    let mut best = String::new();
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = format!("…{}", preview[offsets[mid]..].trim_start());
        if flow_wrapped_text_h(&candidate, tf, width) <= height {
            best = candidate;
            if mid == 0 { break; }
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    best
}

fn flow_wrapped_text_h(text: &str, format: &IDWriteTextFormat, width: f32) -> f32 {
    if text.trim().is_empty() {
        return 16.0;
    }
    unsafe {
        if let Ok(layout) = ui::dw().CreateTextLayout(&w(text), format, width.max(1.0), 16384.0) {
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                return metrics.height.ceil().max(16.0);
            }
        }
    }
    16.0
}

fn flow_recent_row_h(item: &flow::DictationItem, title_format: &IDWriteTextFormat, text_width: f32) -> f32 {
    (flow_wrapped_text_h(&item.text, title_format, text_width) + 28.0).max(48.0)
}

fn flow_panel_natural_h(recent: &[flow::DictationItem], preview: &str) -> f32 {
    let title_format = fonte_painel(if notch() { 13.0 } else { 16.0 }, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    unsafe {
        let _ = title_format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    let preview_format = fonte_painel(11.5, DWRITE_FONT_WEIGHT_NORMAL);
    unsafe {
        let _ = preview_format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    let preview_h = if preview.trim().is_empty() {
        0.0
    } else {
        50.0 + flow_wrapped_text_h(preview.trim(), &preview_format, if notch() { boring_larg().0 - 38.0 - 24.0 - 28.0 } else { 600.0 })
    };
    let history_h = if recent.is_empty() {
        72.0
    } else {
        recent.iter().map(|item| flow_recent_row_h(item, &title_format, if notch() { boring_larg().0 - 38.0 - 24.0 - 130.0 } else { 502.0 }) + 6.0).sum()
    };
    (if notch() { 24.0 } else { PANEL_CONTENT_TOP_INSET }) + (56.0 + preview_h + if preview_h > 0.0 { 10.0 } else { 0.0 } + history_h).max(120.0)
}

fn expanded_natural_content_h() -> f32 {
    let st = s();
    if st.tab == TAB_IA {
        let a = ia();
        if a.sub == 0 && !px().liga {
            return px().chat_content_h.max(PANEL_H0);
        }
        if matches!(a.sub, 1 | 2 | 3 | 6) {
            let rows = ia_qtd(a.sub).max(2) as f32;
            return (70.0 + rows * 23.0).max(160.0);
        }
    }
    match st.tab {
        TAB_HOME if notch() && st.hub_music => if st.letra_on || BORING_MUSIC_QUEUE.load(Ordering::Relaxed) { 318.0 } else { 255.0 },
        TAB_HOME if notch() => {
            let devices = boring_battery_tiles().len();
            let rows = (devices + 3) / 4;
            boring_home_base_h() + rows as f32 * 46.0 + if BORING_BATTERY_DETAILS.load(Ordering::Relaxed) && st.has_battery { BORING_BATTERY_CARD_H + 10.0 } else { 0.0 }
        }
        TAB_HOME => if st.m.has { PANEL_H0 } else { 300.0 },
        TAB_FLOW => flow_panel_natural_h(&st.flow.recent, &st.flow.live.preview),
        TAB_CAPTURE => 250.0,
        TAB_T3 if notch() => (match st.t3_view { 1 => 310.0, 2 => 330.0, _ => 254.0 }) + if st.t3.threads.len() > 1 { ((st.t3.threads.len() + 2) / 3) as f32 * 72.0 } else { 0.0 },
        TAB_T3 => 400.0,
        TAB_TIMER => if st.t_run { 320.0 } else { 360.0 },
        TAB_CLIP => if st.clips.is_empty() { 180.0 } else { (84.0 + st.clips.len() as f32 * 56.0).max(180.0) },
        TAB_SHELF if notch() => 48.0 + ((st.shelf.len().max(1) + 5) / 6) as f32 * 96.0,
        TAB_SHELF => 224.0,
        TAB_STATS => 232.0 + pc_info().discos.len() as f32 * 46.0,
        TAB_QUOTA => ia_quota_natural_h(),
        _ => PANEL_H0,
    }
}

fn expanded_layout() -> ExpandedLayout {
    let st = s();
    if !notch() && st.hub_style && st.tab == TAB_HOME {
        return hub_layout();
    }
    let content_h = if st.expanded_content_override_h >= 120.0 {
        st.expanded_content_override_h
    } else {
        expanded_natural_content_h()
    };
    let content_h = if notch() && ia().grande { content_h.max(bolhas_conteudo_min()) } else { content_h };
    let viewport_h = content_h.min(expanded_max_viewport_h());
    ExpandedLayout { viewport_h, max_scroll: (content_h - viewport_h).max(0.0) }
}

/// Set a custom expanded content height in unscaled design points; pass zero to restore the section's built-in height.
/// The panel applies the shared work-area limit, viewport clip, hit-test clip and vertical wheel scroll.
pub fn set_expanded_content_height(height: f32) {
    let st = s();
    let next = if height.is_finite() && height > 0.0 { height.clamp(120.0, 16384.0) } else { 0.0 };
    let changed = (st.expanded_content_override_h - next).abs() > 0.5;
    st.expanded_content_override_h = next;
    st.panel_scroll = st.panel_scroll.clamp(0.0, expanded_layout().max_scroll);
    if changed && st.mode == Mode::Open && ia().grande {
        update();
    }
}

/// The current expanded content viewport height in unscaled design points.
pub fn expanded_content_viewport_h() -> f32 {
    expanded_layout().viewport_h
}

// The menu bar consumes claims from the last rendered notch frame, rather than
// guessing from settings. Only the monitor containing the visible notch yields
// its indicators; a hidden notch or another style never claims menu-bar space.
pub const STATUS_BATTERY: i32 = 1;
pub const STATUS_WEATHER: i32 = 2;
pub const STATUS_LYRICS: i32 = 4;
pub const STATUS_PRIV_MIC: i32 = 8;
pub const STATUS_PRIV_CAMERA: i32 = 16;
pub const STATUS_BT_BATTERY: i32 = 32;
static FRAME_STATUS: AtomicI32 = AtomicI32::new(0);
static PAINTED_STATUS: AtomicI32 = AtomicI32::new(0);

fn mark_menu_status(flag: i32) {
    FRAME_STATUS.fetch_or(flag, Ordering::Relaxed);
}

fn status_for_bar(visible: bool, same_monitor: bool, painted: i32, expanded_available: bool) -> i32 {
    if !visible || !same_monitor { return 0; }
    painted | if expanded_available { STATUS_BT_BATTERY } else { 0 }
}

pub fn menu_status(bar: HWND) -> i32 {
    let st = s();
    if st.foto.is_some() || st.wnd.0.is_null() || bar.0.is_null() || !st.on || !notch() || st.full || st.overview || !st.shown || st.mode == Mode::Hidden {
        return 0;
    }
    let visible = unsafe { IsWindowVisible(st.wnd).as_bool() } && st.a.x > 0.05;
    let same_monitor = unsafe {
        MonitorFromWindow(st.wnd, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST)
    };
    status_for_bar(visible, same_monitor, PAINTED_STATUS.load(Ordering::Relaxed), ia().grande)
}

#[cfg(test)]
mod menu_status_tests {
    use super::*;
    #[test]
    fn only_visible_notch_on_same_display_claims_indicators() {
        let flags = STATUS_BATTERY | STATUS_WEATHER | STATUS_PRIV_CAMERA;
        assert_eq!(status_for_bar(false, true, flags, true), 0);
        assert_eq!(status_for_bar(true, false, flags, true), 0);
        assert_eq!(status_for_bar(true, true, flags, true), flags | STATUS_BT_BATTERY);
        assert_eq!(status_for_bar(true, true, 0, false), 0);
        assert_eq!(status_for_bar(true, true, STATUS_WEATHER, false), STATUS_WEATHER);
    }
}

fn idle_weather() -> bool {
    shell::setting("ilha_idle_weather", "1") != "0"
}
fn idle_pc_battery() -> bool {
    shell::setting("ilha_idle_pc_battery", "1") != "0" && s().has_battery && (0..=100).contains(&s().bat_pct)
}

fn idle_slot_kind(left: bool) -> String {
    let (key, default) = if left {
        ("ilha_repouso_esquerda", if idle_weather() { "clima" } else { "off" })
    } else {
        ("ilha_repouso_direita", if idle_pc_battery() { "bateria" } else { "off" })
    };
    match shell::setting(key, default).as_str() {
        "tempo" => "clima".into(),
        "bateria" if shell::setting("ilha_bateria_local", "auto") == "barra" => "off".into(),
        value => value.into(),
    }
}

fn idle_slot_active(left: bool) -> bool {
    match idle_slot_kind(left).as_str() {
        // Reserve the wing before the first weather fetch so the notch does not jump in width later.
        "clima" => true,
        "bateria" => s().has_battery && (0..=100).contains(&s().bat_pct),
        "som" | "cpu" => true,
        // A monitor's capability may not be known yet; keep a stable wing and show "--" until read.
        "brilho" => true,
        _ => false,
    }
}

fn idle_slot_width(left: bool) -> f32 {
    if idle_slot_active(left) {
        if left { 54.0 } else { 63.0 }
    } else {
        0.0
    }
}

unsafe fn draw_idle_slot(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, cy: f32, left: bool) -> bool {
    let st = s();
    let f = fonts();
    let kind = idle_slot_kind(left);
    let (icon, mut ink, label) = match kind.as_str() {
        "clima" => {
            let Some((temp, code, day, gust_kmh)) = widgets::clima_notch() else { return false };
            mark_menu_status(STATUS_WEATHER);
            widgets::draw_notch_weather(dc, br, code, day, gust_kmh, if left { b.left + 18.0 } else { b.right - 51.0 }, cy, 12.0);
            let r = if left { rf(b.left + 29.0, cy - 8.0, b.left + 66.0, cy + 8.0) } else { rf(b.right - 43.0, cy - 8.0, b.right - 7.0, cy + 8.0) };
            text(dc, br, &format!("{temp:.0}°"), if left { &f.small } else { &f.small_r }, r, WHITE);
            return true;
        }
        "bateria" => {
            if !st.has_battery || !(0..=100).contains(&st.bat_pct) { return false; }
            mark_menu_status(STATUS_BATTERY);
            let icon = match (st.bat_ac, st.bat_pct) {
                (true, _) => "battery.100percent.bolt",
                (_, 88..) => "battery.100percent",
                (_, 63..=87) => "battery.75percent",
                (_, 38..=62) => "battery.50percent",
                (_, 13..=37) => "battery.25percent",
                _ => "battery.0percent",
            };
            (icon, if !st.bat_ac && st.bat_pct <= 20 { RED } else { WHITE }, format!("{}%", st.bat_pct))
        }
        "som" => {
            let cc = central::ilha_estado();
            let pct = (cc.volume.clamp(0.0, 1.0) * 100.0).round() as i32;
            let icon = if cc.mute || pct == 0 { "speaker.slash.fill" } else if pct < 34 { "speaker.wave.1.fill" } else if pct < 67 { "speaker.wave.2.fill" } else { "speaker.wave.3.fill" };
            (icon, WHITE, if cc.mute { "Muted".into() } else { format!("{pct}%") })
        }
        "brilho" => {
            let cc = central::ilha_estado();
            ("sun.max.fill", WHITE, if cc.bright >= 0.0 { format!("{:.0}%", cc.bright * 100.0) } else { "--".into() })
        }
        "cpu" => ("desktopcomputer", WHITE, format!("{:.0}%", st.st.cpu_now * 100.0)),
        _ => return false,
    };
    if !left && kind == "bateria" {
        ink = if !st.bat_ac && st.bat_pct <= 20 { RED } else { WHITE };
    }
    let (cx, r, tf) = if left {
        (b.left + 18.0, rf(b.left + 29.0, cy - 8.0, b.left + 66.0, cy + 8.0), &f.small)
    } else {
        (b.right - 50.0, rf(b.right - 43.0, cy - 8.0, b.right - 7.0, cy + 8.0), &f.small_r)
    };
    sym(dc, br, icon, around(cx, cy, 17.0, 12.0), ink);
    text(dc, br, &label, tf, r, ink);
    true
}

unsafe fn draw_boring_idle(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, cy: f32) {
    let st = s();
    let mut slot_box = b;
    slot_box.right -= if st.priv_ != 0 { 14.0 } else { 0.0 };
    if crate::cafeina::ligada() {
        // para dentro do espaço da direita, que fica no lugar (o clique do tempo mede a partir da borda)
        sym(dc, br, "cup.and.saucer.fill", around(slot_box.right - idle_slot_width(false) - 12.0, cy, 13.0, 12.0), ORANGE);
    }
    if !t3_active() {
        let _ = draw_idle_slot(dc, br, slot_box, cy, true);
    }
    let _ = draw_idle_slot(dc, br, slot_box, cy, false);
}

static BORING_BATTERY_DETAILS: AtomicBool = AtomicBool::new(false);
const BORING_BATTERY_CARD_H: f32 = 96.0;

#[derive(Clone, Copy, Default)]
struct BoringPowerReport {
    rate: Option<i32>,
    full: Option<i32>,
    design: Option<i32>,
    remaining: Option<i32>,
}
static BORING_POWER_REPORT: Mutex<Option<(std::time::Instant, BoringPowerReport)>> = Mutex::new(None);
static BORING_POWER_BUSY: AtomicBool = AtomicBool::new(false);

fn refresh_boring_power() {
    if BORING_POWER_REPORT.lock().unwrap().as_ref().is_some_and(|(at, _)| at.elapsed().as_secs() < 15) {
        return;
    }
    if BORING_POWER_BUSY.swap(true, Ordering::AcqRel) { return; }
    std::thread::spawn(|| {
        use comum::windows::Devices::Power::Battery;
        use comum::windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        let report = if initialized {
            Battery::AggregateBattery().and_then(|b| b.GetReport()).ok().map(|r| BoringPowerReport {
                rate: r.ChargeRateInMilliwatts().and_then(|v| v.Value()).ok(),
                full: r.FullChargeCapacityInMilliwattHours().and_then(|v| v.Value()).ok().filter(|v| *v > 0),
                design: r.DesignCapacityInMilliwattHours().and_then(|v| v.Value()).ok().filter(|v| *v > 0),
                remaining: r.RemainingCapacityInMilliwattHours().and_then(|v| v.Value()).ok().filter(|v| *v >= 0),
            }).unwrap_or_default()
        } else { BoringPowerReport::default() };
        if initialized { unsafe { RoUninitialize(); } }
        *BORING_POWER_REPORT.lock().unwrap() = Some((std::time::Instant::now(), report));
        BORING_POWER_BUSY.store(false, Ordering::Release);
    });
}

fn boring_power_report() -> BoringPowerReport {
    BORING_POWER_REPORT.lock().unwrap().as_ref()
        .filter(|(at, _)| at.elapsed().as_secs() < 45)
        .map(|(_, r)| *r).unwrap_or_default()
}

static BORING_DAY: AtomicI32 = AtomicI32::new(0);
static BORING_AGENDA_SCROLL: AtomicI32 = AtomicI32::new(0);
static BORING_SEEK_PREVIEW: AtomicI32 = AtomicI32::new(-1);
static BORING_GESTURE_Y: AtomicI32 = AtomicI32::new(i32::MIN);
static BORING_SCROLL_GESTURE: Mutex<(u64, i32)> = Mutex::new((0, 0));
fn boring_gestures() -> bool { shell::setting("ilha_gestos", "1") != "0" }
fn boring_close_gesture() -> bool { shell::setting("ilha_gestos_fechar", "1") != "0" }
fn boring_gesture_threshold() -> f32 { shell::setting("ilha_gestos_sensibilidade", "48").parse::<f32>().unwrap_or(48.0).clamp(16.0, 100.0) }
static BORING_AGENDA_UPCOMING: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, PartialEq, Eq)]
struct BoringAgendaKey {
    today: (i64, i64, i64, usize),
    day: i32,
    upcoming: bool,
}

#[derive(Default)]
struct BoringAgendaSnapshot {
    items: Vec<crate::assistente::NotchAgendaItem>,
    links: HashMap<i32, String>,
    connected: bool,
}

struct BoringAgendaCache {
    snapshot: Option<(BoringAgendaKey, std::time::Instant, Arc<BoringAgendaSnapshot>)>,
    loading: bool,
    revision: u64,
}

impl BoringAgendaCache {
    fn invalidate(&mut self) {
        self.snapshot = None;
        self.revision = self.revision.wrapping_add(1);
    }

    fn finish(&mut self, revision: u64, key: BoringAgendaKey, snapshot: Arc<BoringAgendaSnapshot>) {
        self.loading = false;
        if self.revision == revision {
            self.snapshot = Some((key, std::time::Instant::now(), snapshot));
        }
    }
}

static BORING_AGENDA_CACHE: Mutex<BoringAgendaCache> = Mutex::new(BoringAgendaCache {
    snapshot: None,
    loading: false,
    revision: 0,
});
static BORING_DRAWN_AGENDA: Global<Option<Arc<BoringAgendaSnapshot>>> = Global::new(None);

#[cfg(test)]
mod boring_agenda_tests {
    use super::*;

    #[test]
    fn invalidation_discards_a_refresh_already_in_flight() {
        let key = BoringAgendaKey { today: (2026, 12, 12, 6), day: 0, upcoming: true };
        let mut cache = BoringAgendaCache { snapshot: None, loading: true, revision: 0 };
        let original = cache.revision;
        cache.invalidate();
        cache.finish(original, key, Arc::default());
        assert!(cache.snapshot.is_none() && !cache.loading);

        let refreshed = Arc::new(BoringAgendaSnapshot { connected: true, ..Default::default() });
        cache.finish(cache.revision, key, Arc::clone(&refreshed));
        let (actual_key, _, actual) = cache.snapshot.unwrap();
        assert!(actual_key == key && actual.connected && Arc::ptr_eq(&actual, &refreshed));
    }
}

fn boring_photo_agenda() -> Arc<BoringAgendaSnapshot> {
    static EXAMPLE: OnceLock<Arc<BoringAgendaSnapshot>> = OnceLock::new();
    static EMPTY: OnceLock<Arc<BoringAgendaSnapshot>> = OnceLock::new();
    if !crate::foto::exemplo() {
        return EMPTY.get_or_init(Arc::default).clone();
    }
    EXAMPLE.get_or_init(|| Arc::new(BoringAgendaSnapshot {
        items: vec![
            crate::assistente::NotchAgendaItem { title: "Review project plan".into(), time: "Hoy · 10:00–11:00".into(), reminder: false, task: false, id: 0, due: 0, end: 0, all_day: false },
            crate::assistente::NotchAgendaItem { title: "Prepare presentation".into(), time: "Mañana · Tarea".into(), reminder: false, task: true, id: 0, due: 0, end: 1, all_day: true },
            crate::assistente::NotchAgendaItem { title: "Team check-in".into(), time: "14/12 · 09:00–09:30".into(), reminder: false, task: false, id: 0, due: 0, end: 1, all_day: false },
        ],
        ..Default::default()
    })).clone()
}

fn boring_agenda(day: i32, upcoming: bool) -> Option<Arc<BoringAgendaSnapshot>> {
    if shell::foto() {
        return Some(boring_photo_agenda());
    }
    let key = BoringAgendaKey { today: crate::assistente::notch_date(0), day, upcoming };
    let mut cache = BORING_AGENDA_CACHE.lock().unwrap();
    let matching = cache.snapshot.as_ref().filter(|(cached, _, _)| *cached == key);
    let snapshot = matching.map(|(_, _, snapshot)| Arc::clone(snapshot));
    if cache.loading || matching.is_some_and(|(_, at, _)| at.elapsed().as_secs() < 2) {
        return snapshot;
    }
    let revision = cache.revision;
    cache.loading = true;
    drop(cache);

    // Keep local calendar and account I/O off the drawing thread.
    if std::thread::Builder::new().spawn(move || {
        let items = if key.upcoming {
            crate::assistente::notch_upcoming_agenda()
        } else {
            crate::assistente::notch_agenda(key.day)
        };
        let snapshot = Arc::new(BoringAgendaSnapshot {
            items,
            links: crate::assistente::notch_meeting_links(),
            connected: comum::google_calendar::connected(),
        });
        BORING_AGENDA_CACHE.lock().unwrap().finish(revision, key, snapshot);
        post(WM_IL_AGENDA, 0, 0);
    }).is_err() {
        BORING_AGENDA_CACHE.lock().unwrap().loading = false;
    }
    snapshot
}

// Keep calendar hit testing live, but reuse DirectWrite shaping while music animates.
unsafe fn calendar_label(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, value: &str, tf: &IDWriteTextFormat, r: RectF, color: Cor) {
    if value.is_empty() { return; }
    type Label = (IDWriteTextFormat, String, [f32; 2], IDWriteTextLayout);
    static LABELS: Global<Vec<Label>> = Global::new(Vec::new());
    let labels = LABELS.get();
    let size = [r.right - r.left, r.bottom - r.top];
    let layout = match labels.iter().find(|(font, label, dims, _)| font.as_raw() == tf.as_raw() && *dims == size && label == value) {
        Some((_, _, _, layout)) => layout,
        None => {
            let Ok(layout) = ui::dw().CreateTextLayout(&w(value), tf, size[0], size[1]) else {
                return text(dc, br, value, tf, r, color);
            };
            if labels.len() >= 48 { labels.remove(0); }
            labels.push((tf.clone(), value.to_owned(), size, layout));
            &labels.last().unwrap().3
        }
    };
    br.SetColor(&tinta(&color));
    dc.DrawTextLayout(pt(r.left, r.top), layout, br, D2D1_DRAW_TEXT_OPTIONS_CLIP);
}

/// quantos compromissos cabem na altura da agenda
fn boring_agenda_linhas(altura: f32) -> usize {
    (((altura - 49.0) / 22.0).max(3.0)) as usize
}
unsafe fn draw_boring_calendar(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let f = fonts();
    let day = BORING_DAY.load(Ordering::Relaxed);
    let (_, month, _, _) = crate::assistente::notch_date(day);
    // Reuse localized strings for the full animation, including when switching days.
    type DateLabels = (usize, [String; 12], [String; 7]);
    static LABELS: Global<Option<DateLabels>> = Global::new(None);
    let lang = idioma::current();
    let cache = LABELS.get();
    if cache.as_ref().is_none_or(|entry| entry.0 != lang) {
        *cache = Some((lang,
            std::array::from_fn(|i| idioma::month_name(i as i32 + 1, true).trim_end_matches('.').into()),
            std::array::from_fn(|i| idioma::day_name(i as i32, 1).trim_end_matches('.').into())));
    }
    let Some((_, months, week)) = cache.as_ref() else { return };
    calendar_label(dc, br, &months[(month - 1).clamp(0, 11) as usize], &f.title, rf(b.left, b.top + 4.0, b.left + 42.0, b.top + 22.0), WHITE);

    let upcoming = BORING_AGENDA_UPCOMING.load(Ordering::Relaxed);
    let agenda_mode = rf(b.left, b.top + 22.0, b.left + 42.0, b.top + 42.0);
    calendar_label(dc, br, &notch_text("Próximos", "Next", "Próximos"), &fonte_painel(8.0, DWRITE_FONT_WEIGHT_MEDIUM), agenda_mode, if upcoming { WHITE } else { GRAY });
    add_hit(HitId::BoringCalendarDay, agenda_mode, 100);
    let ac = ui::accent();
    let first = (day - 2).clamp(-7, 10);
    for i in 0..5 {
        let offset = first + i;
        let (_, _, date, weekday) = crate::assistente::notch_date(offset);
        let x = b.left + 43.0 + i as f32 * 33.0;
        let r = rf(x, b.top, x + 31.0, b.top + 44.0);
        if offset == day && !upcoming {
            br.SetColor(&tinta(&col(ac.r, ac.g, ac.b, 0.28)));
            dc.FillRoundedRectangle(&comum::rr(r, 8.0, 8.0), br);
        }
        calendar_label(dc, br, &week[weekday], &f.small_c, rf(x, b.top + 2.0, x + 31.0, b.top + 17.0), if day == offset { WHITE } else { GRAY });
        if offset == 0 {
            br.SetColor(&tinta(&ac));
            dc.FillEllipse(&ell(pt(x + 15.5, b.top + 30.0), 10.0, 10.0), br);
        }
        calendar_label(dc, br, &date.to_string(), &f.small_c, rf(x, b.top + 20.0, x + 31.0, b.top + 40.0), if offset == day || offset == 0 { WHITE } else { GRAY });
        add_hit(HitId::BoringCalendarDay, r, offset);
    }
    let drawn = BORING_DRAWN_AGENDA.get();
    *drawn = boring_agenda(day, upcoming);
    let Some(agenda) = drawn.as_ref() else { return };
    let items = &agenda.items;
    let first = BORING_AGENDA_SCROLL.load(Ordering::Relaxed).max(0) as usize;
    let linhas = boring_agenda_linhas(b.bottom - b.top);
    let first = first.min(items.len().saturating_sub(linhas));
    let list = rf(b.left, b.top + 48.0, b.right, b.bottom);
    add_hit(HitId::BoringCalendarList, list, 0);
    let account = rf(b.left, b.bottom + 3.0, b.right, b.bottom + 22.0);
    if !agenda.connected {
        calendar_label(dc, br, &tr("Google Calendar · Connect"), &f.small_c, account, if hover(HitId::BoringCalendarOpen, -2) { WHITE } else { GRAY });
        add_hit(HitId::BoringCalendarOpen, account, -2);
    }
    if items.is_empty() {
        sym(dc, br, "calendar.badge.checkmark", around((b.left + b.right) / 2.0, b.top + 75.0, 22.0, 22.0), GRAY);
        calendar_label(dc, br, &tr("No events or reminders"), &f.small_c, rf(b.left, b.top + 88.0, b.right, b.top + 106.0), GRAY);
    } else {
        for (row, item) in items.iter().skip(first).take(linhas).enumerate() {
            let y = b.top + 49.0 + row as f32 * 22.0;
            let row = rf(b.left, y, b.right, y + 22.0);
            let name_x = if item.reminder || item.task { b.left + 21.0 } else { b.left + 10.0 };
            if item.task {
                br.SetColor(&tinta(&ac));
                sym(dc, br, "checklist", around(b.left + 8.0, y + 11.0, 12.0, 12.0), ac);
            } else if item.reminder {
                br.SetColor(&tinta(&ORANGE));
                dc.DrawEllipse(&ell(pt(b.left + 8.0, y + 11.0), 6.0, 6.0), br, 1.7, None);
                if item.id > 0 { add_hit(HitId::BoringReminderComplete, rf(b.left, y, b.left + 18.0, y + 22.0), item.id); }
            } else {
                br.SetColor(&tinta(&ac));
                dc.FillRoundedRectangle(&comum::rr(rf(b.left + 2.0, y + 3.0, b.left + 5.0, y + 18.0), 1.5, 1.5), br);
                add_hit(HitId::BoringCalendarOpen, row, item.id);
            }
            let time_width = if item.reminder || item.task { 40.0 } else { 77.0 };
            let join = !item.reminder && !item.task && agenda.links.contains_key(&item.id);
            let right = b.right - if join { 32.0 } else { 0.0 };
            if upcoming {
                calendar_label(dc, br, &item.title, &fonte_painel(10.0, DWRITE_FONT_WEIGHT_MEDIUM), rf(name_x, y - 1.0, right - 2.0, y + 12.0), WHITE);
                calendar_label(dc, br, &item.time, &fonte_painel(8.5, DWRITE_FONT_WEIGHT_NORMAL), rf(name_x, y + 10.0, right - 2.0, y + 22.0), GRAY);
            } else {
                calendar_label(dc, br, &item.title, &f.small, rf(name_x, y, right - time_width - 4.0, y + 20.0), WHITE);
                calendar_label(dc, br, &item.time, &f.small_r, rf(right - time_width, y, right - 2.0, y + 20.0), GRAY);
            }
            if join {
                let button = rf(right + 1.0, y + 2.0, b.right - 1.0, y + 20.0);
                br.SetColor(&tinta(&col(ac.r, ac.g, ac.b, if hover(HitId::BoringMeetingJoin, item.id) { 0.55 } else { 0.25 })));
                dc.FillRoundedRectangle(&comum::rr(button, 6.0, 6.0), br);
                calendar_label(dc, br, &tr("Join"), &f.small_c, button, WHITE);
                add_hit(HitId::BoringMeetingJoin, button, item.id);
            }
        }
    }
}

unsafe fn draw_boring_shelf(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let layout = expanded_layout();
    let viewport = rf(b.left, b.top, b.right, b.top + (b.bottom - b.top).min(layout.viewport_h).max(0.0));
    let old_clip = *HIT_CLIP.get();
    let hit = hit_space_rect(viewport);
    *HIT_CLIP.get() = Some(old_clip.map(|old| clip_hit_rect(old, hit)).unwrap_or(hit));
    dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let l = b.left + 12.0;
    let r = b.right - 12.0;
    let top = b.top + 8.0 - st.panel_scroll.clamp(0.0, layout.max_scroll);
    let rows = (st.shelf.len().max(1) + 5) / 6;
    // o painel tem a altura da coluna de bolhas: a área de soltar ocupa a sobra
    let fim = (top + rows as f32 * 96.0 + 8.0).max(viewport.bottom - 4.0);
    let share = rf(l, top, l + 106.0, fim);
    let area = rf(l + 118.0, top, r, fim);
    let style = ui::d2d().CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_CUSTOM, dashOffset: 0.0 }, Some(&[10.0, 10.0])).ok();
    let ac = ui::accent();
    br.SetColor(&tinta(&if st.drag_in { col(ac.r, ac.g, ac.b, 0.9) } else { col(1.0, 1.0, 1.0, 0.1) }));
    dc.DrawRoundedRectangle(&comum::rr(area, 16.0, 16.0), br, 3.0, style.as_ref());
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hover(HitId::BoringShelfShare, 0) { 0.22 } else { 0.10 })));
    dc.DrawRoundedRectangle(&comum::rr(share, 12.0, 12.0), br, 3.0, style.as_ref());
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.09)));
    let meio = (top + fim) / 2.0;
    dc.FillEllipse(&ell(pt(l + 53.0, meio - 14.0), 27.5, 27.5), br);
    sym(dc, br, "square.and.arrow.up", around(l + 53.0, meio - 14.0, 28.0, 28.0), WHITE);
    let selection = BORING_SHELF_SELECTION.lock().unwrap().clone();
    let selected_count = st.shelf.iter().filter(|p| selection.contains(p)).count();
    let share_label = if selected_count > 0 { format!("{} ({})", tr("Compartilhar"), selected_count) } else { tr("Compartilhar") };
    text(dc, br, &share_label, &f.small_c, rf(l, meio + 20.0, l + 106.0, meio + 40.0), GRAY);
    add_hit(HitId::BoringShelfShare, share, 0);
    let l = area.left;
    if st.shelf.is_empty() {
        sym(dc, br, "tray.and.arrow.down.fill", around((l + r) / 2.0, meio - 14.0, 30.0, 30.0), GRAY);
        text(dc, br, &tr("Arraste arquivos para cá"), &f.small_c, rf(l, meio + 12.0, r, meio + 34.0), GRAY);
    } else {
        let rt: ID2D1RenderTarget = dc.cast().unwrap();
        let width = (r - l - 16.0) / 6.0;
        for i in 0..st.shelf.len() {
            let x = l + 8.0 + (i % 6) as f32 * width;
            let y = top + 8.0 + (i / 6) as f32 * 96.0;
            let cell = rf(x + 2.0, y, x + width - 2.0, y + 84.0);
            if cell.bottom < viewport.top || cell.top > viewport.bottom { continue; }
            let path = st.shelf[i].clone();
            let selected = selection.contains(&path);
            let cx = (cell.left + cell.right) / 2.0;
            if selected || hover(HitId::Shelf, i as i32) {
                br.SetColor(&tinta(&if selected { col(ac.r, ac.g, ac.b, 0.18) } else { col(1.0, 1.0, 1.0, 0.08) }));
                dc.FillRoundedRectangle(&comum::rr(cell, 12.0, 12.0), br);
            }
            if let Some(bmp) = shelf_icon(&rt, &path) {
                let dim = bmp.GetSize();
                let k = (42.0 / dim.width.max(1.0)).min(42.0 / dim.height.max(1.0));
                dc.DrawBitmap(&bmp, Some(&around(cx, y + 25.0, dim.width * k, dim.height * k)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            } else {
                sym(dc, br, "doc.fill", around(cx, y + 25.0, 28.0, 36.0), GRAY);
            }
            text(dc, br, path.rsplit('\\').next().unwrap_or(&path), &f.small_c, rf(cell.left + 2.0, y + 47.0, cell.right - 2.0, y + 65.0), WHITE);
            add_hit(HitId::Shelf, rf(cell.left, cell.top, cell.right, y + 65.0), i as i32);
            let select_center = pt(cell.right - 9.0, cell.top + 9.0);
            br.SetColor(&tinta(&if selected { ac } else { GRAY }));
            if selected { dc.FillEllipse(&ell(select_center, 7.0, 7.0), br); }
            else { dc.DrawEllipse(&ell(select_center, 7.0, 7.0), br, 1.3, None); }
            if selected { sym(dc, br, "checkmark", around(select_center.x, select_center.y, 9.0, 9.0), WHITE); }
            add_hit(HitId::BoringShelfSelect, around(select_center.x, select_center.y, 20.0, 20.0), i as i32);
            for (id, icon, dx) in [(HitId::BoringShelfPreview, "eye", -13.0), (HitId::BoringShelfRemove, "xmark", 13.0)] {
                let control = around(cx + dx, y + 74.0, 23.0, 18.0);
                sym(dc, br, icon, around(cx + dx, y + 74.0, 11.0, 11.0), GRAY);
                add_hit(id, control, i as i32);
            }
        }
    }
    dc.PopAxisAlignedClip();
    *HIT_CLIP.get() = old_clip;
}

fn stop_boring_mirror() {
    ilha_mirror::stop();
    unsafe { let _ = KillTimer(s().wnd, TM_BORING_MIRROR); }
    BORING_MIRROR_BITMAP.with(|cache| *cache.borrow_mut() = None);
}
thread_local! {
    static BORING_MIRROR_BITMAP: std::cell::RefCell<Option<(u64, ID2D1Bitmap)>> = const { std::cell::RefCell::new(None) };
}
unsafe fn draw_boring_mirror(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    // Keep the switch control outside the live frame so it is usable even if capture fails.
    let choice = ilha_mirror::camera_choice();
    let b = if let Some((name, count)) = choice {
        let control = rf(b.left, b.bottom - 22.0, b.right, b.bottom);
        let label = if count > 1 { format!("{} · ›", name) } else { name };
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if count > 1 && hover(HitId::BoringMirrorCamera, 0) { 0.18 } else { 0.06 })));
        dc.FillRoundedRectangle(&comum::rr(control, 6.0, 6.0), br);
        text(dc, br, &label, &fonts().small_c, control, WHITE);
        if count > 1 { add_hit(HitId::BoringMirrorCamera, control, 0); }
        rf(b.left, b.top, b.right, b.bottom - 26.0)
    } else { b };
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.06)));
    dc.FillRoundedRectangle(&comum::rr(b, 13.0, 13.0), br);
    let Some(frame) = ilha_mirror::snapshot() else {
        let f = fonts();
        let cx = (b.left + b.right) / 2.0;
        let cy = (b.top + b.bottom) / 2.0;
        sym(dc, br, "web.camera", around(cx, cy - 14.0, 22.0, 22.0), GRAY);
        let title = if ilha_mirror::status() == 3 { "Camera unavailable" } else { "Starting camera" };
        text(dc, br, &tr(title), &f.small_c, rf(b.left + 4.0, cy + 6.0, b.right - 4.0, cy + 24.0), GRAY);
        return;
    };
    let bitmap = BORING_MIRROR_BITMAP.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.as_ref().map(|(seq, _)| *seq) != Some(frame.seq) {
            *cache = ui::bitmap(&dc.cast().unwrap(), frame.width, frame.height, &frame.pixels).map(|bitmap| (frame.seq, bitmap));
        }
        cache.as_ref().map(|(_, bitmap)| bitmap.clone())
    });
    let Some(bitmap) = bitmap else { return; };
    let (w, h) = (frame.width as f32, frame.height as f32);
    let target_ratio = (b.right - b.left) / (b.bottom - b.top).max(1.0);
    let (sw, sh) = if w / h > target_ratio { (h * target_ratio, h) } else { (w, w / target_ratio) };
    let src = rf((w - sw) / 2.0, (h - sh) / 2.0, (w + sw) / 2.0, (h + sh) / 2.0);
    let Ok(geo) = ui::d2d().CreateRoundedRectangleGeometry(&comum::rr(b, 13.0, 13.0)) else { return; };
    layer_op(dc, 1.0, Some(geo.cast().unwrap()), None, INF);
    let mut old = Default::default();
    dc.GetTransform(&mut old);
    dc.SetTransform(&mat::mul(&mat::scale(-1.0, 1.0, (b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0), &old));
    dc.DrawBitmap(&bitmap, Some(&b), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&src), None);
    dc.SetTransform(&old);
    dc.PopLayer();
}

struct BoringBatteryTile {
    name: String,
    part: String,
    level: i32,
    icon: Option<&'static str>,
    right_level: Option<i32>,
    ear: u8, // 0 generic, 1 left, 2 right, 3 both, 4 case
}
fn peripherals_enabled_in_notch() -> bool {
    shell::setting("ilha", "0") == "1"
        && notch()
        && shell::setting("ilha_perifericos", "0") == "1"
}
fn boring_battery_tiles() -> Arc<[BoringBatteryTile]> {
    // Layout and painting use the same device list, even when a poll finishes mid-frame.
    static TILES: Global<Option<(f64, Arc<[BoringBatteryTile]>)>> = Global::new(None);
    let now = anim::now();
    let cache = TILES.get();
    if let Some((at, tiles)) = cache.as_ref() {
        if now - at < 250.0 { return Arc::clone(tiles); }
    }
    let tiles: Arc<[BoringBatteryTile]> = collect_battery_tiles().into();
    *cache = Some((now, Arc::clone(&tiles)));
    tiles
}
fn collect_battery_tiles() -> Vec<BoringBatteryTile> {
    let mut tiles = Vec::new();
    if !peripherals_enabled_in_notch() { return tiles; }
    if crate::shell::foto() {
        if crate::foto::exemplo() {
            tiles.push(BoringBatteryTile { name: "Example earbuds".into(), part: String::new(), level: 78, icon: None, right_level: Some(56), ear: 3 });
            tiles.push(BoringBatteryTile { name: "Example earbuds".into(), part: tr("Case"), level: 92, icon: None, right_level: None, ear: 4 });
            tiles.push(BoringBatteryTile { name: "Example mouse".into(), part: String::new(), level: 17, icon: Some("computermouse.fill"), right_level: None, ear: 0 });
        }
        return tiles;
    }
    crate::perifericos::refresh();
    let peripherals = crate::perifericos::list();
    let bluetooth = central::bluetooth_batteries();
    for p in peripherals.iter().filter(|p| p.is_24g) {
        // A device can be paired over Bluetooth and a receiver. Avoid showing
        // it twice when both reports describe the same named device.
        if bluetooth.iter().any(|d| d.name.trim().eq_ignore_ascii_case(p.name.trim())) { continue; }
        let icon = match p.kind {
            crate::perifericos::Kind::Keyboard => "tabler.keyboard",
            crate::perifericos::Kind::Mouse => "tabler.mouse",
            crate::perifericos::Kind::Headphones => "tabler.headphones",
            crate::perifericos::Kind::Earbuds => "tabler.device-airpods",
        };
        tiles.push(BoringBatteryTile { name: p.name.clone(), part: String::new(), level: p.battery as i32, icon: Some(icon), right_level: None, ear: 0 });
    }
    for device in bluetooth {
        // Reuse the PnP-backed classification, including model names such as BT5.0 KB.
        let id = format!("bt:{:012x}", device.address);
        let icon = match peripherals.iter().find(|p| p.id == id).map(|p| p.kind) {
            Some(crate::perifericos::Kind::Keyboard) => "tabler.keyboard",
            Some(crate::perifericos::Kind::Mouse) => "tabler.mouse",
            Some(crate::perifericos::Kind::Headphones) => "tabler.headphones",
            Some(crate::perifericos::Kind::Earbuds) => "tabler.device-airpods",
            None => central::bt_device_symbol(&device.name),
        };
        if device.parts.is_empty() {
            if (0..=100).contains(&device.battery) {
                tiles.push(BoringBatteryTile { name: device.name, part: String::new(), level: device.battery, icon: Some(icon), right_level: None, ear: 0 });
            }
            continue;
        }
        let mut left = None;
        let mut right = None;
        let mut case = None;
        for (i, part) in device.parts.iter().enumerate() {
            if !(0..=100).contains(&part.level) { continue; }
            let lower = part.label.to_lowercase();
            match lower.as_str() {
                "left" | "left earbud" | "left headphone" => left = Some(part.level),
                "right" | "right earbud" | "right headphone" => right = Some(part.level),
                "case" | "charging case" => case = Some(part.level),
                _ => {
                    // A generic GATT battery label describes this device's charge, not another accessory.
                    tiles.push(BoringBatteryTile { name: device.name.clone(), part: if lower.is_empty() { format!("{} {}", tr("Bateria"), i + 1) } else { part.label.clone() }, level: part.level, icon: Some(icon), right_level: None, ear: 0 });
                }
            }
        }
        match (left, right) {
            (Some(l), Some(r)) => tiles.push(BoringBatteryTile { name: device.name.clone(), part: String::new(), level: l, icon: None, right_level: Some(r), ear: 3 }),
            (Some(l), None) => tiles.push(BoringBatteryTile { name: device.name.clone(), part: tr("Left"), level: l, icon: None, right_level: None, ear: 1 }),
            (None, Some(r)) => tiles.push(BoringBatteryTile { name: device.name.clone(), part: tr("Right"), level: r, icon: None, right_level: None, ear: 2 }),
            _ => {}
        }
        if let Some(level) = case {
            tiles.push(BoringBatteryTile { name: device.name.clone(), part: tr("Case"), level, icon: None, right_level: None, ear: 4 });
        }
    }
    tiles
}

unsafe fn boring_ear_icon(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, ear: u8) {
    br.SetColor(&tinta(&WHITE));
    if ear == 4 {
        let r = rf(c.x - 6.0, c.y - 4.5, c.x + 6.0, c.y + 4.5);
        dc.DrawRoundedRectangle(&comum::rr(r, 2.4, 2.4), br, 1.15, None);
        dc.DrawLine(pt(r.left, c.y - 1.0), pt(r.right, c.y - 1.0), br, 0.9, None);
        return;
    }
    for side in [1u8, 2] {
        if ear != 3 && ear != side { continue; }
        let sign = if side == 1 { -1.0 } else { 1.0 };
        let x = c.x + if ear == 3 { sign * 3.2 } else { 0.0 };
        dc.FillEllipse(&ell(pt(x, c.y - 2.0), 2.7, 2.3), br);
        let stem_x = x + sign * 1.1;
        dc.DrawLine(pt(stem_x, c.y - 0.7), pt(stem_x, c.y + 4.0), br, 2.3, redondo().as_ref());
    }
}

unsafe fn boring_half_ring(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, start: f32, fraction: f32, color: Cor) {
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 { return; }
    let rad = 12.0;
    let end = start + (std::f32::consts::PI - 0.18) * fraction;
    if let Ok(g) = ui::d2d().CreatePathGeometry() {
        if let Ok(sk) = g.Open() {
            sk.BeginFigure(pt(c.x + rad * start.cos(), c.y + rad * start.sin()), D2D1_FIGURE_BEGIN_HOLLOW);
            sk.AddArc(&D2D1_ARC_SEGMENT { point: pt(c.x + rad * end.cos(), c.y + rad * end.sin()), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sk.Close();
            br.SetColor(&tinta(&color));
            dc.DrawGeometry(&g, br, 2.5, redondo().as_ref());
        }
    }
}

unsafe fn draw_boring_device_ring(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, c: Ponto, pct: i32) {
    let rad = 12.0;
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.20)));
    dc.DrawEllipse(&ell(c, rad, rad), br, 2.5, None);
    if pct <= 0 { return; }
    br.SetColor(&tinta(&if pct <= 20 { RED } else { GREEN }));
    if pct >= 100 {
        dc.DrawEllipse(&ell(c, rad, rad), br, 2.5, None);
        return;
    }
    if let Ok(g) = ui::d2d().CreatePathGeometry() {
        if let Ok(sk) = g.Open() {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * pct as f32 / 100.0;
            sk.BeginFigure(pt(c.x, c.y - rad), D2D1_FIGURE_BEGIN_HOLLOW);
            sk.AddArc(&D2D1_ARC_SEGMENT { point: pt(c.x + rad * a.cos(), c.y + rad * a.sin()), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if pct > 50 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sk.Close();
            dc.DrawGeometry(&g, br, 2.5, redondo().as_ref());
        }
    }
}

// Boring Notch home: artwork beside song information, flat timeline and transport.
// The device row is the requested Windows-only addition; no device data in the closed view.
fn boring_home_base_h() -> f32 {
    (BORING_OPEN_H - s().bar_pt - 6.0).max(160.0)
}

/// a sobra de altura do Início quando a coluna de bolhas é mais alta que o conteúdo: a capa e a agenda crescem com ela
fn boring_home_folga() -> f32 {
    if !notch() || !ia().grande || s().expanded_content_override_h >= 120.0 {
        return 0.0;
    }
    (expanded_layout().viewport_h - expanded_natural_content_h()).clamp(0.0, 132.0)
}
/// o lado da capa e o quanto ela desce no cartão do Início
fn boring_home_capa(folga: f32) -> (f32, f32) {
    boring_home_capa_em(boring_larg().0, folga)
}
/// num notch de `larg` pt: a capa cede para os cinco controles da música caberem antes da agenda
fn boring_home_capa_em(larg: f32, folga: f32) -> (f32, f32) {
    let musica = larg - 38.0 - 24.0 - 230.0;
    let lado = (90.0 + folga.min(44.0)).min(musica - 20.0 - 116.0);
    (lado, (90.0 + folga - lado) / 2.0)
}

/// Marquee measured with DirectWrite, clipped to one line, holding at the start before each pass.
unsafe fn boring_marquee(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, value: &str, format: &IDWriteTextFormat, r: RectF, color: Cor) {
    let width = (r.right - r.left).max(1.0);
    // The title and artist rarely change. Avoid measuring both on every refresh.
    static WIDTHS: Global<Vec<(IDWriteTextFormat, String, f32)>> = Global::new(Vec::new());
    let widths = WIDTHS.get();
    let full = match widths.iter().find(|(tf, text, _)| tf.as_raw() == format.as_raw() && text == value) {
        Some((_, _, width)) => *width,
        None => {
            let width = largura_texto(value, format);
            if widths.len() >= 4 { widths.remove(0); }
            widths.push((format.clone(), value.to_owned(), width));
            width
        }
    };
    if full <= width || anim::reduce_motion() || !s().m.playing {
        text(dc, br, value, format, r, color);
        return;
    }
    let travel = full + 28.0;
    let duration = 1800.0 + travel as f64 / 0.028;
    let phase = (anim::now() % duration - 1800.0).max(0.0);
    let offset = (phase * 0.028) as f32;
    dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let left = r.left - offset;
    text(dc, br, value, format, rf(left, r.top, left + full + 4.0, r.bottom), color);
    if left + travel < r.right {
        text(dc, br, value, format, rf(left + travel, r.top, left + travel + full + 4.0, r.bottom), color);
    }
    dc.PopAxisAlignedClip();
}

// Keep the UI and the commands on the same timeline; do not pretend unsupported sessions can seek.
fn boring_media_length() -> (f64, bool) {
    let m = &s().m;
    if !m.has { return (0.0, false); }
    if let Some((_, len)) = simpmusic::clock(&m.aumid, None) { return (len, false); }
    if m.len.is_finite() && m.len > 1.0 && !m.range_only { return (m.len, false); }
    let catalog = metadata_media_duration(&m.title, &m.artist);
    if catalog > 1.0 { return (catalog, true); }
    let lyrics = crate::letra::duracao_faixa(&m.title, &m.artist);
    if lyrics > 1.0 { (lyrics, true) } else { (m.len.max(0.0), true) }
}
// Keep the companion's samples authoritative; extrapolate only between short polls.
#[derive(Default)]
struct PlaybackCursor {
    raw: f64,
    shown: f64,
    changed: f64,
    last: f64,
}
impl PlaybackCursor {
    fn sample(&mut self, pos: f64, now: f64, playing: bool) -> f64 {
        let dt = now - self.last;
        let delta = pos - self.raw;
        if !playing || !(0.0..=0.25).contains(&dt) || !(0.0..=0.25).contains(&delta) {
            self.shown = pos;
            self.changed = now;
        } else {
            if delta > 0.0 { self.changed = now; }
            let projected = pos + (now - self.changed).clamp(0.0, 0.12);
            let next = self.shown + dt;
            self.shown = (next + (projected - next) * (1.0 - (-dt * 16.0).exp()))
                .clamp(pos, pos + 0.12);
        }
        self.raw = pos;
        self.last = now;
        self.shown
    }
}
#[test]
fn playback_cursor_tracks_frames_and_seeks() {
    let mut c = PlaybackCursor::default();
    for frame in 0..165 {
        let t = frame as f64 / 165.0;
        let raw = 40.0 + (t / 0.06).floor() * 0.06;
        let value = c.sample(raw, 10.0 + t, true);
        assert!((value - 40.0 - t).abs() < 0.012);
    }
    assert_eq!(c.sample(5.0, 11.0, true), 5.0);
    assert_eq!(c.sample(17.0, 11.01, true), 17.0);
    assert_eq!(c.sample(17.0, 11.02, false), 17.0);
    assert!(c.sample(17.0, 11.20, true) <= 17.12);
}
fn boring_media_pos() -> f64 {
    let st = s();
    let (len, _) = boring_media_length();
    let preview = BORING_SEEK_PREVIEW.load(Ordering::Relaxed);
    if st.press_hit == HitId::Seek && preview >= 0 && len > 0.0 {
        return len * preview as f64 / 10000.0;
    }
    if st.foto.is_none() {
        if let Some((pos, duration)) = simpmusic::clock(&st.m.aumid, None) {
            static CURSOR: Global<PlaybackCursor> = Global::new(PlaybackCursor {
                raw: 0.0, shown: 0.0, changed: 0.0, last: 0.0,
            });
            return CURSOR.get().sample(pos, anim::now() * 0.001, st.m.playing).min(duration);
        }
    }
    let elapsed = if st.m.playing && st.foto.is_none() { ((anim::now() - st.m.at) / 1000.0).max(0.0) } else { 0.0 };
    let p = (st.m.pos + elapsed).max(0.0);
    if len > 0.0 { p.min(len) } else { p }
}
fn boring_seekable() -> bool {
    let st = s();
    st.m.has && (st.m.can_seek || st.foto.is_some()) && boring_media_length().0 > 1.0
}
fn boring_seek_to(pos: f64) {
    if !boring_seekable() { return; }
    let st = s();
    let len = boring_media_length().0;
    if st.foto.is_none() && simpmusic::clock(&st.m.aumid, Some(pos.max(0.0))).is_some() { return; }
    let (lo, hi) = if st.m.seek_max > st.m.seek_min && st.m.seek_min < len {
        (st.m.seek_min, st.m.seek_max.min(len))
    } else { (0.0, len) };
    st.m.pos = pos.clamp(lo, hi);
    st.m.at = anim::now();
    if st.foto.is_none() { media_cmd(5, st.m.pos); }
}
unsafe fn boring_timeline(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, x: f32, r: f32, y: f32, tint: Cor) {
    if r - x < 12.0 { return; }
    let st = s();
    let f = fonts();
    let (len, estimated) = boring_media_length();
    let pos = boring_media_pos();
    let active = boring_seekable();
    let track = rf(x, y - 2.5, r, y + 2.5);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.18)));
    dc.FillRoundedRectangle(&comum::rr(track, 2.5, 2.5), br);
    if st.m.has && len > 1.0 {
        let k = x + (r - x) * (pos / len).clamp(0.0, 1.0) as f32;
        br.SetColor(&tinta(&if active { WHITE } else { GRAY }));
        if k > x { dc.FillRoundedRectangle(&comum::rr(rf(x, track.top, k, track.bottom), 2.5, 2.5), br); }
        if active {
            dc.FillEllipse(&ell(pt(k, y), if hover(HitId::Seek, 0) || st.press_hit == HitId::Seek { 5.5 } else { 4.5 }, if hover(HitId::Seek, 0) || st.press_hit == HitId::Seek { 5.5 } else { 4.5 }), br);
            add_hit(HitId::Seek, rf(x, y - 12.0, r, y + 10.0), 0);
        }
    }
    let current = if st.m.has { format!("{}{}", if st.m.position_estimated { "~" } else { "" }, clock_floor(pos)) } else { "--:--".into() };
    let range_only = st.m.range_only && metadata_media_duration(&st.m.title, &st.m.artist) <= 1.0 && crate::letra::duracao_faixa(&st.m.title, &st.m.artist) <= 1.0;
    let duration = if len > 1.0 { format!("{}{}", if range_only { "≥" } else if estimated { "~" } else { "" }, clock_floor(len)) } else { "--:--".into() };
    text(dc, br, &current, &f.small, rf(x, y + 9.0, x + 64.0, y + 23.0), tint);
    text(dc, br, &duration, &f.small_r, rf(r - 64.0, y + 9.0, r, y + 23.0), tint);
}
// Ambient motion is independent of track time and of any incidental repaints.
#[derive(Default)]
struct WaveClock {
    last_ms: Option<f64>,
    elapsed: f64,
}
impl WaveClock {
    fn sample(&mut self, now: f64, running: bool) -> f64 {
        if running {
            if let Some(last) = self.last_ms {
                // A late frame must not teleport the gradient across the card.
                self.elapsed += (now - last).clamp(0.0, 34.0) * 0.001;
            }
            self.last_ms = Some(now);
        } else {
            self.last_ms = None;
        }
        self.elapsed
    }
}

#[test]
fn card_waves_do_not_jump_on_repaint_or_resume() {
    let mut clock = WaveClock::default();
    let start = 1_000_000_000.0;
    for frame in 0..=165 {
        let t = clock.sample(start + frame as f64 * 1000.0 / 165.0, true);
        assert!((t - frame as f64 / 165.0).abs() < 0.000001);
    }
    let frozen = clock.sample(start + 1500.0, false);
    assert_eq!(clock.sample(start + 50000.0, true), frozen);
    assert!((clock.sample(start + 52000.0, true) - frozen - 0.034).abs() < 1e-6);
}

struct BoringMusicWaves {
    context: ID2D1DeviceContext,
    size: [f32; 2],
    color: [f32; 3],
    mask: Option<ID2D1Geometry>,
    brushes: [Option<ID2D1RadialGradientBrush>; 3],
}

// Below one 8-bit channel step after compositing at the maximum brush opacity.
fn wave_tint_changed(old: [f32; 3], new: [f32; 3]) -> bool {
    old.into_iter().zip(new).any(|(a, b)| (a - b).abs() >= 1.0 / 96.0)
}

fn wheel_ticks(remainder: &mut i32, delta: i16) -> i32 {
    *remainder += i32::from(delta);
    let ticks = *remainder / 120;
    *remainder %= 120;
    ticks
}

#[test]
fn notch_wheel_preserves_precision_and_direction() {
    let mut rest = 0;
    for delta in [30, 30, 30] { assert_eq!(wheel_ticks(&mut rest, delta), 0); }
    assert_eq!(wheel_ticks(&mut rest, 30), 1);
    assert_eq!(wheel_ticks(&mut rest, -270), -2);
    assert_eq!(wheel_ticks(&mut rest, 30), 0);
    assert_eq!(rest, 0);
}

#[test]
fn notch_wave_transition_limits_resource_churn() {
    for hz in [60, 120, 144, 240] {
        let mut last = [0.0; 3];
        let mut changes = 0;
        for i in 1..=hz * 4 {
            let v = 1.0 - (-(i as f32) / (hz as f32 * 0.6)).exp();
            let next = [v, v * 0.5, 0.0];
            if wave_tint_changed(last, next) { last = next; changes += 1; }
            assert!((v - last[0]).abs() * 0.29 < 1.0 / 255.0);
        }
        eprintln!("{hz} Hz, 4s: {changes} tint refreshes over {} frames", hz * 4);
        assert!(changes <= 96);
    }
}

unsafe fn boring_music_waves(dc: &ID2D1DeviceContext, b: RectF) {
    let st = s();
    if !st.m.has { return; }
    let c = cor_da_capa_suave();
    let size = [b.right - b.left, b.bottom - b.top];
    let color = [c.r, c.g, c.b];
    let (w, h) = (size[0].max(1.0), size[1].max(1.0));
    let (rx, ry) = (w * 0.58, h * 0.7);

    // Keep one resource set for the home card and another for the music detail view.
    static CACHE: Global<[Option<BoringMusicWaves>; 2]> = Global::new([None, None]);
    let slot = &mut CACHE.get()[usize::from(st.hub_music)];
    if !slot.as_ref().is_some_and(|waves| waves.context.as_raw() == dc.as_raw() && waves.size == size) {
        let mask = ui::d2d().CreateRoundedRectangleGeometry(&comum::rr(rf(0.0, 0.0, size[0], size[1]), 16.0, 16.0))
            .and_then(|mask| mask.cast()).ok();
        *slot = Some(BoringMusicWaves { context: dc.clone(), size, color, mask, brushes: [None, None, None] });
    }
    let Some(waves) = slot.as_mut() else { return };
    if waves.brushes[0].is_none() || wave_tint_changed(waves.color, color) {
        let rt = dc.cast::<ID2D1RenderTarget>().ok();
        waves.color = color;
        waves.brushes = std::array::from_fn(|i| {
            let k = if i == 1 { 0.6 } else { 1.0 };
            let a = if i == 1 { 0.29 } else { 0.20 };
            let stops = [(0.0, col(c.r * k, c.g * k, c.b * k, a)), (1.0, col(c.r * k, c.g * k, c.b * k, 0.0))];
            radial(rt.as_ref()?, &stops, pt(0.0, 0.0), pt(0.0, 0.0), rx, ry)
        });
    }
    static CLOCKS: Global<[WaveClock; 2]> = Global::new([
        WaveClock { last_ms: None, elapsed: 0.0 },
        WaveClock { last_ms: None, elapsed: 0.0 },
    ]);
    let clock = &mut CLOCKS.get()[usize::from(st.hub_music)];
    let t = clock.sample(anim::now(), st.foto.is_none() && expanded_music_frames() && px_fundo_animado());
    if let Some(mask) = &waves.mask {
        layer_op_with_transform(dc, 1.0, Some(mask.clone()), None, b, mat::trans(b.left, b.top));
    }
    dc.PushAxisAlignedClip(&b, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (i, brush) in waves.brushes.iter().enumerate() {
        let Some(brush) = brush else { continue };
        let phase = i as f64 * std::f64::consts::TAU / 3.0 + t * (0.18 + i as f64 * 0.04);
        let x = b.left + w * (0.5 + 0.34 * phase.sin() as f32);
        let y = b.top + h * (0.5 + 0.26 * (phase * 0.7).cos() as f32);
        let center = pt(x, y);
        brush.SetCenter(center);
        draw_radial_spot(dc, brush, center, rx, ry);
    }
    dc.PopAxisAlignedClip();
    if waves.mask.is_some() { dc.PopLayer(); }
}
#[derive(Clone)]
struct LyricInk {
    context: usize,
    line: String,
    width: f32,
    blur: ID2D1Effect,
    last: (f32, f32),
    opacity: ID2D1Effect,
}
unsafe fn draw_lyric_ink(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, line: &str, tf: &IDWriteTextFormat, r: RectF, alpha: f32, sigma: f32) {
    static CACHE: Global<Vec<LyricInk>> = Global::new(Vec::new());
    let width = r.right - r.left;
    let context = dc.as_raw() as usize;
    let cache = CACHE.get();
    let entry = cache.iter().position(|entry| entry.context == context && entry.line == line && entry.width == width);
    let entry = entry.or_else(|| {
        // A separate render target keeps the active panel's transforms and clip stack intact.
        let surface = dc.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width, height: r.bottom - r.top }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
        let ink = surface.CreateSolidColorBrush(&WHITE, None).ok()?;
        surface.BeginDraw();
        surface.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
        surface.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        surface.DrawText(&w(line), tf, &rf(0.0, 0.0, width, r.bottom - r.top), &ink, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        surface.EndDraw(None, None).ok()?;
        let bitmap = surface.GetBitmap().ok()?;
        let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?;
        blur.SetInput(0, &bitmap, true);
        let opacity = dc.CreateEffect(&CLSID_D2D1Opacity).ok()?;
        opacity.SetInput(0, &blur.GetOutput().ok()?, true);
        // Retain the filtered texture across frames until its radius changes.
        let _ = blur.SetValue(D2D1_PROPERTY_CACHED.0 as u32, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_le_bytes());
        let entry = LyricInk { context, line: line.into(), width, blur, opacity, last: (-1.0, -1.0) };
        if cache.len() >= 16 { cache.remove(0); }
        cache.push(entry);
        Some(cache.len() - 1)
    });
    if let Some(index) = entry {
        let entry = &mut cache[index];
        if entry.last.0 != sigma {
            let _ = entry.blur.SetValue(0, D2D1_PROPERTY_TYPE_FLOAT, &sigma.to_le_bytes());
        }
        if entry.last.1 != alpha {
            let _ = entry.opacity.SetValue(0, D2D1_PROPERTY_TYPE_FLOAT, &alpha.to_le_bytes());
        }
        entry.last = (sigma, alpha);
        if let Ok(image) = entry.opacity.GetOutput() {
            dc.DrawImage(&image, Some(&pt(r.left, r.top)), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        }
    } else { text(dc, br, line, tf, r, col(1.0, 1.0, 1.0, alpha)); }
}
// Enhanced LRC uses absolute times. DirectWrite indexes UTF-16 code units.
fn split_word_times(raw: String) -> (String, Vec<(f64, u32)>) {
    if !raw.contains('<') { return (raw, Vec::new()); }
    let mut text = String::with_capacity(raw.len());
    let mut times = Vec::new();
    let mut units = 0;
    let mut rest = raw.as_str();
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        units += rest[..i].encode_utf16().count() as u32;
        rest = &rest[i + 1..];
        let stamp = rest.split_once('>').and_then(|(tag, tail)| {
            let (m, s) = tag.split_once(':')?;
            let minutes = m.parse::<u32>().ok()?;
            let seconds = s.parse::<f64>().ok()?;
            (s.len() >= 2 && (0.0..60.0).contains(&seconds)).then_some((minutes as f64 * 60.0 + seconds, tail))
        });
        if let Some((time, tail)) = stamp {
            times.push((time, units));
            rest = tail;
        } else {
            text.push('<');
            units += 1;
        }
    }
    text.push_str(rest);
    if times.windows(2).any(|w| w[0].0 > w[1].0) { times.clear(); }
    (text, times)
}

fn lyric_cursor(times: &[(f64, u32)], pos: f64, end: f64, units: u32, fallback: f32) -> f32 {
    if times.is_empty() { return fallback * units as f32; }
    let i = times.partition_point(|v| v.0 <= pos);
    if i == 0 { return 0.0; }
    let (start, from) = times[i - 1];
    let (stop, to) = times.get(i).copied().unwrap_or((end.min(start + 1.15), units));
    let fraction = ((pos - start) / (stop - start).max(0.01)).clamp(0.0, 1.0);
    from as f32 + (to - from) as f32 * fraction as f32
}

#[test]
fn enhanced_lyrics_keep_text_and_utf16_positions() {
    let (line, times) = split_word_times("<00:06.84>Hi <00:07.08>you <3".into());
    assert_eq!(line, "Hi you <3");
    assert_eq!(times.len(), 2);
    assert_eq!(times[1].1, 3);
    assert_eq!(lyric_cursor(&times, 7.08, 8.0, 9, 0.0), 3.0);
    assert_eq!(lyric_cursor(&[], 0.0, 1.0, 10, 0.5), 5.0);
}

unsafe fn boring_lyrics(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let pos = boring_media_pos();
    let lines = if st.foto.is_some() {
        vec![(66.0, "Example line fading away".into(), -1), (73.0, "The current line stays clear".into(), 0), (79.0, "The next line drifts into view".into(), 1), (86.0, "A final example line".into(), 2)]
    } else {
        let native = simpmusic::lyric_window(&st.m.title, &st.m.artist, pos);
        if native.is_empty() { crate::letra::janela(&st.m.title, &st.m.artist, pos) } else { native }
    };
    if lines.is_empty() {
        text(dc, br, &tr("No synchronized lyrics available"), &fonts().small_c, b, GRAY);
        return;
    }
    mark_menu_status(STATUS_LYRICS);
    // Estimate a final word's duration only when the source has no closing cue.
    // Keep an instrumental break separate from the last sung syllable.
    type CueWindow = (Vec<(f64, String, i32)>, Vec<(f64, String, Vec<(f64, u32)>)>);
    static CUES: Global<CueWindow> = Global::new((Vec::new(), Vec::new()));
    let (source, expanded) = CUES.get();
    if *source != lines {
        expanded.clear();
        for (i, (time, raw, _)) in lines.iter().enumerate() {
            let (line, times) = split_word_times(raw.clone());
            let next = lines.get(i + 1).map(|v| v.0);
            let last = times.last().copied();
            let gap = match (last, next) {
                (Some((at, index)), Some(stop)) if times.len() > 1 => {
                    let finish = if index == line.encode_utf16().count() as u32 { at } else { at + 1.15 };
                    (stop - finish >= 2.5).then_some((finish, stop))
                }
                _ => None,
            };
            expanded.push((*time, line, times));
            if let Some((finish, stop)) = gap {
                let start = (stop - 2.4).max(finish);
                expanded.push((start, "• • •".into(), Vec::new()));
            }
        }
        *source = lines;
    }
    let active = expanded.partition_point(|v| v.0 <= pos).saturating_sub(1);
    let current_at = expanded[active].0;
    let phase = if anim::reduce_motion() || !st.m.playing { 1.0 } else { ((pos - current_at) / 0.45).clamp(0.0, 1.0) as f32 };
    let phase = anim::ease_out(phase);
    static LYRIC_FORMAT: Global<Option<IDWriteTextFormat>> = Global::new(None);
    let tf = LYRIC_FORMAT.get().get_or_insert_with(|| {
        let tf = fmt(20.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
        let _ = comum::cjk::quebrar(&tf, DWRITE_WORD_WRAPPING_WRAP);
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let _ = tf.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_NONE, delimiter: 0, delimiterCount: 0 }, None);
        tf
    });
    let width = (b.right - b.left - 12.0).max(1.0);
    // Keep wrapping identical for the dim base, the moving highlight and the blur.
    static SHAPES: Global<Vec<(String, f32, IDWriteTextLayout, f32)>> = Global::new(Vec::new());
    let shapes = SHAPES.get();
    let mut rows = Vec::new();
    for (i, (time, line, times)) in expanded.iter().enumerate() {
        let offset = i as i32 - active as i32;
        if offset < -1 { continue; }
        if line.is_empty() { continue; }
        let cached = shapes.iter().find(|e| e.0 == *line && e.1 == width);
        let (layout, height) = if let Some(e) = cached {
            (e.2.clone(), e.3)
        } else {
            let Ok(layout) = ui::dw().CreateTextLayout(&w(&line), &*tf, width, 4096.0) else { continue };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_err() { continue; }
            let height = metrics.height.ceil() + 3.0;
            if shapes.len() >= 24 { shapes.clear(); }
            shapes.push((line.clone(), width, layout.clone(), height));
            (layout, height)
        };
        rows.push((*time, line, offset, layout, height, times));
    }
    let previous = rows.iter().find(|r| r.2 == -1).map_or(0.0, |r| r.4 + 34.0);
    let end = rows.iter().find(|r| r.0 > current_at && r.2 > 0).map_or(current_at + 4.0, |r| r.0);
    let progress = ((pos - current_at) / (end - current_at).max(0.01)).clamp(0.0, 1.0) as f32;
    let mut top = b.top + 26.0 - phase * previous;
    dc.PushAxisAlignedClip(&b, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let can_jump = boring_seekable();
    for (time, line, offset, layout, height, times) in rows {
        if top >= b.bottom { break; }
        let rr = rf(b.left + 6.0, top, b.right - 6.0, top + height);
        top += height + 34.0;
        if rr.bottom <= b.top { continue; }
        let stamp = (time * 1000.0).round() as i32;
        let interactive = can_jump && time.is_finite() && time >= 0.0;
        if interactive { add_hit(HitId::LyricJump, clip_hit_rect(rr, b), stamp); }
        let hovered = interactive && hover(HitId::LyricJump, stamp);
        if offset != 0 {
            let distance = if offset < 0 { phase } else { offset as f32 + 1.0 - phase };
            let alpha = if hovered { 1.0 } else { 0.95 * (-1.15 * distance).exp() };
            let sigma = if hovered || anim::reduce_motion() { 0.0 } else { (1.35 * distance).min(5.0) };
            draw_lyric_ink(dc, br, &line, tf, rr, alpha, sigma);
            continue;
        }
        let origin = pt(rr.left, rr.top);
        br.SetColor(&col(1.0, 1.0, 1.0, if hovered || anim::reduce_motion() { 1.0 } else { 0.37 }));
        dc.DrawTextLayout(origin, &layout, br, D2D1_DRAW_TEXT_OPTIONS_NONE);
        if anim::reduce_motion() || hovered {
            draw_lyric_ink(dc, br, line, tf, rr, 0.68, 3.2);
            continue;
        }
        // Fall back to line timing only for tracks without word cues.
        let units = line.encode_utf16().count() as u32;
        let at = lyric_cursor(&times, pos, end, units, progress);
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        let (mut x, mut y) = (0.0, 0.0);
        if layout.HitTestTextPosition((at as u32).min(units.saturating_sub(1)), false, &mut x, &mut y, &mut hit).is_err() { continue; }
        let fraction = ((at - hit.textPosition as f32) / hit.length.max(1) as f32).clamp(0.0, 1.0);
        let edge = rr.left + hit.left + hit.width * fraction;
        // A single cached white halo follows the sung prefix, including completed rows.
        let pad = 7.0;
        for glow in [
            rf(rr.left - pad, rr.top - pad, rr.right + pad, rr.top + hit.top),
            rf(rr.left - pad, if hit.top == 0.0 { rr.top - pad } else { rr.top + hit.top },
                edge + 2.0, rr.top + hit.top + hit.height + pad),
        ] {
            if glow.bottom <= glow.top || (hit.top == 0.0 && glow.bottom == rr.top) { continue; }
            dc.PushAxisAlignedClip(&glow, D2D1_ANTIALIAS_MODE_ALIASED);
            draw_lyric_ink(dc, br, line, tf, rr, 0.68, 3.2);
            dc.PopAxisAlignedClip();
        }
        br.SetColor(&WHITE);
        for clip in [rf(rr.left, rr.top, rr.right, rr.top + hit.top),
                     rf(rr.left, rr.top + hit.top, edge, rr.top + hit.top + hit.height)] {
            if clip.right <= clip.left || clip.bottom <= clip.top { continue; }
            dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            dc.DrawTextLayout(origin, &layout, br, D2D1_DRAW_TEXT_OPTIONS_NONE);
            dc.PopAxisAlignedClip();
        }
    }
    dc.PopAxisAlignedClip();
}
unsafe fn draw_boring_music(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let layout = expanded_layout();
    let viewport = rf(b.left, b.top, b.right, b.top + (b.bottom - b.top).min(layout.viewport_h));
    let scroll = st.panel_scroll.clamp(0.0, layout.max_scroll);
    let old = *HIT_CLIP.get();
    let hit = hit_space_rect(viewport);
    *HIT_CLIP.get() = Some(old.map(|r| clip_hit_rect(r, hit)).unwrap_or(hit));
    dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    boring_music_waves(dc, viewport);
    let l = b.left + 20.0;
    let r = b.right - 20.0;
    let y = b.top + 12.0 - scroll;
    let simpmusic = st.m.has && st.m.aumid.as_bytes().windows(b"simpmusic".len()).any(|part| part.eq_ignore_ascii_case(b"simpmusic"));
    let queue_open = simpmusic && BORING_MUSIC_QUEUE.load(Ordering::Relaxed);
    let show_lyrics = !queue_open && st.letra_on && shell::setting("ilha_media_lyrics", "1") != "0";
    let side_panel = show_lyrics || queue_open;
    let mid = if side_panel { l + (r - l) * 0.44 } else { r };
    let art_side = if side_panel { 100.0 } else { 154.0 };
    let art = if side_panel { rf(l, y, l + art_side, y + art_side) } else { rf(l, y + 8.0, l + art_side, y + 8.0 + art_side) };
    draw_art(dc, br, art, 15.0);
    let x = if side_panel { l } else { art.right + 20.0 };
    let ty = if side_panel { art.bottom + 6.0 } else { y + 12.0 };
    let tint = clarear(cor_da_capa_suave(), 0.72);
    boring_marquee(dc, br, &st.m.title, &fonte_painel(18.0, DWRITE_FONT_WEIGHT_BOLD), rf(x, ty, mid, ty + 25.0), WHITE);
    boring_marquee(dc, br, &st.m.artist, &f.sub, rf(x, ty + 25.0, mid, ty + 43.0), tint);
    boring_timeline(dc, br, x + 4.0, mid - 5.0, ty + 55.0, tint);
    let cx = (x + mid) / 2.0;
    let cy = ty + 99.0;
    let gap = ((mid - x - 24.0) / 4.0).clamp(24.0, 42.0);
    for (id, icon, offset, enabled) in [
        (HitId::Embaralha, "shuffle", -2.0, st.m.can_shuffle),
        (HitId::Prev, "backward.fill", -1.0, st.m.has),
        (HitId::Play, if st.m.playing { "pause.fill" } else { "play.fill" }, 0.0, st.m.has),
        (HitId::Next, "forward.fill", 1.0, st.m.has),
        (HitId::Repete, if st.m.repeat == 1 { "repeat.1" } else { "repeat" }, 2.0, st.m.can_repeat),
    ] {
        let bx = cx + offset * gap;
        let size = if id == HitId::Play { 26.0 } else { 17.0 };
        let selected = id == HitId::Embaralha && st.m.shuffle || id == HitId::Repete && st.m.repeat != 0;
        sym(dc, br, icon, around(bx, cy, size, size), if !enabled { GRAY2 } else if selected || hover(id, 0) { tint } else { WHITE });
        if enabled { add_hit(id, around(bx, cy, gap, 32.0), 0); }
    }
    let mut utility = Vec::new();
    if shell::setting("ilha_media_skip", "1") != "0" && boring_seekable() { utility.push((HitId::BoringMediaSkip, "gobackward.15", -15)); }
    if shell::setting("ilha_media_lyrics", "1") != "0" { utility.push((HitId::Shuf, "captions.bubble.fill", 0)); }
    if shell::setting("ilha_media_volume", "1") != "0" { utility.push((HitId::BoringMediaVolume, "speaker.wave.2.fill", 0)); }
    if shell::setting("ilha_media_output", "1") != "0" { utility.push((HitId::Out, "airplay.audio", 0)); }
    if simpmusic { utility.push((HitId::BoringMusicQueue, "music.note.list", 0)); }
    if shell::setting("ilha_media_skip", "1") != "0" && boring_seekable() { utility.push((HitId::BoringMediaSkip, "goforward.15", 15)); }
    let center = utility.len().saturating_sub(1) as f32 / 2.0;
    for (i, (id, icon, arg)) in utility.into_iter().enumerate() {
        let bx = cx + (i as f32 - center) * gap;
        let selected = id == HitId::Shuf && show_lyrics || id == HitId::BoringMusicQueue && queue_open;
        sym(dc, br, icon, around(bx, cy + 40.0, 16.0, 16.0), if selected || hover(id, arg) { tint } else { WHITE });
        add_hit(id, around(bx, cy + 40.0, gap, 28.0), arg);
    }
    if show_lyrics {
        boring_lyrics(dc, br, rf(mid + 19.0, y + 2.0, r, y + 284.0));
    }
    if queue_open {
        let drawn = BORING_DRAWN_MUSIC_QUEUE.get();
        *drawn = simpmusic::saved_queue_after_current(&st.m.title, &st.m.artist);
        let queue = drawn.as_deref().unwrap_or_default();
        let left = mid + 19.0;
        text(dc, br, &notch_text("Fila salva do SimpMusic", "SimpMusic saved queue", "Cola guardada de SimpMusic"), &f.sub, rf(left, y + 6.0, r, y + 30.0), WHITE);
        if queue.is_empty() {
            text(dc, br, &notch_text("Nenhuma próxima faixa salva", "No saved upcoming tracks", "No hay próximas canciones guardadas"), &f.small, rf(left, y + 45.0, r, y + 100.0), GRAY);
        }
        for (index, track) in queue.iter().enumerate() {
            let top = y + 40.0 + index as f32 * 34.0;
            let row = rf(left, top, r, top + 28.0);
            let arg = index as i32;
            let hot = st.hover_hit == HitId::BoringQueueTrack && st.hover_arg == arg;
            if hot {
                br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.10)));
                dc.FillRoundedRectangle(&comum::rr(row, 6.0, 6.0), br);
            }
            text(dc, br, &format!("{}  {}", index + 1, track.title), &f.sub, row, if index == 0 || hot { WHITE } else { GRAY });
            add_hit(HitId::BoringQueueTrack, row, arg);
        }
    }
    if shell::setting("ilha_media_volume", "1") != "0" {
        app_vol_le();
        let volume = av();
        let player_volume = volume.tem && !volume.geral;
        let top = cy + 74.0;
        let muted = volume.mudo;
        sym(dc, br, if muted { "speaker.slash.fill" } else { "speaker.wave.2.fill" }, around(x + 7.0, top, 14.0, 14.0), GRAY);
        if player_volume { add_hit(HitId::AppMute, rf(x - 5.0, top - 12.0, x + 20.0, top + 12.0), 0); }
        let track = rf(x + 28.0, top - 2.0, mid - 5.0, top + 2.0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.18)));
        dc.FillRoundedRectangle(&comum::rr(track, 2.0, 2.0), br);
        let fraction = if muted { 0.0 } else { volume.v.clamp(0.0, 1.0) };
        br.SetColor(&tinta(&if player_volume { tint } else { GRAY2 }));
        dc.FillRoundedRectangle(&comum::rr(rf(track.left, track.top, track.left + (track.right - track.left) * fraction, track.bottom), 2.0, 2.0), br);
        if player_volume { add_hit(HitId::AppVol, rf(track.left, top - 10.0, track.right, top + 10.0), 0); }
    }
    dc.PopAxisAlignedClip();
    *HIT_CLIP.get() = old;
}
static BORING_MUSIC_QUEUE: AtomicBool = AtomicBool::new(false);
static BORING_DRAWN_MUSIC_QUEUE: Global<Option<Arc<[simpmusic::SimpItem]>>> = Global::new(None);

unsafe fn draw_boring_home(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let layout = expanded_layout();
    let viewport = rf(b.left, b.top, b.right, b.top + (b.bottom - b.top).min(layout.viewport_h).max(0.0));
    let scroll = st.panel_scroll.clamp(0.0, layout.max_scroll);
    st.panel_scroll = scroll;
    let old_clip = *HIT_CLIP.get();
    let hit = hit_space_rect(viewport);
    *HIT_CLIP.get() = Some(old_clip.map(|old| clip_hit_rect(old, hit)).unwrap_or(hit));
    dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let l = b.left + 12.0;
    let full_r = b.right - 12.0;
    let mirror = ilha_mirror::active();
    // sem largura para as três colunas, a câmera fica no lugar da agenda
    let lado_a_lado = boring_larg().1 > 0.0;
    let calendar_right = full_r - if mirror { boring_larg().1 } else { 0.0 };
    let calendar_left = calendar_right - 215.0;
    let r = calendar_left - 15.0;
    let y = b.top + 12.0 - scroll;
    let folga = boring_home_folga();
    let (lado, desce) = boring_home_capa(folga);
    add_hit(HitId::Painel, rf(l, y, r, y + 133.0 + folga), HUB_MUSIC_ARG);
    let art = rf(l + 5.0, y + 5.0 + desce, l + 5.0 + lado, y + 5.0 + desce + lado);
    boring_music_waves(dc, rf(l, y, r, y + 133.0 + folga));
    if !boring_art_morph_active() { draw_art(dc, br, art, 13.0); }
    if st.m.has { add_hit(HitId::Art, art, 0); }
    let x = l + lado + 20.0;
    // os textos e controles ficam no meio da altura que sobra
    let my = y + folga / 2.0;
    let title = if st.m.has { st.m.title.clone() } else { tr("Nada tocando") };
    let tint = if st.m.has { clarear(cor_da_capa_suave(), 0.6) } else { GRAY };
    boring_marquee(dc, br, &title, &fonte_painel(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, my + 5.0, r, my + 23.0), WHITE);
    boring_marquee(dc, br, &st.m.artist, &fonte_painel(13.0, DWRITE_FONT_WEIGHT_NORMAL), rf(x, my + 23.0, r, my + 41.0), tint);
    boring_timeline(dc, br, x, r, my + 48.0, tint);
    let cx = (x + r) / 2.0;
    let cy = my + 88.0;
    let controls = [
        (HitId::Embaralha, "shuffle", -2.0, st.m.has && st.m.can_shuffle, 0),
        (HitId::Prev, "backward.fill", -1.0, st.m.has, 0),
        (HitId::Play, if st.m.playing { "pause.fill" } else { "play.fill" }, 0.0, st.m.has, 0),
        (HitId::Next, "forward.fill", 1.0, st.m.has, 0),
        (HitId::Repete, if st.m.repeat == 1 { "repeat.1" } else { "repeat" }, 2.0, st.m.has && st.m.can_repeat, 0),
    ];
    let gap = ((r - x - 24.0) / 4.0).clamp(22.0, 36.0);
    for (id, icon, offset, enabled, arg) in controls {
        let bx = cx + offset * gap;
        let size = if id == HitId::Play { 22.0 } else { 16.0 };
        let active = (id == HitId::Embaralha && st.m.shuffle) || (id == HitId::Repete && st.m.repeat != 0);
        let c = if !enabled { GRAY2 } else if active { RED } else if hover(id, arg) { tint } else { WHITE };
        sym(dc, br, icon, around(bx, cy, size, size), c);
        if enabled { add_hit(id, around(bx, cy, gap.min(30.0), 28.0), arg); }
    }
    let utility_y = my + 116.0;
    let seekable = boring_seekable();
    let utility = [
        (HitId::BoringMediaSkip, "gobackward.15", "ilha_media_skip", seekable, -15),
        (HitId::BoringMediaVolume, "speaker.wave.2.fill", "ilha_media_volume", true, 0),
        (HitId::Out, "airplay.audio", "ilha_media_output", true, 0),
        (HitId::BoringMediaSkip, "goforward.15", "ilha_media_skip", seekable, 15),
    ].map(|item| (shell::setting(item.2, "1") != "0").then_some(item));
    let center = utility.iter().flatten().count().saturating_sub(1) as f32 / 2.0;
    for (index, (id, icon, _, enabled, arg)) in utility.into_iter().flatten().enumerate() {
        let bx = cx + (index as f32 - center) * gap;
        let c = if !enabled { GRAY2 } else if id == HitId::Shuf && st.letra_on { tint } else if hover(id, arg) { WHITE } else { GRAY };
        sym(dc, br, icon, around(bx, utility_y, 14.0, 14.0), c);
        if enabled { add_hit(id, around(bx, utility_y, gap.min(30.0), 24.0), arg); }
    }
    if !mirror || lado_a_lado { draw_boring_calendar(dc, br, rf(calendar_left, y, calendar_right, y + 120.0 + folga)); }
    if mirror { draw_boring_mirror(dc, br, rf(if lado_a_lado { calendar_right + 15.0 } else { calendar_left }, y, full_r, y + 120.0 + folga)); }
    let devices = boring_battery_tiles();
    let mut base_y = b.top + boring_home_base_h() + folga - scroll;
    if BORING_BATTERY_DETAILS.load(Ordering::Relaxed) && st.has_battery {
        let card = rf(l, base_y, full_r, base_y + BORING_BATTERY_CARD_H);
        hub_card(dc, br, card, false);
        let mut ps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 {
            let charging = ps.BatteryFlag & 8 != 0;
            let on_ac = ps.ACLineStatus == 1;
            let status = if charging { "Charging" } else if on_ac { "Connected to power" } else { "On battery" };
            let mut description = tr(status);
            if ps.SystemStatusFlag == 1 { description.push_str(" · Energy saver"); }
            if !on_ac && ps.BatteryLifeTime != u32::MAX {
                let minutes = ps.BatteryLifeTime / 60;
                description.push_str(&format!(" · {}h {:02}m", minutes / 60, minutes % 60));
            }
            let report = if st.foto.is_none() { boring_power_report() } else { BoringPowerReport::default() };
            let mut telemetry = Vec::new();
            if let Some(rate) = report.rate {
                telemetry.push(format!("{:+.1} W", rate as f64 / 1000.0));
            }
            if let (Some(full), Some(design)) = (report.full, report.design) {
                telemetry.push(format!("{}: {:.0}%", tr("Battery health"), full as f64 * 100.0 / design as f64));
            }
            if charging {
                if let (Some(full), Some(remaining), Some(rate)) = (report.full, report.remaining, report.rate) {
                    if rate > 0 && full > remaining {
                        let minutes = (60.0 * (full - remaining) as f64 / rate as f64).round() as i64;
                        if (1..=1440).contains(&minutes) {
                            telemetry.push(format!("~{}h {:02}m {}", minutes / 60, minutes % 60, tr("until full")));
                        }
                    }
                }
            }
            let telemetry = if telemetry.is_empty() { tr("Battery details unavailable") } else { telemetry.join(" · ") };
            text(dc, br, &telemetry, &f.small, rf(l + 12.0, base_y + 44.0, full_r - 12.0, base_y + 64.0), GRAY);
            text(dc, br, &tr("Bateria"), &fonte_painel(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(l + 12.0, base_y + 6.0, full_r - 85.0, base_y + 24.0), WHITE);
            text(dc, br, &format!("{}%", ps.BatteryLifePercent), &f.small_r, rf(full_r - 80.0, base_y + 6.0, full_r - 12.0, base_y + 24.0), WHITE);
            text(dc, br, &description, &f.small, rf(l + 12.0, base_y + 25.0, full_r - 12.0, base_y + 43.0), GRAY);
        }
        let settings = rf(l + 12.0, base_y + 68.0, full_r - 12.0, base_y + 90.0);
        text(dc, br, &tr("Battery settings"), &f.small, settings, WHITE);
        add_hit(HitId::BoringBatterySettings, settings, 0);
        base_y += BORING_BATTERY_CARD_H + 10.0;
    }
    let cell = (full_r - l) / 4.0;
    for (i, d) in devices.iter().enumerate() {
        let x = l + (i % 4) as f32 * cell + 18.0;
        let cy = base_y + (i / 4) as f32 * 46.0 + 17.0;
        if cy + 14.0 < viewport.top || cy - 14.0 > viewport.bottom { continue; }
        let center = pt(x, cy);
        if let Some(right) = d.right_level {
            let left_angle = std::f32::consts::FRAC_PI_2 + 0.09;
            let right_angle = -std::f32::consts::FRAC_PI_2 + 0.09;
            for (angle, level) in [(left_angle, d.level), (right_angle, right)] {
                boring_half_ring(dc, br, center, angle, 1.0, col(1.0, 1.0, 1.0, 0.20));
                boring_half_ring(dc, br, center, angle, level as f32 / 100.0, if level <= 20 { RED } else { GREEN });
            }
        } else { draw_boring_device_ring(dc, br, center, d.level); }
        if d.ear != 0 { boring_ear_icon(dc, br, center, d.ear); }
        else if let Some(icon) = d.icon { sym(dc, br, icon, around(x, cy, 12.0, 12.0), WHITE); }
        text(dc, br, &d.name, &f.small, rf(x + 19.0, cy - 13.0, x + cell - 22.0, cy + 1.0), WHITE);
        let value = if let Some(right) = d.right_level { format!("L {}% · R {}%", d.level, right) } else if d.part.is_empty() { format!("{}%", d.level) } else { format!("{} · {}%", d.part, d.level) };
        text(dc, br, &value, &f.small, rf(x + 19.0, cy + 1.0, x + cell - 22.0, cy + 15.0), GRAY);
    }
    dc.PopAxisAlignedClip();
    *HIT_CLIP.get() = old_clip;
}

unsafe fn hub_card(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, hot: bool) {
    let bg = if hot { col(1.0, 1.0, 1.0, 0.095) } else { col(1.0, 1.0, 1.0, 0.052) };
    let bd = if hot { col(1.0, 1.0, 1.0, 0.19) } else { col(1.0, 1.0, 1.0, 0.09) };
    br.SetColor(&tinta(&bg));
    let rad = 14f32.min((r.bottom - r.top) / 2.0);
    dc.FillRoundedRectangle(&comum::rr(r, rad, rad), br);
    br.SetColor(&tinta(&bd));
    dc.DrawRoundedRectangle(&comum::rr(rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rad - 0.5, rad - 0.5), br, 0.9, None);
}

unsafe fn draw_hub(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, t: f64) {
    let st = s();
    let f = fonts();
    let layout = hub_layout();
    let panel_scroll = st.panel_scroll.clamp(0.0, layout.max_scroll);
    st.panel_scroll = panel_scroll;
    let visible_h = (b.bottom - b.top).max(0.0).min(layout.viewport_h);
    let viewport = rf(b.left, b.top, b.right, b.top + visible_h);
    let old_clip = *HIT_CLIP.get();
    let viewport_hit = hit_space_rect(viewport);
    *HIT_CLIP.get() = Some(old_clip.map(|old| clip_hit_rect(old, viewport_hit)).unwrap_or(viewport_hit));
    dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    draw_manchas(dc, rf(viewport.left, viewport.top - 8.0, viewport.right, viewport.bottom + 8.0));

    if st.hub_music {
        let bar = rf(b.left + HUB_PAD, b.top + 7.0, b.right - HUB_PAD, b.top + HUB_DETAIL_BAR_H - 2.0);
        hub_card(dc, br, rf(bar.left, bar.top, bar.left + 82.0, bar.bottom), hover(HitId::Painel, HUB_BACK_ARG));
        sym(dc, br, "chevron.left", rf(bar.left + 9.0, bar.top + 8.0, bar.left + 21.0, bar.bottom - 8.0), WHITE);
        text(dc, br, &tr("Back"), &f.small, rf(bar.left + 24.0, bar.top + 1.0, bar.right - 5.0, bar.bottom - 1.0), WHITE);
        text(dc, br, &tr("Music"), &f.sub, rf(bar.left + 96.0, bar.top + 1.0, bar.right, bar.bottom - 1.0), WHITE);
        add_hit(HitId::Painel, rf(bar.left, bar.top, bar.left + 82.0, bar.bottom), HUB_BACK_ARG);

        let body = rf(b.left + HUB_PAD, b.top + HUB_DETAIL_BAR_H - panel_scroll, b.right - HUB_PAD, b.top + HUB_DETAIL_TOTAL_H - panel_scroll);
        draw_musica_grande(dc, br, body);
    } else {
        let x0 = b.left + HUB_PAD;
        let x1 = (b.left + b.right) * 0.5 + HUB_GAP * 0.5;
        let x2 = b.right - HUB_PAD;
        let y = b.top + HUB_PAD - panel_scroll;
        let media_h = if st.m.has { 146.0 } else { 112.0 };
        let media = rf(x0, y, x1 - HUB_GAP * 0.5, y + media_h);
        hub_card(dc, br, media, hover(HitId::Painel, HUB_MUSIC_ARG));
        add_hit(HitId::Painel, media, HUB_MUSIC_ARG);
        if st.m.has {
            draw_art(dc, br, rf(media.left + 12.0, media.top + 12.0, media.left + 74.0, media.top + 74.0), 9.0);
            text(dc, br, &st.m.title, &f.sub, rf(media.left + 86.0, media.top + 12.0, media.right - 12.0, media.top + 40.0), WHITE);
            text(dc, br, &st.m.artist, &f.small, rf(media.left + 86.0, media.top + 42.0, media.right - 12.0, media.top + 65.0), col(0.75, 0.76, 0.80, 1.0));
            text(dc, br, &tr("Now playing"), &f.small, rf(media.left + 12.0, media.top + 82.0, media.right - 50.0, media.top + 101.0), col(0.72, 0.75, 0.81, 1.0));
            let cy = media.bottom - 31.0;
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if hover(HitId::Play, 0) { 0.24 } else { 0.14 })));
            dc.FillEllipse(&ell(pt(media.right - 32.0, cy), 17.0, 17.0), br);
            sym(dc, br, if st.m.playing { "pause.fill" } else { "play.fill" }, around(media.right - 32.0, cy, 12.0, 14.0), WHITE);
            add_hit(HitId::Play, around(media.right - 32.0, cy, 38.0, 38.0), 0);
        } else {
            sym(dc, br, "music.note", rf(media.left + 14.0, media.top + 14.0, media.left + 42.0, media.top + 42.0), WHITE);
            text(dc, br, &tr("Music"), &f.sub, rf(media.left + 54.0, media.top + 12.0, media.right - 12.0, media.top + 39.0), WHITE);
            text(dc, br, &tr("No media playing"), &f.small, rf(media.left + 54.0, media.top + 42.0, media.right - 12.0, media.top + 68.0), col(0.75, 0.76, 0.80, 1.0));
        }

        let stats = rf(x0, media.bottom + HUB_GAP, x1 - HUB_GAP * 0.5, media.bottom + HUB_GAP + 94.0);
        hub_card(dc, br, stats, hover(HitId::Painel, 11));
        sym(dc, br, "desktopcomputer", rf(stats.left + 14.0, stats.top + 14.0, stats.left + 34.0, stats.top + 34.0), WHITE);
        text(dc, br, &tr("My PC"), &f.sub, rf(stats.left + 42.0, stats.top + 10.0, stats.right - 12.0, stats.top + 34.0), WHITE);
        text(dc, br, &format!("CPU {:.0}% · RAM {:.0}%", st.st.cpu_now, st.st.mem_now), &f.small, rf(stats.left + 14.0, stats.top + 47.0, stats.right - 12.0, stats.bottom - 10.0), col(0.77, 0.78, 0.82, 1.0));
        add_hit(HitId::Painel, stats, 11);

        let mut ry = y;
        for (icon, title, detail, arg) in [
            ("folder.fill", "Shelf", format!("{} items", st.shelf.len()), 10),
            ("timer", "Timer", if st.t_run { clock(timer_left() / 1000.0) } else { tr("Ready") }, 8),
            ("paperclip", "Copied", format!("{} items", st.clips.len()), 9),
        ] {
            let card = rf(x1 + HUB_GAP * 0.5, ry, x2, ry + 72.0);
            hub_card(dc, br, card, hover(HitId::Painel, arg));
            sym(dc, br, icon, rf(card.left + 14.0, card.top + 14.0, card.left + 34.0, card.top + 34.0), WHITE);
            text(dc, br, &tr(title), &f.sub, rf(card.left + 44.0, card.top + 10.0, card.right - 12.0, card.top + 34.0), WHITE);
            text(dc, br, &detail, &f.small, rf(card.left + 14.0, card.top + 43.0, card.right - 12.0, card.bottom - 6.0), col(0.77, 0.78, 0.82, 1.0));
            add_hit(HitId::Painel, card, arg);
            ry += 72.0 + HUB_GAP;
        }
    }
    dc.PopAxisAlignedClip();
    *HIT_CLIP.get() = old_clip;
    let _ = t;
}

/// o corpo do painel em 660 x 400 pt (sem escala): a barra lateral e a seção escolhida
/// All notch views use the same fixed-width chrome, capsule navigation and clipped content viewport.
unsafe fn draw_boring_hud(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, cy: f32, inline: bool) {
    let st = s();
    let f = fonts();
    let (id, value, icon, name) = if st.hud == Hud::Bri {
        (HitId::BoringHudBrightness, st.bri, if st.bri > 0.5 { "sun.max.fill" } else { "sun.min" }, tr("Brilho"))
    } else {
        let v = if st.mute { 0.0 } else { st.vol };
        (HitId::BoringHudVolume, v, if v < 0.001 { "speaker.slash.fill" } else if v < 0.33 { "speaker.wave.1.fill" } else if v < 0.66 { "speaker.wave.2.fill" } else { "speaker.wave.3.fill" }, tr("Volume"))
    };
    sym(dc, br, icon, around(b.left + 17.0, cy, 17.0, 15.0), WHITE);
    if inline { text(dc, br, &name, &f.small, rf(b.left + 30.0, cy - 9.0, b.left + 105.0, cy + 9.0), WHITE); }
    let left = if inline { b.right - 113.0 } else { b.left + 31.0 };
    let right = b.right - 39.0;
    let thick = if st.press_hit == id { 8.0 } else { 5.0 };
    let track = rf(left, cy - thick / 2.0, right, cy + thick / 2.0);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.23)));
    dc.FillRoundedRectangle(&comum::rr(track, thick / 2.0, thick / 2.0), br);
    let fill = left + (right - left) * value.clamp(0.0, 1.0);
    if fill > left {
        br.SetColor(&tinta(&WHITE));
        dc.FillRoundedRectangle(&comum::rr(rf(left, track.top, fill, track.bottom), thick / 2.0, thick / 2.0), br);
    }
    text(dc, br, &format!("{}%", (value * 100.0).round() as i32), &f.small_r, rf(right + 3.0, cy - 9.0, b.right - 7.0, cy + 9.0), GRAY);
    add_hit(id, rf(left, cy - 10.0, right, cy + 10.0), 0);
}
fn boring_hud_set(id: HitId, p: Ponto) {
    let st = s();
    let Some(hit) = st.hits.iter().find(|h| h.id == id).copied() else { return; };
    let v = ((p.x - hit.r.left) / (hit.r.right - hit.r.left).max(1.0)).clamp(0.0, 1.0);
    if id == HitId::BoringHudBrightness {
        if (st.bri - v).abs() >= 0.01 { st.bri = v; central::ilha_brilho(v); }
    } else {
        if (st.vol - v).abs() >= 0.005 || st.mute {
            st.vol = v;
            st.mute = v == 0.0;
            central::ilha_volume(v);
        }
    }
    unsafe { SetTimer(st.wnd, TM_HUD, 1500, None); }
}

unsafe fn draw_boring_header(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let cy = b.top + boring_header_h() / 2.0;
    let mut x = b.left + 12.0;
    if st.hub_music && st.tab == TAB_HOME {
        let back = rf(x, cy - 13.0, x + 85.0, cy + 13.0);
        sym(dc, br, "chevron.left", around(x + 10.0, cy, 12.0, 12.0), WHITE);
        text(dc, br, &notch_text("Voltar", "Back", "Atrás"), &f.small, rf(x + 23.0, cy - 10.0, back.right, cy + 10.0), WHITE);
        add_hit(HitId::Painel, back, HUB_BACK_ARG);
        let system_hud = st.hud_on && matches!(st.hud, Hud::Vol | Hud::Bri);
        let gx = b.right - 24.0;
        let controls = if st.m.has { gx - 28.0 } else { gx };
        let title_right = controls - if system_hud { 196.0 } else { 21.0 };
        text(dc, br, &notch_text("Música", "Music", "Música"), &f.title, rf(back.right + 12.0, cy - 10.0, title_right, cy + 10.0), WHITE);
        sym(dc, br, "gearshape.fill", around(gx, cy, 14.0, 14.0), GRAY);
        add_hit(HitId::Gear, around(gx, cy, 24.0, 24.0), 0);
        if st.m.has {
            let hot = hover(HitId::BoringMusicCompact, 0);
            sym(dc, br, "chevron.compact.up", around(controls, cy, 14.0, 14.0), if hot { WHITE } else { GRAY });
            add_hit(HitId::BoringMusicCompact, around(controls, cy, 24.0, 24.0), 0);
        }
        if system_hud {
            let r = rf(controls - 182.0, cy - 13.0, controls - 16.0, cy + 13.0);
            hub_card(dc, br, r, false);
            draw_boring_hud(dc, br, r, cy, false);
        }
        return;
    }
    let system_hud = st.hud_on && matches!(st.hud, Hud::Vol | Hud::Bri);
    // as seções são as bolhas da lateral (ilha_bolhas.rs); aqui fica o nome da ativa, ou da que está sob o ponteiro
    let nome = nome_secao(if st.hover_hit == HitId::Tab { (st.hover_arg.max(0) as usize).min(TAB_N - 1) } else { st.tab });
    let nome_w = largura_texto(&nome, &f.title) + 4.0;
    text(dc, br, &nome, &f.title, rf(x + 2.0, cy - 10.0, x + 2.0 + nome_w, cy + 10.0), WHITE);
    x += nome_w + 10.0;
    let gx = b.right - 24.0;
    let gr = around(gx, cy, 24.0, 24.0);
    sym(dc, br, "gearshape.fill", around(gx, cy, 14.0, 14.0), if hover(HitId::Gear, 0) { WHITE } else { GRAY });
    add_hit(HitId::Gear, gr, 0);
    if system_hud {
        let r = rf(gx - 182.0, cy - 13.0, gx - 16.0, cy + 13.0);
        hub_card(dc, br, r, false);
        draw_boring_hud(dc, br, r, cy, false);
        return;
    }
    if st.tab == TAB_IA && ia().on {
        let mx = gx - 28.0;
        sym(dc, br, "microphone.fill", around(mx, cy, 14.0, 14.0), if hover(HitId::IaMic, 0) { WHITE } else { GRAY });
        add_hit(HitId::IaMic, around(mx, cy, 24.0, 24.0), 0);
    }
    if st.tab == TAB_HOME {
        let mx = gx - 28.0;
        sym(dc, br, "web.camera", around(mx, cy, 14.0, 14.0), if ilha_mirror::active() || hover(HitId::BoringMirror, 0) { WHITE } else { GRAY });
        add_hit(HitId::BoringMirror, around(mx, cy, 24.0, 24.0), 0);
        // manter acordado: a xícara, com o que falta ao lado
        let cx = mx - 28.0;
        let on = crate::cafeina::ligada();
        sym(dc, br, "cup.and.saucer.fill", around(cx, cy, 16.0, 15.0), if on { ORANGE } else if hover(HitId::Cafeina, 0) { WHITE } else { GRAY });
        let falta = crate::cafeina::rotulo();
        let fw = if falta.is_empty() { 0.0 } else { largura_texto(&falta, &f.small) + 4.0 };
        text(dc, br, &falta, &f.small_r, rf(cx - 13.0 - fw, cy - 9.0, cx - 12.0, cy + 9.0), ORANGE);
        add_hit(HitId::Cafeina, rf(cx - 13.0 - fw, cy - 12.0, cx + 12.0, cy + 12.0), 0);
        let left = cx - 16.0 - fw;
        if st.has_battery && (0..=100).contains(&st.bat_pct) {
            let bx = left - 24.0;
            if bx - 30.0 > x {
                mark_menu_status(STATUS_BATTERY);
                let c = if st.bat_ac || st.bat_pct == 100 { GREEN } else if st.bat_pct <= 20 { RED } else { WHITE };
                sym(dc, br, if st.bat_ac { "battery.100percent.bolt" } else { "battery.50percent" }, around(bx - 16.0, cy, 20.0, 12.0), c);
                text(dc, br, &format!("{}%", st.bat_pct), &f.small, rf(bx - 2.0, cy - 9.0, bx + 30.0, cy + 9.0), c);
                add_hit(HitId::BoringBatteryDetails, around(bx, cy, 60.0, 24.0), 0);
            }
        }
    }
}

unsafe fn draw_capture_panel(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    if CAPTURE_RECORDING.get().status > 0 {
        draw_capture_recording(dc, br, b);
        return;
    }
    let f = fonts();
    let left = b.left + 12.0;
    let right = b.right - 12.0;
    let gap = 8.0;
    let width = ((right - left - 2.0 * gap) / 3.0).max(1.0);
    for (row, title, actions) in [
        (0, notch_text("Captura de tela", "Screenshot", "Captura de pantalla"), [3, 6, 4]),

    ] {
        let y = b.top + 6.0 + row as f32 * 76.0;
        text(dc, br, &title, &f.title, rf(left, y, right, y + 22.0), WHITE);
        for (i, action) in actions.into_iter().enumerate() {
            let rect = rf(left + i as f32 * (width + gap), y + 28.0, left + i as f32 * (width + gap) + width, y + 65.0);
            let (icon, label) = match i {
                0 => ("display", notch_text("Tela", "Screen", "Pantalla")),
                1 => ("macwindow", notch_text("Janela", "Window", "Ventana")),
                _ => ("crop", notch_text("Região", "Region", "Región")),
            };
            hub_card(dc, br, rect, hover(HitId::CaptureTool, action));
            sym(dc, br, icon, around(rect.left + 20.0, (rect.top + rect.bottom) / 2.0, 17.0, 17.0), if row == 1 { RED } else { WHITE });
            text(dc, br, &label, &f.sub, rf(rect.left + 36.0, rect.top, rect.right - 8.0, rect.bottom), WHITE);
            add_hit(HitId::CaptureTool, rect, action);
        }
    }
    let ocr = rf(right - 115.0, b.top + 3.0, right, b.top + 31.0);
    text(dc, br, &notch_text("Extrair texto", "Extract text", "Extraer texto"), &f.sub, ocr,
        if hover(HitId::CaptureTool,7) { WHITE } else { ui::accent() });
    add_hit(HitId::CaptureTool,ocr,7);
    let video = rf(left, b.top + 94.0, right, b.top + 142.0);
    hub_card(dc, br, video, hover(HitId::CaptureTool, 13));
    sym(dc, br, "record.circle", around(left + 24.0, b.top + 118.0, 20.0, 20.0), RED);
    text(dc, br, &notch_text("Gravar com a Ferramenta de Captura", "Record with Snipping Tool", "Grabar con Recortes"), &f.title, rf(left+46.0,video.top,right-8.0,video.bottom),WHITE);
    add_hit(HitId::CaptureTool,video,13);
    text(dc,br,&notch_text("Selecione a área e o áudio no Windows", "Select the area and audio in Windows", "Selecciona el área y el audio en Windows"), &f.sub, rf(left,b.top+150.0,right,b.top+182.0),GRAY);
}

unsafe fn draw_capture_recording(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let recording = CAPTURE_RECORDING.get();
    let f = fonts();
    let title = match recording.status {
        1 => "Recording",
        2 => "Paused",
        3 => "Recording saved",
        4 => "Recording discarded",
        6 => "Snipping Tool",
        _ => "Could not record",
    };
    let inner = rf(b.left + 18.0, b.top + 10.0, b.right - 18.0, b.bottom - 10.0);
    hub_card(dc, br, inner, false);
    sym(dc, br, match recording.status { 1 => "record.circle", 2 => "pause.fill", 6 => "video.fill", _ => "checkmark.circle.fill" }, rf(inner.left + 12.0, inner.top + 12.0, inner.left + 34.0, inner.top + 34.0), match recording.status { 1 => RED, 2 | 6 => WHITE, _ => GREEN });
    text(dc, br, &tr(title), &f.title, rf(inner.left + 44.0, inner.top + 8.0, inner.right - 8.0, inner.top + 31.0), WHITE);
    if recording.status <= 2 {
        let elapsed_ms = recording.elapsed_ms + if recording.status == 1 { unsafe { GetTickCount64() }.saturating_sub(recording.changed_at) } else { 0 };
        let elapsed = elapsed_ms / 1000;
        text(dc, br, &format!("{}:{:02}", elapsed / 60, elapsed % 60), &f.small, rf(inner.left + 44.0, inner.top + 32.0, inner.left + 110.0, inner.bottom - 4.0), GRAY);
        for (i, (action, label, icon)) in [(17, if recording.status == 2 { "Resume" } else { "Pause" }, if recording.status == 2 { "play.fill" } else { "pause.fill" }), (16, "Stop", "stop.fill"), (18, "Discard", "xmark")].into_iter().enumerate() {
            let left = inner.right - 153.0 + i as f32 * 46.0;
            let r = rf(left, inner.top + 10.0, left + 40.0, inner.bottom - 10.0);
            hub_card(dc, br, r, hover(HitId::CaptureTool, action));
            sym(dc, br, if action == 17 && recording.status == 2 { "play.fill" } else { icon }, rf(r.left + 11.0, r.top + 7.0, r.right - 11.0, r.bottom - 7.0), if action == 16 { RED } else { WHITE });
            add_hit(HitId::CaptureTool, r, action);
            if hover(HitId::CaptureTool, action) { text(dc, br, &tr(label), &f.small, rf(r.left - 20.0, r.bottom + 1.0, r.right + 20.0, r.bottom + 18.0), GRAY); }
        }
    }
}

unsafe fn draw_boring_body(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, t: f64) {
    let st = s();
    if st.tab == TAB_HOME { if st.hub_music { draw_boring_music(dc, br, b); } else { draw_boring_home(dc, br, b); } return; }
    if st.tab == TAB_SHELF { draw_boring_shelf(dc, br, b); return; }
    let layout = expanded_layout();
    let viewport = rf(b.left, b.top, b.right, b.top + (b.bottom - b.top).min(layout.viewport_h).max(0.0));
    let old_clip = *HIT_CLIP.get();
    let hit = hit_space_rect(viewport);
    *HIT_CLIP.get() = Some(old_clip.map(|old| clip_hit_rect(old, hit)).unwrap_or(hit));
    dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let mut top = b.top + 8.0;
    if st.tab == TAB_IA {
        let selected = ia().sub;
        let mut x = b.left + 12.0;
        for (i, (_, icon, tab, sub)) in SECOES.iter().enumerate() {
            if *tab != TAB_IA || !secao_visivel(i) { continue; }
            let r = rf(x, top, x + 26.0, top + 26.0);
            if *sub == selected || hover(HitId::Painel, i as i32) { chip(dc, br, r, 13.0, if *sub == selected { 1.0 } else { 0.0 }); }
            sym(dc, br, icon, around(x + 13.0, top + 13.0, 14.0, 14.0), if *sub == selected { WHITE } else { GRAY });
            add_hit(HitId::Painel, r, i as i32);
            x += 28.0;
        }
        top += 34.0;
    }
    let scroll = if st.tab == TAB_CLIP || (st.tab == TAB_IA && ia().sub == 0 && !px().liga) { 0.0 } else { st.panel_scroll.clamp(0.0, layout.max_scroll) };
    st.panel_scroll = scroll;
    let content_bottom = if st.tab == TAB_CLIP { viewport.bottom } else { viewport.bottom + layout.max_scroll };
    let ca = rf(b.left + 12.0, top, b.right - 12.0, (content_bottom - 10.0).max(top + 1.0));
    let opacity = if anim::reduce_motion() || st.foto.is_some() { 1.0 } else { ((anim::now() - st.tab_at).min(t) / 160.0).clamp(0.0, 1.0) as f32 };
    if opacity < 1.0 { layer_op(dc, opacity, None, None, INF); }
    escalado(dc, 1.0, 0.0, -scroll, || match st.tab {
        TAB_TIMER => px_timer(dc, br, ca),
        TAB_CLIP => px_copiados(dc, br, ca),
        TAB_STATS => px_pc(dc, br, ca),
        TAB_FLOW => draw_flow_grande(dc, br, ca),
        TAB_CLAUDE => draw_claude(dc, br, ca, ca.top),
        TAB_QUOTA => draw_ia_quota(dc, br, ca, ca.top),
        TAB_T3 => draw_t3_grande(dc, br, ca),
        TAB_CAPTURE => draw_capture_panel(dc, br, ca),
        TAB_IA => match ia().sub {
            SUB_INICIO => { px_inicio(dc, br, ca); draw_t3_inicio_card(dc, br, ca); }
            SUB_MEMORIA => px_memoria(dc, br, ca),
            SUB_PERSONALIZAR => draw_personalizar(dc, br, ca),
            SUB_CONTROLE => px_controle(dc, br, ca),
            SUB_AJUSTES => px_ajustes(dc, br, ca),
            SUB_VOZES => px_vozes(dc, br, ca),
            SUB_TEMAS => px_temas(dc, br, ca),
            SUB_GUIA => px_guia(dc, br, ca),
            0 => px_conversa(dc, br, ca),
            _ => {
                let k = 1.15;
                ia().linhas = (((ca.bottom - ca.top) / k / 20.0) as usize).max(3);
                escalado(dc, k, ca.left, ca.top, || draw_lista(dc, br, 0.0, (ca.right - ca.left) / k, 0.0));
            }
        },
        _ => {}
    });
    if opacity < 1.0 { dc.PopLayer(); }
    dc.PopAxisAlignedClip();
    *HIT_CLIP.get() = old_clip;
}

unsafe fn draw_painel_corpo(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, t: f64) {
    let st = s();
    if notch() {
        draw_boring_body(dc, br, b, t);
        return;
    }
    if st.hub_style && st.tab == TAB_HOME {
        draw_hub(dc, br, b, t);
        return;
    }
    let panel_layout = expanded_layout();
    let visible_h = (b.bottom - b.top).max(0.0).min(panel_layout.viewport_h);
    let viewport = rf(b.left, b.top, b.right, b.top + visible_h);
    let old_clip = *HIT_CLIP.get();
    let viewport_hit = hit_space_rect(viewport);
    *HIT_CLIP.get() = Some(old_clip.map(|old| clip_hit_rect(old, viewport_hit)).unwrap_or(viewport_hit));
    dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let f = fonts();
    let mut old = Default::default();
    dc.GetTransform(&mut old);
    let ac = { let x = ui::accent(); col(x.r, x.g, x.b, 1.0) };
    if secao_atual().map(|i| !secao_visivel(i)).unwrap_or(true) {
        st.tab = TAB_HOME;
    }
    let eh = anim::ease_out(((t - 30.0) / 170.0).clamp(0.0, 1.0) as f32);
    if eh < 1.0 {
        layer_op(dc, eh, None, None, INF);
    }
    let top = b.top;
    let l = b.left + 10.0;
    // o fundo: manchas grandes e suaves (a cor do mascote, ou a da capa na Música). Desde 01/12/2026 sem a barra lateral
    // de seções (pedido: "mudar um pouco pra não ficar igual ao vídeo"): em cima, o mascote com o nome e o estado à
    // esquerda e o trilho de ícones redondos à direita, com a seção escolhida virando uma pílula com o nome
    if !painel_wacos_aberto() {
        draw_manchas(dc, rf(b.left, b.top - 8.0, b.right, b.bottom + 8.0));
    }
    let a = ia();
    let assist = a.on || st.painel_estilo == "assistente";
    let header_r = if assist {
        if a.mascote {
            let (mut hm, mut ad, mut lv) = (Humor::Parado, Adereco::Nada, 0.0);
            if a.no_painel && a.fase != IaFase::Nada {
                lv = a.bars[0].max(a.bars[2]).max(a.bars[4]);
                hm = match a.fase {
                    IaFase::Ouvindo => Humor::Ouvindo,
                    IaFase::Pensando => Humor::Pensando,
                    _ if a.erro => Humor::Erro,
                    _ if crate::voz::falando() => Humor::Falando,
                    _ => Humor::Feliz,
                };
                if !a.erro && a.fase == IaFase::Resposta {
                    ad = a.adereco;
                }
                if ad != Adereco::Nada && hm == Humor::Feliz {
                    hm = Humor::Parado;
                }
                if let (Adereco::Nada, false, Some(e)) = (ad, a.erro, a.emocao) {
                    if a.fase == IaFase::Resposta {
                        hm = e;
                    }
                }
            }
            if let Some((h2, a2, l2)) = px_humor() {
                (hm, ad, lv) = (h2, a2, l2.max(lv));
            }
            draw_mascote(dc, br, pt(l + 17.0, top + 19.0), 30.0, hm, lv, ad, -1.0);
            if a.fase == IaFase::Pensando && a.no_painel {
                orbita(dc, br, pt(l + 17.0, top + 17.0), 19.0);
            }
        } else {
            br.SetColor(&tinta(&col(ac.r, ac.g, ac.b, 0.25)));
            dc.FillEllipse(&ell(pt(l + 17.0, top + 19.0), 15.0, 15.0), br);
            sym(dc, br, "sparkles", rf(l + 9.0, top + 11.0, l + 25.0, top + 27.0), WHITE);
        }
        let nome_r = l + 128.0;
        text(dc, br, &a.nome.clone(), &f.title, rf(l + 38.0, top + 3.0, nome_r, top + 19.0), WHITE);
        let (ouv, pens) = (a.fase == IaFase::Ouvindo, a.fase == IaFase::Pensando);
        let escreve = a.digitando && !ouv && !pens;
        let cor_est = if ouv { RED } else if pens { ORANGE } else if escreve { ac } else { col(0.24, 0.86, 0.52, 1.0) };
        br.SetColor(&tinta(&col(cor_est.r, cor_est.g, cor_est.b, 0.35)));
        dc.FillEllipse(&ell(pt(l + 42.0, top + 27.0), 5.0, 5.0), br);
        br.SetColor(&tinta(&cor_est));
        dc.FillEllipse(&ell(pt(l + 42.0, top + 27.0), 2.6, 2.6), br);
        let estado = tr(if ouv { "Ouvindo" } else if pens { "Pensando" } else if escreve { "Escrevendo…" } else { "Pronto" });
        text(dc, br, &estado, &f.small, rf(l + 49.0, top + 20.0, nome_r, top + 34.0), clarear(cor_est, 0.35));
        nome_r + 6.0
    } else {
        let cur_name = secao_atual().map(|i| tr(SECOES[i].0)).unwrap_or_else(|| tr("Ilha Dinâmica"));
        if is_sobrio() {
            let dot_c = if st.flow.recording { hexcor(0xff7464, 1.0) } else { hexcor(0xb9e957, 1.0) };
            br.SetColor(&tinta(&dot_c));
            dc.FillEllipse(&ell(pt(l + 11.0, top + 18.0), 4.0, 4.0), br);
            text(dc, br, &cur_name, &fonte_painel(15.0, DWRITE_FONT_WEIGHT_BOLD), rf(l + 22.0, top + 7.0, l + 148.0, top + 29.0), hexcor(0xf1f4e8, 1.0));
        } else {
            text(dc, br, &cur_name, &fonte_painel(15.0, DWRITE_FONT_WEIGHT_BOLD), rf(l + 6.0, top + 7.0, l + 146.0, top + 29.0), WHITE);
        }
        l + 150.0
    };
    let cur = secao_atual();
    px_trilho(dc, br, b, top, header_r);
    if eh < 1.0 {
        dc.PopLayer();
    }
    // a seção escolhida (entra deslizando um tiquinho, como a troca de aba)
    let (cx0, cx1, cy1) = (b.left + 14.0, b.right - 14.0, b.bottom - 10.0);
    // entra com mola (passa um tiquinho e volta) e um leve zoom
    let fixo = anim::reduce_motion() || st.foto.is_some();
    let ms = (t - 60.0).min(anim::now() - st.tab_at);
    let e = if fixo { 1.0 } else { anim::spring((ms.max(0.0) / 1000.0) as f32, 0.46, 0.6) };
    let opv = if fixo { 1.0 } else { (ms / 170.0).clamp(0.0, 1.0) as f32 };
    let anima = !fixo && ms < 900.0;
    if anima {
        let cxm = (b.left + b.right) / 2.0;
        let z = 0.965 + 0.035 * e;
        dc.SetTransform(&mat::mul(&mat::mul(&mat::scale(z, z, cxm, top + 50.0), &mat::trans(0.0, (1.0 - e) * 18.0)), &old));
        layer_op(dc, opv, None, None, INF);
    }
    let _ = cur;
    let ca = rf(cx0, top + PANEL_CONTENT_TOP_INSET, cx1, cy1);
    let (cw, ch) = (ca.right - ca.left, ca.bottom - ca.top);
    // as abas de sempre, maiores
    let aba = |fun: unsafe fn(&ID2D1DeviceContext, &ID2D1SolidColorBrush, RectF, f32), altura: f32| {
        let k = (cw / OPEN_W).min(ch / altura).min(1.55);
        escalado(dc, k, ca.left + (cw - OPEN_W * k) / 2.0, ca.top, || fun(dc, br, rf(0.0, -head_h(), OPEN_W, altura), 0.0));
    };
    let panel_scroll = if st.tab == TAB_IA && a.sub == 0 && !px().liga { 0.0 } else { st.panel_scroll.clamp(0.0, panel_layout.max_scroll) };
    st.panel_scroll = panel_scroll;
    escalado(dc, 1.0, 0.0, -panel_scroll, || match st.tab {
        TAB_HOME => draw_musica_grande(dc, br, ca),
        TAB_TIMER => px_timer(dc, br, ca),
        TAB_CLIP => px_copiados(dc, br, ca),
        TAB_SHELF => aba(draw_shelf, BODY_H),
        TAB_STATS => px_pc(dc, br, ca),
        TAB_FLOW => draw_flow_grande(dc, br, ca),
        TAB_CLAUDE => draw_claude(dc, br, ca, ca.top),
        TAB_QUOTA => draw_ia_quota(dc, br, ca, ca.top),
        TAB_T3 => draw_t3_grande(dc, br, ca),
        TAB_CAPTURE => draw_capture_panel(dc, br, ca),
        TAB_IA => match a.sub {
            SUB_INICIO => {
                px_inicio(dc, br, ca);
                draw_t3_inicio_card(dc, br, ca);
            }
            SUB_MEMORIA => px_memoria(dc, br, ca),
            SUB_PERSONALIZAR => draw_personalizar(dc, br, ca),
            SUB_CONTROLE => px_controle(dc, br, ca),
            SUB_AJUSTES => px_ajustes(dc, br, ca),
            SUB_VOZES => px_vozes(dc, br, ca),
            SUB_TEMAS => px_temas(dc, br, ca),
            SUB_GUIA => px_guia(dc, br, ca),
            0 => px_conversa(dc, br, ca),
            sub => {
                // a Conversa tem o campo de escrever embaixo
                let k = 1.15;
                let campo = if sub == 0 && a.on { 40.0 } else { 0.0 };
                a.linhas = (((ch - campo) / k / 20.0) as usize).max(3);
                escalado(dc, k, ca.left, ca.top, || draw_lista(dc, br, 0.0, cw / k, 0.0));
                if campo > 0.0 {
                    draw_entrada(dc, br, rf(ca.left, ca.bottom - 30.0, ca.right, ca.bottom));
                }
            }
        },
        _ => {}
    });
    if anima {
        dc.PopLayer();
        dc.SetTransform(&old);
    }
    dc.PopAxisAlignedClip();
    *HIT_CLIP.get() = old_clip;
}
/// o painel: a engrenagem e o microfone na faixa da barra, no tamanho de sempre; o corpo em 660 x 400 pt ampliado 1,35x
unsafe fn draw_painel(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, t: f64) {
    let st = s();
    let eh = anim::ease_out(((t - 30.0) / 170.0).clamp(0.0, 1.0) as f32);
    if eh < 1.0 {
        layer_op(dc, eh, None, None, INF);
    }
    if notch() { draw_boring_header(dc, br, b); } else { draw_header_com(dc, br, b, false); }
    if eh < 1.0 {
        dc.PopLayer();
    }
    let top0 = b.top + if notch() { boring_header_h() + 4.0 } else { head_h() + 6.0 };
    let z = panel_z();
    let sy = z * panel_h_scale();
    let d = rf(0.0, 0.0, (b.right - b.left) / z, (b.bottom - top0) / sy);
    escalado_xy(dc, z, sy, b.left, top0, || draw_painel_corpo(dc, br, d, t));
    if ia().grande && st.mode == Mode::Open && (size_of(Mode::Open).h - st.h.t).abs() > 1.0 {
        update();
    }
}
unsafe fn draw_capture_tools(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    if CAPTURE_RECORDING.get().status != 0 {
        draw_capture_recording(dc, br, b);
        return;
    }
    let state = CAPTURE_TOOLS.get();
    let f = fonts();
    let origin = (b.left + b.right - 304.0) / 2.0;
    let y = b.top + 10.0;
    let label = |kind| match kind {
        3 => notch_text("Tela inteira", "Full screen", "Pantalla completa"),
        6 => notch_text("Janela", "Window", "Ventana"),
        _ => notch_text("Retângulo", "Rectangle", "Rectángulo"),
    };
    let captions = [
        notch_text("Capturar imagem", "Take screenshot", "Capturar imagen"),
        notch_text("Gravar tela", "Record screen", "Grabar pantalla"),
        label(state.kind),
        notch_text("Copiar texto da tela", "Copy text from screen", "Copiar texto de la pantalla"),
        notch_text("Copiar cor em HEX", "Copy color as HEX", "Copiar color en HEX"),
        notch_text("Fechar", "Close", "Cerrar"),
    ];
    let mut x = origin;
    let instruction = match (state.selected, state.kind) {
        (7, _) => notch_text("Selecione o texto", "Select an area with text", "Selecciona un área con texto"),
        (8, _) => notch_text("Clique em uma cor", "Click a colour", "Haz clic en un color"),
        (5, 6) => notch_text("Escolha a janela para gravar", "Choose a window to record", "Elige la ventana que quieres grabar"),
        (5, 3) => notch_text("Escolha a tela para gravar", "Choose a display to record", "Elige la pantalla que quieres grabar"),
        (5, _) => notch_text("Selecione a área para gravar", "Select an area to record", "Selecciona el área que quieres grabar"),
        (_, 3) => notch_text("Escolha uma tela", "Choose a display", "Elige una pantalla"),
        (_, 6) => notch_text("Escolha uma janela", "Choose a window", "Elige una ventana"),
        _ => notch_text("Arraste para recortar", "Drag to select an area", "Arrastra para recortar"),
    };
    let mut caption = instruction.as_str();
    for (i, (action, width, icon)) in [(2, 34.0, 0xE722), (5, 34.0, 0xE714), (1, 105.0, 0xE70D),
                                      (7, 34.0, 0xEE6F), (8, 34.0, 0xEF3C), (0, 33.0, 0xE711)].into_iter().enumerate() {
        let r = rf(x, y, x + width, y + 32.0);
        let hover = s().hover_hit == HitId::CaptureTool && s().hover_arg == action;
        if hover { caption = &captions[i]; }
        let selected = action == state.selected || (action == 1 && state.picker);
        let pressed = s().press_hit == HitId::CaptureTool && s().press_arg == action && hover;
        let fill = if pressed { Some(NOTCH_CONTROL_PRESSED) }
            else if selected { Some(NOTCH_CONTROL_SELECTED) }
            else if hover { Some(NOTCH_CONTROL_HOVER) }
            else { None };
        if let Some(fill) = fill {
            br.SetColor(&tinta(&hexcor(fill, 1.0)));
            dc.FillRoundedRectangle(&comum::rr(r, 7.0, 7.0), br);
        }
        let ink = if action == state.selected { acento_wacos() } else { WHITE };
        if action == 1 {
            text(dc, br, &captions[i], &f.small, rf(r.left + 8.0, r.top, r.right - 19.0, r.bottom), WHITE);
            glyph(dc, br, icon, &f.icon_s, rf(r.right - 23.0, r.top, r.right - 2.0, r.bottom), WHITE);
        } else {
            glyph(dc, br, icon, &f.icon_l, r, ink);
        }
        add_hit(HitId::CaptureTool, r, action);
        x += width + 6.0;
    }
    let audio_height = if state.selected == 5 { 30.0 } else { 0.0 };
    if audio_height > 0.0 {
        let captions = [
            (19, state.mic, notch_text("Microfone", "Microphone", "Micrófono")),
            (20, state.system_audio, notch_text("Áudio do sistema", "System audio", "Audio del sistema")),
        ];
        for (i, (action, active, caption)) in captions.into_iter().enumerate() {
            let l = origin + i as f32 * 155.0;
            let r = rf(l, y + 37.0, l + 149.0, y + 63.0);
            let hovered = s().hover_hit == HitId::CaptureTool && s().hover_arg == action;
            if hovered || active {
                br.SetColor(&hexcor(if active { NOTCH_CONTROL_SELECTED } else { NOTCH_CONTROL_HOVER }, 1.0));
                dc.FillRoundedRectangle(&comum::rr(r, 6.0, 6.0), br);
            }
            let ink = if active { acento_wacos() } else { WHITE };
            glyph(dc, br, if active { 0xE73E } else { 0xE739 }, &f.icon_s, rf(r.left, r.top, r.left + 24.0, r.bottom), ink);
            text(dc, br, &caption, &f.small, rf(r.left + 25.0, r.top, r.right - 5.0, r.bottom), ink);
            add_hit(HitId::CaptureTool, r, action);
        }
    }
    if state.picker {
        for (row, kind) in [4, 6, 3].into_iter().enumerate() {
            let top = y + 38.0 + audio_height + row as f32 * 25.0;
            let r = rf(origin + 80.0, top, origin + 220.0, top + 24.0);
            let hover = s().hover_hit == HitId::CaptureTool && s().hover_arg == kind;
            if hover || kind == state.kind {
                br.SetColor(&tinta(&hexcor(if hover { NOTCH_CONTROL_HOVER } else { NOTCH_CONTROL_SELECTED }, 1.0)));
                dc.FillRoundedRectangle(&comum::rr(r, 6.0, 6.0), br);
            }
            let chosen = kind == state.kind;
            text(dc, br, &label(kind), &f.small, rf(r.left + 10.0, r.top, r.right - 24.0, r.bottom), WHITE);
            if chosen {
                glyph(dc, br, 0xE73E, &f.icon_s, rf(r.right - 26.0, r.top, r.right, r.bottom), acento_wacos());
            }
            add_hit(HitId::CaptureTool, r, kind);
        }
    } else {
        text(dc, br, caption, &f.small_c, rf(b.left + 5.0, y + 35.0 + audio_height, b.right - 5.0, b.bottom - 4.0),
             hexcor(NOTCH_TEXT_SECONDARY, 1.0));
    }
}


// ---- Ilha Compacta com Visualizador (ilha_tamanho=compacto): combina capa grande e visualizador integrado na
// linha do tempo com um menu de abas compacto no canto superior direito que desfoca o conteúdo atrás ao abrir
unsafe fn draw_medio_home(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let has = st.m.has;
    let tc = cor_da_capa_suave();
    let pad = 16.0;
    let art_sz = 114.0;
    let art_y = b.top + ((MEDIO_H - art_sz) / 2.0).max(14.0);
    let art = rf(b.left + pad, art_y, b.left + pad + art_sz, art_y + art_sz);
    // brilho suave atrás da capa na cor da música
    if has {
        mancha(dc, pt((art.left + art.right) / 2.0, (art.top + art.bottom) / 2.0), 76.0, 56.0, col(tc.r, tc.g, tc.b, 0.28));
    }
    draw_art(dc, br, art, match st.theme {
        Theme::Leopard => 6.0,
        Theme::Golden => 16.0,
        _ => 14.0,
    });
    if has {
        add_hit(HitId::Art, art, 0);
    }
    let x = art.right + 16.0;
    let r = b.right - pad;
    let title_r = (b.right - 54.0).max(x + 40.0);
    // título e artista
    let title = if has { st.m.title.clone() } else { tr("Nada tocando") };
    text(dc, br, &title, &fonte_painel(20.0, DWRITE_FONT_WEIGHT_EXTRA_BOLD), rf(x, art.top + 1.0, title_r, art.top + 27.0), WHITE);
    if has {
        text(dc, br, &st.m.artist.clone(), &fonte_painel(12.0, DWRITE_FONT_WEIGHT_NORMAL), rf(x, art.top + 27.0, title_r, art.top + 44.0), col(0.68, 0.68, 0.72, 1.0));
    }
    // linha do tempo + visualizador integrado em cima do trecho já tocado
    let len = if st.m.len > 1.0 { st.m.len } else { crate::letra::duracao() };
    let tl = has && len > 1.0;
    let pos = if has { (st.m.pos + if st.m.playing && st.foto.is_none() { (anim::now() - st.m.at) / 1000.0 } else { 0.0 }).clamp(0.0, len.max(0.0)) } else { 0.0 };
    let fr = if tl { (pos / len) as f32 } else { 0.0 };
    let ty = art.top + 74.0;
    let trk = rf(x, ty - 1.3, r, ty + 1.3);
    let kx = if tl { trk.left + (trk.right - trk.left) * fr } else { trk.right };
    // visualizador de espectro sentado sobre a linha do tempo (até a bolinha)
    if has {
        const N: usize = 18;
        static SUAVE_M: Global<[f32; N]> = Global::new([0.0; N]);
        let mut e = [0.0f32; crate::espectro::N];
        let vivo = crate::espectro::bandas(&mut e);
        let tt = (anim::now() / 1000.0) as f32;
        let suave = SUAVE_M.get();
        let stride = (crate::espectro::N / N).max(1);
        for k in 0..N {
            let alvo = if vivo {
                let mut mx = 0.0f32;
                for j in 0..stride {
                    mx = mx.max(e[(k * stride + j).min(crate::espectro::N - 1)]);
                }
                mx
            } else if st.m.playing {
                (st.bars[k % 4] * (0.45 + 0.55 * (tt * 3.4 + k as f32 * 0.82).sin().abs()) * (0.72 + 0.28 * (k as f32 / N as f32))).clamp(0.0, 1.0)
            } else {
                0.08
            };
            let v = &mut suave[k];
            *v = if anim::reduce_motion() || st.foto.is_some() {
                alvo
            } else if alvo > *v {
                *v + (alvo - *v) * 0.52
            } else {
                *v + (alvo - *v) * 0.14
            };
        }
        let gap = 3.0;
        let bw = ((trk.right - trk.left) - gap * (N as f32 - 1.0)) / N as f32;
        let max_h = 24.0;
        let base_y = ty - 1.5;
        let lim_x = if tl { (kx - 4.0).max(trk.left) } else { trk.right };
        for k in 0..N {
            let bx = trk.left + k as f32 * (bw + gap);
            if bx + bw * 0.5 > lim_x {
                break;
            }
            let bh = (suave[k] * max_h).max(2.5);
            let prog = if lim_x > trk.left + 1.0 { ((bx - trk.left) / (lim_x - trk.left)).clamp(0.0, 1.0) } else { 1.0 };
            // barras à esquerda mais suaves (cinza claro), ficando branco puro perto da bolinha
            let alpha_b = 0.55 + 0.45 * prog;
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, alpha_b)));
            let r_top = 1.6f32.min(bw / 2.0).min(bh / 2.0);
            dc.FillRoundedRectangle(&comum::rr(rf(bx, base_y - bh, bx + bw, base_y), r_top, r_top), br);
            if bh > 2.0 * r_top {
                dc.FillRectangle(&rf(bx, base_y - r_top, bx + bw, base_y), br);
            }
        }
    }
    // trilha horizontal + trecho tocado + bolinha brilhante
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.22)));
    dc.FillRoundedRectangle(&comum::rr(trk, 1.3, 1.3), br);
    if tl {
        br.SetColor(&tinta(&WHITE));
        dc.FillRoundedRectangle(&comum::rr(rf(trk.left, trk.top, kx.max(trk.left + 2.6), trk.bottom), 1.3, 1.3), br);
        let quente = hover(HitId::Seek, 0);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.28)));
        dc.FillEllipse(&ell(pt(kx, ty), if quente { 7.5 } else { 6.2 }, if quente { 7.5 } else { 6.2 }), br);
        br.SetColor(&tinta(&WHITE));
        dc.FillEllipse(&ell(pt(kx, ty), if quente { 4.8 } else { 4.0 }, if quente { 4.8 } else { 4.0 }), br);
        add_hit(HitId::Seek, rf(trk.left, ty - 14.0, trk.right, ty + 10.0), 0);
        text(dc, br, &clock_floor(pos), &f.small, rf(x, ty + 6.0, x + 64.0, ty + 20.0), WHITE);
        text(dc, br, &format!("-{}", clock_floor(len - pos)), &f.small_r, rf(r - 64.0, ty + 6.0, r, ty + 20.0), col(0.82, 0.82, 0.86, 1.0));
    }
    // 5 controles centralizados na coluna da direita (mesmos ícones e funções do WacOS)
    let cy = art.bottom - 10.0;
    let cx = (x + r) / 2.0;
    let step = ((r - x - 36.0) / 4.2).clamp(32.0, 44.0);
    let ink = if has { WHITE } else { GRAY2 };
    for (id, bx) in [(HitId::Shuf, cx - 2.0 * step), (HitId::Prev, cx - step), (HitId::Play, cx), (HitId::Next, cx + step), (HitId::Out, cx + 2.0 * step)] {
        let k = if id == HitId::Play { 32.0 } else { 26.0 };
        let rr_ = around(bx, cy, k, k);
        let live = has || id == HitId::Out;
        if live && (hover(id, 0) || st.press_hit == id) {
            chip(dc, br, rr_, k / 2.0, if st.press_hit == id { 2.0 } else { 1.0 });
        }
        match id {
            HitId::Shuf => {
                let c = if has && st.letra_on && crate::letra::tem() {
                    if st.theme == Theme::Sequoia { st.m.tint } else { accent() }
                } else if has {
                    WHITE
                } else {
                    GRAY2
                };
                br.SetColor(&tinta(&c));
                if !simbolo::draw(&dc.cast().unwrap(), "captions.bubble.fill", around(bx, cy, 13.0, 12.0), &br.cast().unwrap()) {
                    glyph(dc, br, 0xE8D2, &f.icon_s, rr_, c);
                }
            }
            HitId::Out => sym(dc, br, "airplay.audio", around(bx, cy, 13.5, 13.5), WHITE),
            HitId::Play => {
                if st.m.playing {
                    sym(dc, br, "pause.fill", around(bx, cy, 14.0, 18.0), ink);
                } else {
                    sym(dc, br, "play.fill", around(bx + 1.5, cy, 16.0, 18.0), ink);
                }
            }
            _ => {
                let sr = around(bx, cy, 20.0, 12.0);
                if id == HitId::Prev {
                    let mut old = Default::default();
                    dc.GetTransform(&mut old);
                    dc.SetTransform(&mat::mul(&mat::scale(-1.0, 1.0, bx, cy), &old));
                    sym(dc, br, "forward.fill", sr, ink);
                    dc.SetTransform(&old);
                } else {
                    sym(dc, br, "forward.fill", sr, ink);
                }
            }
        }
        if live {
            add_hit(id, rr_, 0);
        }
    }
    if has && letra_h() > 0.0 {
        let lc = if st.theme == Theme::Leopard { accent() } else { WHITE };
        text(dc, br, &crate::letra::texto(pos), &f.sub_c, rf(b.left + pad, b.top + MEDIO_H - 4.0, r, b.bottom - 4.0), D2D1_COLOR_F { a: 0.88, ..lc });
    }
}

unsafe fn draw_medio_timer(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 18.0, b.right - 18.0);
    if !st.t_run {
        // esquerda: ícone do timer em anel suave; direita/baixo: grade 3x2 de presets
        let c = pt(l + 24.0, b.top + 32.0);
        br.SetColor(&tinta(&col(1.0, 0.62, 0.04, 0.16)));
        dc.FillEllipse(&ell(c, 16.0, 16.0), br);
        sym(dc, br, "timer", around(c.x, c.y, 16.0, 16.0), ORANGE);
        text(dc, br, &tr("Timer"), &fonte_painel(16.0, DWRITE_FONT_WEIGHT_BOLD), rf(l + 48.0, b.top + 18.0, b.right - 56.0, b.top + 42.0), WHITE);
        let (gap, ch) = (8.0, 38.0);
        let cw = (r - l - 2.0 * gap) / 3.0;
        let y0 = b.top + 58.0;
        for (i, m) in [1, 3, 5, 10, 15, 30].iter().enumerate() {
            let (x, y) = (l + (i % 3) as f32 * (cw + gap), y0 + (i / 3) as f32 * (ch + gap));
            let rr_ = rf(x, y, x + cw, y + ch);
            let lv = if hover(HitId::Preset, *m) { if st.press_hit == HitId::Preset { 2.0 } else { 1.0 } } else { 0.0 };
            chip(dc, br, rr_, 12.0, lv);
            text(dc, br, &format!("{m} min"), &f.chip, rr_, WHITE);
            add_hit(HitId::Preset, rr_, *m);
        }
        return;
    }
    let left = timer_left();
    let cy = b.top + MEDIO_H / 2.0;
    let c = pt(l + 52.0, cy);
    ring(dc, br, c, 42.0, if st.t_total > 0.0 { (left / st.t_total) as f32 } else { 0.0 }, 6.0);
    sym(dc, br, "timer", around(c.x, c.y, 24.0, 24.0), ORANGE);
    let x = c.x + 62.0;
    text(dc, br, &clock(left / 1000.0), &fonte_painel(30.0, DWRITE_FONT_WEIGHT_BOLD), rf(x, b.top + 26.0, b.right - 56.0, b.top + 66.0), if st.t_paused { GRAY } else { WHITE });
    let sub = if st.t_paused {
        tr("Pausado")
    } else {
        let fim = chrono_local_hm(left);
        tr("Termina às %ls").replace("%ls", &fim)
    };
    text(dc, br, &sub, &f.sub, rf(x + 2.0, b.top + 68.0, r, b.top + 86.0), if st.t_paused { ORANGE } else { GRAY });
    let by = b.top + 114.0;
    let rp = rf(x, by - 16.0, x + 32.0, by + 16.0);
    let rs = rf(x + 40.0, by - 16.0, x + 72.0, by + 16.0);
    let rm = rf(x + 82.0, by - 15.0, x + 138.0, by + 15.0);
    let r1 = rf(x + 146.0, by - 15.0, x + 202.0, by + 15.0);
    chip(dc, br, rp, 16.0, if hover(HitId::TPause, 0) { 1.0 } else { 0.0 });
    if st.t_paused {
        sym(dc, br, "play.fill", around(x + 17.0, by, 11.0, 12.0), ORANGE);
    } else {
        sym(dc, br, "pause.fill", around(x + 16.0, by, 10.0, 12.0), ORANGE);
    }
    chip(dc, br, rs, 16.0, if hover(HitId::TStop, 0) { 1.0 } else { 0.0 });
    br.SetColor(&tinta(&WHITE));
    dc.FillRoundedRectangle(&comum::rr(around((rs.left + rs.right) / 2.0, by, 9.0, 9.0), 1.8, 1.8), br);
    chip(dc, br, rm, 15.0, if hover(HitId::TMinus, 0) { 1.0 } else { 0.0 });
    text(dc, br, "−1 min", &f.chip, rm, if left > 61000.0 { WHITE } else { GRAY });
    chip(dc, br, r1, 15.0, if hover(HitId::TPlus, 0) { 1.0 } else { 0.0 });
    text(dc, br, "+1 min", &f.chip, r1, WHITE);
    add_hit(HitId::TPause, rp, 0);
    add_hit(HitId::TStop, rs, 0);
    add_hit(HitId::TMinus, rm, 0);
    add_hit(HitId::TPlus, r1, 0);
}

unsafe fn draw_medio_clip(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 16.0, b.right - 16.0);
    text(dc, br, &tr("Transferência"), &fonte_painel(14.0, DWRITE_FONT_WEIGHT_BOLD), rf(l + 4.0, b.top + 18.0, b.right - 110.0, b.top + 38.0), WHITE);
    if st.clips.is_empty() {
        sym(dc, br, "paperclip", around((l + r) / 2.0, b.top + 76.0, 22.0, 24.0), GRAY2);
        text(dc, br, &tr("O que você copiar aparece aqui"), &f.sub_c, rf(l, b.top + 98.0, r, b.top + 116.0), GRAY);
        return;
    }
    let cl = rf(b.right - 104.0, b.top + 18.0, b.right - 54.0, b.top + 38.0);
    text(dc, br, &tr("Limpar"), &f.small_c, cl, if hover(HitId::ClipClr, 0) { WHITE } else { GRAY });
    add_hit(HitId::ClipClr, cl, 0);
    let rows = 4usize;
    let row_h = 26.0;
    let y0 = b.top + 44.0;
    let n = st.clips.len();
    st.clip_top = st.clip_top.min(n.saturating_sub(rows));
    let rola = n > rows;
    if rola {
        let (t0, t1) = (y0 + 2.0, y0 + rows as f32 * row_h - 4.0);
        let th = ((t1 - t0) * rows as f32 / n as f32).max(12.0);
        let ty = t0 + (t1 - t0 - th) * st.clip_top as f32 / (n - rows).max(1) as f32;
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.28)));
        dc.FillRoundedRectangle(&comum::rr(rf(r - 3.0, ty, r, ty + th), 1.5, 1.5), br);
    }
    let mut y = y0;
    for i in st.clip_top..n.min(st.clip_top + rows) {
        let rr_ = rf(l, y, r - if rola { 8.0 } else { 0.0 }, y + row_h - 3.0);
        if hover(HitId::Clip, i as i32) {
            chip(dc, br, rr_, 8.0, 1.0);
        }
        let mut t = st.clips[i].clone();
        let arq = t.starts_with(CLIP_ARQS);
        if arq {
            t = t[1..].split('\n').map(|p| p.rsplit('\\').next().unwrap_or(p)).collect::<Vec<_>>().join(", ");
        }
        let t: String = t.chars().map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c }).collect();
        let flash = st.flash_clip == i as i32 && anim::now() - st.flash_at < 1200.0;
        sym(dc, br, if flash { "checkmark" } else if arq { "folder.fill" } else { "note.text" }, around(rr_.left + 14.0, (rr_.top + rr_.bottom) / 2.0, 12.0, 12.0), if flash { GREEN } else { GRAY });
        text(dc, br, &if flash { tr("Copiado") } else { t }, &f.sub, rf(rr_.left + 30.0, rr_.top, rr_.right - 8.0, rr_.bottom), if flash { GREEN } else { WHITE });
        add_hit(HitId::Clip, rr_, i as i32);
        y += row_h;
    }
}

unsafe fn draw_medio_shelf(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let (l, r) = (b.left + 16.0, b.right - 16.0);
    text(dc, br, &tr("Estante"), &fonte_painel(14.0, DWRITE_FONT_WEIGHT_BOLD), rf(l + 4.0, b.top + 18.0, b.right - 110.0, b.top + 38.0), WHITE);
    let bx = rf(l, b.top + 46.0, r, b.bottom - 14.0);
    if st.shelf.is_empty() || st.drag_in {
        let ss = ui::d2d()
            .CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_CUSTOM, dashOffset: 0.0 }, Some(&[4.0, 3.0]))
            .ok();
        let rr = if st.theme == Theme::Leopard { 6.0 } else { 14.0 };
        if st.drag_in {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.08)));
            dc.FillRoundedRectangle(&comum::rr(bx, rr, rr), br);
        }
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if st.drag_in { 0.6 } else { 0.25 })));
        dc.DrawRoundedRectangle(&comum::rr(bx, rr, rr), br, 1.5, ss.as_ref());
        let cy = (bx.top + bx.bottom) / 2.0;
        let c = if st.drag_in { WHITE } else { GRAY };
        sym(dc, br, "folder.badge.plus", around((l + r) / 2.0, cy - 12.0, 26.0, 22.0), c);
        text(dc, br, &tr("Arraste arquivos para cá"), &f.sub_c, rf(l, cy + 4.0, r, cy + 22.0), c);
        return;
    }
    let cl = rf(b.right - 104.0, b.top + 18.0, b.right - 54.0, b.top + 38.0);
    text(dc, br, &tr("Limpar"), &f.small_c, cl, if hover(HitId::ShelfClr, 0) { WHITE } else { GRAY });
    add_hit(HitId::ShelfClr, cl, 0);
    let tw = 64.0;
    let n = st.shelf.len();
    let shown = n.min(((r - l) / tw) as usize).max(1);
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let mut x = l;
    for i in n - shown..n {
        let rr_ = rf(x, bx.top + 4.0, x + tw - 6.0, bx.bottom - 2.0);
        if hover(HitId::Shelf, i as i32) {
            chip(dc, br, rr_, 12.0, 1.0);
        }
        let p = st.shelf[i].clone();
        let ic_y = rr_.top + 30.0;
        if let Some(bmp) = shelf_icon(&rt, &p) {
            let k = bmp.GetSize();
            let kk = (40.0 / k.width).min(40.0 / k.height);
            dc.DrawBitmap(&bmp, Some(&around((rr_.left + rr_.right) / 2.0, ic_y, k.width * kk, k.height * kk)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        } else {
            sym(dc, br, "note.text", around((rr_.left + rr_.right) / 2.0, ic_y, 24.0, 28.0), GRAY);
        }
        text(dc, br, p.rsplit('\\').next().unwrap_or(&p), &f.small_c, rf(rr_.left + 2.0, rr_.top + 56.0, rr_.right - 2.0, rr_.bottom - 4.0), WHITE);
        add_hit(HitId::Shelf, rr_, i as i32);
        x += tw;
    }
}

unsafe fn draw_medio_stats(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    let f = fonts();
    let (l, r, gap) = (b.left + 16.0, b.right - 16.0, 10.0);
    text(dc, br, &tr("Sistema"), &fonte_painel(14.0, DWRITE_FONT_WEIGHT_BOLD), rf(l + 4.0, b.top + 18.0, b.right - 60.0, b.top + 38.0), WHITE);
    let cw = (r - l - 2.0 * gap) / 3.0;
    let net_max = st.st.net.iter().fold(50e3f32, |a, v| a.max(*v)) * 1.1;
    let cs = [
        ("CPU", format!("{}%", (st.st.cpu_now * 100.0).round()), &st.st.cpu, 1.0, col(0.35, 0.65, 1.0, 1.0)),
        ("Memória", format!("{}%", (st.st.mem_now * 100.0).round()), &st.st.mem, 1.0, GREEN),
        ("Rede", format!("↓ {}", rate(st.st.down)), &st.st.net, net_max, ORANGE),
    ];
    for (i, (name, val, d, mx, c)) in cs.iter().enumerate() {
        let x = l + i as f32 * (cw + gap);
        let rr_ = rf(x, b.top + 46.0, x + cw, b.bottom - 14.0);
        chip(dc, br, rr_, 14.0, 0.0);
        text(dc, br, &tr(name), &f.small, rf(rr_.left + 10.0, rr_.top + 7.0, rr_.right - 8.0, rr_.top + 21.0), GRAY);
        text(dc, br, val, if i == 2 { &f.sub } else { &f.val }, rf(rr_.left + 10.0, rr_.top + 21.0, rr_.right - 8.0, rr_.top + 43.0), WHITE);
        if i == 2 {
            text(dc, br, &format!("↑ {}", rate(st.st.up)), &f.small, rf(rr_.left + 10.0, rr_.top + 38.0, rr_.right - 8.0, rr_.top + 52.0), GRAY);
        }
        spark(dc, br, d, rf(rr_.left + 10.0, rr_.top + 54.0, rr_.right - 10.0, rr_.bottom - 8.0), *mx, *c);
    }
}

unsafe fn draw_medio_body(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF) {
    let st = s();
    match st.tab {
        TAB_HOME => draw_medio_home(dc, br, b),
        TAB_TIMER => draw_medio_timer(dc, br, b),
        TAB_CLIP => draw_medio_clip(dc, br, b),
        TAB_SHELF => draw_medio_shelf(dc, br, b),
        TAB_IA => {
            let k = ((b.right - b.left - 24.0) / OPEN_W).min((MEDIO_H - 36.0) / BODY_H).clamp(1.0, 1.28);
            escalado(dc, k, b.left + ((b.right - b.left) - OPEN_W * k) / 2.0, b.top + 28.0, || draw_assist(dc, br, rf(0.0, -head_h(), OPEN_W, BODY_H), 0.0));
        }
        TAB_CLAUDE => {
            let k = ((b.right - b.left - 24.0) / OPEN_W).min((MEDIO_H - 36.0) / BODY_H).clamp(1.0, 1.28);
            escalado(dc, k, b.left + ((b.right - b.left) - OPEN_W * k) / 2.0, b.top + 28.0, || draw_claude(dc, br, rf(0.0, -head_h(), OPEN_W, BODY_H), 0.0));
        }
        _ => draw_medio_stats(dc, br, b),
    }
}

/// a ilha compacta: desenha a aba atual (com desfoque gaussiano em tempo real quando o menu de abas abre) e o botão
/// redondo no canto superior direito que expande as demais abas para a esquerda
unsafe fn draw_medio(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, b: RectF, t: f64) {
    let st = s();
    let menu_on = ia().medio_menu;
    let m = mola_k(K_MEDIO_MENU, if menu_on { 1.0 } else { 0.0 }, 0.30, 0.78, 0.005, Some(0.0)).clamp(0.0, 1.0);
    let mut old = Default::default();
    dc.GetTransform(&mut old);
    let eb = anim::ease_out(((t - 40.0) / 210.0).clamp(0.0, 1.0) as f32);
    let et = anim::ease_out(((anim::now() - st.tab_at) / 200.0).clamp(0.0, 1.0) as f32);
    let e = eb.min(et);
    let hits_start = st.hits.len();
    let draw_with_anim = |target_dc: &ID2D1DeviceContext, target_br: &ID2D1SolidColorBrush, base_xf: &comum::windows::Foundation::Numerics::Matrix3x2| {
        if e < 1.0 {
            let k = 0.96 + 0.04 * eb;
            let c = pt((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0);
            target_dc.SetTransform(&mat::mul(&mat::mul(&mat::scale(k, k, c.x, c.y), &mat::trans(st.tab_dir * (1.0 - et) * 18.0, -(1.0 - eb) * 6.0)), base_xf));
            layer_op(target_dc, e, None, None, INF);
        }
        draw_medio_body(target_dc, target_br, b);
        if e < 1.0 {
            target_dc.PopLayer();
            target_dc.SetTransform(base_xf);
        }
    };
    let mut blurred = false;
    if m > 0.02 {
        // renderiza o corpo num CommandList via DeviceContext auxiliar para aplicar GaussianBlur sem conflitar com o PushLayer do paint_on
        if let Ok(dev) = dc.GetDevice() {
            if let (Ok(dc2), Ok(cl)) = (dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE), dc.CreateCommandList()) {
                if let Ok(br2) = dc2.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) {
                    let (mut dx, mut dy) = (96.0f32, 96.0f32);
                    dc.GetDpi(&mut dx, &mut dy);
                    dc2.SetDpi(dx, dy);
                    dc2.SetTarget(&cl);
                    dc2.BeginDraw();
                    dc2.SetTransform(&old);
                    draw_with_anim(&dc2, &br2, &old);
                    let _ = dc2.EndDraw(None, None);
                    let _ = cl.Close();
                    if let Ok(blur) = dc.CreateEffect(&CLSID_D2D1GaussianBlur) {
                        blur.SetInput(0, &cl, true);
                        let esc = if old.M11 > 0.0 { old.M11 } else { 1.0 };
                        let sigma = 11.5 * m * esc;
                        let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sigma.to_le_bytes());
                        let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32).to_le_bytes());
                        let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes());
                        if let Ok(out) = blur.GetOutput() {
                            dc.SetTransform(&mat::ident());
                            dc.DrawImage(&out, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                            dc.SetTransform(&old);
                            blurred = true;
                        }
                    }
                }
            }
        }
    }
    if !blurred {
        draw_with_anim(dc, br, &old);
    }
    if m > 0.02 {
        // véu escuro translúcido sobre o fundo desfocado para destacar os botões circulares
        br.SetColor(&tinta(&col(0.0, 0.0, 0.0, (if blurred { 0.30 } else { 0.68 }) * m)));
        dc.FillRectangle(&b, br);
    }
    if menu_on {
        // descarta hits do conteúdo desfocado e captura clique fora dos botões para fechar o menu
        st.hits.truncate(hits_start);
        add_hit(HitId::MedioBg, b, 0);
    }
    // botão circular no canto superior direito + faixa de abas que se abre para a esquerda
    const TAB_SYM: [&str; TAB_N] = ["music.note", "timer", "paperclip", "folder.fill", "chart.bar.fill", "sparkles", "flow.logo", "bolt.fill", "record.circle", "claude.spark", "gauge.with.dots.needle.67percent"];
    let (ax, ay, rad) = (b.right - 30.0, b.top + 32.0, 15.5f32);
    if m > 0.02 {
        // ordem das demais abas (da direita para a esquerda a partir da aba ativa) + engrenagem de Ajustes no fim
        let mut outros: Vec<Option<usize>> = Vec::with_capacity(TAB_N + 1);
        for i in [TAB_SHELF, TAB_STATS, TAB_CLIP, TAB_TIMER, TAB_HOME, TAB_IA, TAB_CLAUDE] {
            if i == st.tab || (i == TAB_IA && !ia().on) || (i == TAB_CLAUDE && !claude_on()) {
                continue;
            }
            outros.push(Some(i));
        }
        outros.push(None); // engrenagem de Ajustes
        let step = 38.0 * m;
        for (idx, item) in outros.iter().enumerate() {
            let cx = ax - (idx as f32 + 1.0) * step;
            let rr_ = around(cx, ay, rad * 2.0, rad * 2.0);
            let is_hov = match item {
                Some(i) => hover(HitId::MedioTab, *i as i32),
                None => hover(HitId::Gear, 0),
            };
            br.SetColor(&tinta(&col(0.08, 0.08, 0.10, (if is_hov { 0.78 } else { 0.48 }) * m)));
            dc.FillEllipse(&ell(pt(cx, ay), rad, rad), br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, (if is_hov { 0.55 } else { 0.28 }) * m)));
            dc.DrawEllipse(&ell(pt(cx, ay), rad, rad), br, 1.0, None);
            let ic_col = col(1.0, 1.0, 1.0, 0.94 * m);
            match item {
                Some(i) => {
                    br.SetColor(&tinta(&ic_col));
                    if !simbolo::draw(&dc.cast().unwrap(), TAB_SYM[*i], around(cx, ay, 14.0, 14.0), &br.cast().unwrap()) {
                        glyph(dc, br, TAB_GLYPH[*i], &fonts().icon_s, rr_, ic_col);
                    }
                    if menu_on {
                        add_hit(HitId::MedioTab, rr_, *i as i32);
                    }
                }
                None => {
                    sym(dc, br, "gearshape.fill", around(cx, ay, 13.5, 13.5), ic_col);
                    if menu_on {
                        add_hit(HitId::Gear, rr_, 0);
                    }
                }
            }
        }
    }
    // botão âncora (aba ativa): escuro com borda quando fechado; círculo branco sólido com ícone preto quando aberto
    let anchor_r = around(ax, ay, rad * 2.0, rad * 2.0);
    let hov_btn = hover(HitId::MedioBtn, 0);
    let fill_a = if m > 0.02 { 0.08 + 0.86 * m } else if hov_btn { 0.16 } else { 0.07 };
    let fill_c = col(1.0, 1.0, 1.0, fill_a);
    br.SetColor(&tinta(&fill_c));
    dc.FillEllipse(&ell(pt(ax, ay), rad, rad), br);
    br.SetColor(&tinta(&col(1.0, 1.0, 1.0, if m > 0.5 { 0.95 } else if hov_btn { 0.45 } else { 0.24 })));
    dc.DrawEllipse(&ell(pt(ax, ay), rad, rad), br, 1.0, None);
    let ic_v = 1.0 - 0.92 * m;
    let ic_col = col(ic_v, ic_v, ic_v, 1.0);
    br.SetColor(&tinta(&ic_col));
    let tab_i = st.tab.min(TAB_N - 1);
    if !simbolo::draw(&dc.cast().unwrap(), TAB_SYM[tab_i], around(ax, ay, 14.5, 14.5), &br.cast().unwrap()) {
        glyph(dc, br, TAB_GLYPH[tab_i], &fonts().icon_s, anchor_r, ic_col);
    }
    add_hit(HitId::MedioBtn, anchor_r, 0);
}
unsafe fn draw_content(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, m: Mode, t: f64) {
    let st = s();
    let f = fonts();
    let mut b = box_of(m);
    let inset = if notch() { size_of(m).rt } else { 0.0 }; // no notch, as orelhas ficam fora do corpo
    b.left += inset;
    b.right -= inset;
    let closed_h = if notch() { st.bar_pt } else { PILL_H };
    let cy = b.top + closed_h / 2.0;
    let wing_l = b.left + if notch() { 6.0 } else { 4.0 };
    let wing_r = b.right - if notch() { 8.0 } else { 7.0 } - if st.priv_ != 0 { 18.0 } else { 0.0 };
    let closed_box = rf(b.left, b.top, b.right - if notch() { 2.0 } else { 0.0 }, b.top + closed_h);
    match m {
        Mode::CaptureTools => draw_capture_tools(dc, br, b),
        Mode::Idle => {
            if notch() {
                draw_boring_idle(dc, br, b, cy);
            } else if ia().mascote {
                // o mascote no canto esquerdo (cenas: TM_PISCA); depois de 10 min sem mexer no PC, dorme
                let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
                let dorme = GetLastInputInfo(&mut li).as_bool() && GetTickCount().wrapping_sub(li.dwTime) > 10 * 60 * 1000;
                draw_mascote(dc, br, pt(wing_l + 10.0, cy), 18.0f32.min(closed_h - 5.0), if dorme { Humor::Dormindo } else { Humor::Parado }, 0.0, Adereco::Nada, -1.0);
            }
            if st.flow.recording {
                draw_flow_wing(dc, br, closed_box, wing_r, cy);
            }
            if t3_active() {
                let left = wing_l + if !notch() && ia().mascote { 22.0 } else { 0.0 };
                let right = (left + 154.0).min(wing_r);
                draw_t3_idle_strip(dc, br, rf(left, closed_box.top, right, closed_box.bottom), left, right, cy);
            }
            draw_priv_dot(dc, br, closed_box)
        }
        Mode::Ia => draw_ia(dc, br, b),
        Mode::FlowLive => draw_flow_live(dc, br, b),
        Mode::T3Prompt => draw_t3_prompt(dc, br, b),
        Mode::Claude => draw_claude_fechada(dc,br,wing_l,wing_r,cy,closed_h),
        Mode::Media | Mode::Timer => {
            if m == Mode::Media {
                // com o mascote: ele de fones ao lado da capa, balançando a cabeça (como no vídeo)
                let mut ax = wing_l;
                if ia().mascote && !notch() {
                    draw_mascote(dc, br, pt(wing_l + 9.0, cy), 17.0f32.min(closed_h - 6.0), Humor::Parado, 0.0, if st.m.playing { Adereco::Musica } else { Adereco::Nada }, -1.0);
                    ax = wing_l + 21.0;
                }
                let side = if notch() { (closed_h - 12.0).max(8.0) } else { 16.0 };
                if !boring_art_morph_active() { draw_art(dc, br, rf(ax, cy - side / 2.0, ax + side, cy + side / 2.0), 4.0); }
                if notch() && st.m.has { add_hit(HitId::Art, rf(ax - 3.0, cy - side / 2.0 - 4.0, ax + side + 3.0, cy + side / 2.0 + 4.0), 0); }
            } else {
                // fechada: o anel do que falta em volta do ícone do timer (com o mascote ao lado, apontando)
                let mut rx = wing_l;
                if ia().mascote {
                    draw_mascote(dc, br, pt(wing_l + 9.0, cy), 17.0f32.min(closed_h - 6.0), Humor::Parado, 0.0, Adereco::Aponta, -1.0);
                    rx = wing_l + 22.0;
                }
                ring(dc, br, pt(rx + 8.0, cy), 8.0, if st.t_total > 0.0 { (timer_left() / st.t_total) as f32 } else { 0.0 }, 1.6);
                if st.t_paused {
                    sym(dc, br, "pause.fill", rf(rx + 5.0, cy - 3.5, rx + 11.0, cy + 3.5), GRAY);
                } else if ia().mascote {
                    // um ponteiro contando os segundos dentro do anel
                    let a = ((anim::now() / 1000.0) % 60.0) as f32 / 60.0 * std::f32::consts::TAU;
                    br.SetColor(&tinta(&ORANGE));
                    dc.DrawLine(pt(rx + 8.0, cy), pt(rx + 8.0 + a.sin() * 5.0, cy - a.cos() * 5.0), br, 1.4, redondo().as_ref());
                } else {
                    sym(dc, br, "timer", rf(rx + 3.0, cy - 5.0, rx + 13.0, cy + 5.0), ORANGE);
                }
            }
            if st.t_run {
                text(dc, br, &clock(timer_left() / 1000.0), &f.wing_r, rf(wing_r - 60.0, cy - 8.0, wing_r, cy + 8.0), if st.t_paused { GRAY } else { ORANGE });
            } else if claude_ativo() {
                // música tocando e o Claude trabalhando: a estrela no lugar das barrinhas
                claude_spark(dc, br, pt(wing_r - 8.0, cy), (closed_h * 0.32).clamp(5.0, 7.0), CLAUDE_COR, claude_tempo());
            } else {
                draw_bars(dc, br, rf(wing_r - 18.0, cy - 6.0, wing_r, cy + 6.0));
            }
            if t3_active() {
                draw_t3_wing(dc, br, closed_box, if st.t_run { wing_r - 65.0 } else { wing_r - 24.0 }, cy);
            }
            draw_priv_dot(dc, br, closed_box);
        }
        Mode::Hud => {
            if notch() && matches!(st.hud, Hud::Vol | Hud::Bri) {
                draw_boring_hud(dc, br, b, cy, true);
                return;
            }
            let rr = b.right - if notch() { 10.0 } else { 11.0 };
            match st.hud {
                Hud::Vol => {
                    let v = if st.mute { 0.0 } else { st.vol };
                    let n = if st.mute || v < 0.001 {
                        "speaker.slash.fill"
                    } else if v < 0.34 {
                        "speaker.wave.1.fill"
                    } else if v < 0.67 {
                        "speaker.wave.2.fill"
                    } else {
                        "speaker.wave.3.fill"
                    };
                    sym(dc, br, n, rf(wing_l + 2.0, cy - 5.5, wing_l + 19.0, cy + 5.5), WHITE);
                    draw_progress(dc, br, rf((rr - 120.0).max(wing_l + 28.0), cy - if notch() { 3.0 } else { 2.0 }, rr, cy + if notch() { 3.0 } else { 2.0 }), v);
                }
                Hud::Bri => {
                    sym(dc, br, if st.bri < 0.5 { "sun.min" } else { "sun.max.fill" }, rf(wing_l + 2.0, cy - 7.0, wing_l + 16.0, cy + 7.0), WHITE);
                    draw_progress(dc, br, rf((rr - 120.0).max(wing_l + 28.0), cy - if notch() { 3.0 } else { 2.0 }, rr, cy + if notch() { 3.0 } else { 2.0 }), st.bri);
                }
                Hud::Caps => {
                    let c = if st.caps { GREEN } else { GRAY };
                    sym(dc, br, "keyboard.fill", rf(wing_l + 2.0, cy - 5.5, wing_l + 19.0, cy + 5.5), c);
                    text(dc, br, &if st.caps { "Caps Lock".to_string() } else { tr("Caps Lock desligado") }, &f.wing_r, rf(rr - 130.0, cy - 8.0, rr, cy + 8.0), c);
                }
                Hud::Shot => {
                    sym(dc, br, "camera.fill", rf(wing_l + 2.0, cy - 6.0, wing_l + 18.0, cy + 6.0), WHITE);
                    text(dc, br, &tr(if st.shot_clip { "Captura copiada" } else { "Captura feita" }), &f.wing_r, rf(rr - 150.0, cy - 8.0, rr, cy + 8.0), WHITE);
                }
                Hud::Copy => {
                    sym(dc, br, if st.copy_files { "folder.fill" } else { "checkmark" }, rf(wing_l + 2.0, cy - 6.0, wing_l + 16.0, cy + 6.0), GREEN);
                    text(dc, br, &tr("Copiado"), &f.wing_r, rf(rr - 120.0, cy - 8.0, rr, cy + 8.0), WHITE);
                }
                Hud::Peripheral => {
                    let (name, icon, level, details) = &st.peripheral;
                    let y = b.bottom - 30.0;
                    let x = b.left + 32.0;
                    let accent = if *level < 0 { WHITE } else if *level <= 20 { RED } else { GREEN };
                    br.SetColor(&col(accent.r,accent.g,accent.b,0.18));
                    dc.FillEllipse(&ell(pt(x,y),20.0,20.0),br);
                    sym(dc, br, if icon.is_empty() { "bluetooth" } else { icon },rf(x-11.0,y-11.0,x+11.0,y+11.0),accent);
                    let left = x + 31.0;
                    text(dc, br, name, &f.title, rf(left,y-19.0,rr-44.0,y+1.0),WHITE);
                    let low = match comum::idioma::code() {"es"=>"Batería baja","pt"=>"Bateria baixa",_=>"Low battery"};
                    let low = if *level > 20 { match idioma::code() { "es"=>"Conectado", "pt"=>"Conectado", _=>"Connected" } } else { low };
                    let caption = if *level < 0 { match idioma::code() { "es"=>"Desconectado", "pt"=>"Desconectado", _=>"Disconnected" }.to_string() } else if details.is_empty() { format!("{low}  ·  {level}%") } else { details.clone() };
                    text(dc, br, &caption, &f.sub, rf(left,y+1.0,rr-40.0,y+20.0),accent);
                    if *level >= 0 { draw_boring_device_ring(dc,br,pt(rr-21.0,y),*level); }
                }
                Hud::Aviso => {
                    sym(dc, br, "checkmark", rf(wing_l + 2.0, cy - 6.0, wing_l + 16.0, cy + 6.0), GREEN);
                    text(dc, br, &st.aviso_txt, &f.wing_r, rf((rr - 140.0).max(wing_l + 22.0), cy - 8.0, rr, cy + 8.0), WHITE);
                }
                Hud::Bat => {
                    if st.has_battery && (0..=100).contains(&st.bat_pct) { mark_menu_status(STATUS_BATTERY); }
                    let c = if st.bat_pct <= 20 {
                        RED
                    } else if st.bat_ac && st.saver {
                        col(1.0, 0.55, 0.08, 1.0)
                    } else if st.bat_ac {
                        GREEN
                    } else if st.bat_pct <= 20 {
                        RED
                    } else {
                        WHITE
                    };
                    if st.bat_ac {
                        let t = (GetTickCount64().saturating_sub(st.charge_start) as f32 / 2200.0).min(1.0);
                        let envelope = (t * std::f32::consts::PI).sin().max(0.0);
                        for i in 0..72 {
                            let u = i as f32 / 71.0;
                            let x = b.left + 12.0 + u * (b.right - b.left - 24.0);
                            let wave = (-32.0 * (u - 1.5*t + 0.25).powi(2)).exp() * envelope;
                            let y = cy + (u * 10.0 - t * 15.0).sin() * wave * 4.0;
                            br.SetColor(&col(c.r,c.g,c.b,0.11*wave));
                            dc.FillEllipse(&ell(pt(x,y), 7.0, 4.0+wave*5.0), br);
                        }
                    }
                    sym(dc, br, if st.bat_ac { "bolt.fill" } else { "battery.50percent" }, rf(wing_l + 2.0, cy - 6.5, wing_l + if st.bat_ac { 12.0 } else { 24.0 }, cy + 6.5), c);
                    text(dc, br, &format!("{}%", st.bat_pct), &f.wing_r, rf(rr - 60.0, cy - 8.0, rr, cy + 8.0), c);
                }
            }
        }
        Mode::Peek => {
            let top = b.top + if notch() { st.bar_pt } else { 0.0 };
            let h = b.bottom - top;
            if st.peek.ola {
                // o "olá" escrito da esquerda para a direita, como a caneta do Mac
                if st.tf_ola.is_none() {
                    let tf = ui::format_face("Segoe Script", 26.0, DWRITE_FONT_WEIGHT_NORMAL);
                    let _ = comum::cjk::alinhar(&tf, DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let _ = comum::cjk::quebrar(&tf, DWRITE_WORD_WRAPPING_NO_WRAP);
                    st.tf_ola = Some(tf);
                }
                let e = if anim::reduce_motion() { 1.0 } else { anim::ease_out(((t - 160.0) / 1150.0).clamp(0.0, 1.0) as f32) };
                if e <= 0.0 {
                    return;
                }
                let trr = rf(b.left + 10.0, top - 2.0, b.right - 10.0, top + h - 4.0);
                dc.PushAxisAlignedClip(&rf(trr.left, trr.top - 10.0, trr.left + (trr.right - trr.left) * e, trr.bottom + 10.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                text(dc, br, &st.peek.title.clone(), st.tf_ola.as_ref().unwrap(), trr, WHITE);
                dc.PopAxisAlignedClip();
                return;
            }
            let icy = top + h / 2.0 - if notch() { 3.0 } else { 0.0 };
            let ic = around(b.left + 30.0, icy, 32.0, 32.0);
            let pc_ = st.peek.color;
            br.SetColor(&tinta(&col(pc_.r, pc_.g, pc_.b, 0.22)));
            dc.FillEllipse(&ell(pt((ic.left + ic.right) / 2.0, icy), 16.0, 16.0), br);
            // as espiadas em símbolos SF (download, timer, T3 Code); o resto continua no glifo
            let ic_center = around((ic.left + ic.right) / 2.0, icy, 15.0, 15.0);
            let drew_sym = if st.peek.sym == "flow.logo" {
                br.SetColor(&tinta(&pc_));
                draw_flow_logo(dc, br, ic_center);
                true
            } else if !st.peek.sym.is_empty() {
                br.SetColor(&tinta(&pc_));
                simbolo::draw(&dc.cast().unwrap(), st.peek.sym, ic_center, &br.cast().unwrap())
            } else {
                false
            };
            if !drew_sym {
                match st.peek.glyph {
                    0xE896 => sym(dc, br, "arrow.down.circle.fill", ic_center, pc_),
                    0xE916 => sym(dc, br, "timer", ic_center, pc_),
                    0 => sym(dc, br, "bell.badge.fill", ic_center, pc_),
                    g => glyph(dc, br, g, &f.icon_s, ic, pc_),
                }
            }
            let (x, rr) = (ic.right + 10.0, b.right - 16.0);
            let sub = !st.peek.sub.is_empty();
            let ty = if sub { icy - 16.0 } else { icy - 8.0 };
            text(dc, br, &st.peek.title.clone(), &f.title, rf(x, ty, rr, ty + 17.0), WHITE);
            if sub {
                text(dc, br, &st.peek.sub.clone(), &f.sub, rf(x, ty + 17.0, rr, ty + 32.0), GRAY);
            }
        }
        Mode::Open if ia().grande => draw_painel(dc, br, b, t),
        Mode::Open if ia().medio => draw_medio(dc, br, b, t),
        Mode::Open => {
            let mut old = Default::default();
            dc.GetTransform(&mut old);
            let eh = anim::ease_out(((t - 30.0) / 170.0).clamp(0.0, 1.0) as f32);
            if eh < 1.0 {
                layer_op(dc, eh, None, None, INF);
            }
            draw_header(dc, br, b);
            if eh < 1.0 {
                dc.PopLayer();
            }
            let y0 = b.top + head_h() + if notch() { 2.0 } else { 4.0 };
            // o corpo entra descendo 8 e crescendo de 96%; ao trocar de aba, desliza para o lado
            let eb = anim::ease_out(((t - 70.0) / 230.0).clamp(0.0, 1.0) as f32);
            let et = anim::ease_out(((anim::now() - st.tab_at) / 220.0).clamp(0.0, 1.0) as f32);
            let e = eb.min(et);
            if e < 1.0 {
                let k = 0.96 + 0.04 * eb;
                let c = pt((b.left + b.right) / 2.0, y0);
                dc.SetTransform(&mat::mul(&mat::mul(&mat::scale(k, k, c.x, c.y), &mat::trans(st.tab_dir * (1.0 - et) * 22.0, -(1.0 - eb) * 8.0)), &old));
                layer_op(dc, e, None, None, INF);
            }
            match st.tab {
                TAB_HOME => draw_home(dc, br, b, y0),
                TAB_TIMER => draw_timer(dc, br, b, y0),
                TAB_CLIP => draw_clip(dc, br, b, y0),
                TAB_SHELF => draw_shelf(dc, br, b, y0),
                TAB_FLOW => draw_flow(dc, br, b, y0),
                TAB_CLAUDE => draw_claude(dc, br, b, y0),
                TAB_QUOTA => draw_ia_quota(dc, br, b, y0),
                TAB_T3 => draw_t3(dc, br, b, y0),
                TAB_CAPTURE => draw_capture_panel(dc, br, rf(b.left + 12.0, y0, b.right - 12.0, b.bottom - 12.0)),
                TAB_IA => draw_assist(dc, br, b, y0),
                _ => draw_stats(dc, br, b, y0),
            }
            if e < 1.0 {
                dc.PopLayer();
                dc.SetTransform(&old);
            }
        }
        Mode::Hidden => {}
    }
}
/// a forma: no notch, o entalhe com as orelhas côncavas em cima e cantos redondos embaixo; senão, a pílula/cartão
fn shape(p: RectF, rt: f32, rb: f32) -> Option<ID2D1Geometry> {
    shape_ex(p, rt, rb, false)
}
/// `aberto`: o notch sem a borda de cima (que fica colada no topo da tela), para o contorno (ilha_contorno)
fn shape_ex(p: RectF, rt: f32, rb: f32, aberto: bool) -> Option<ID2D1Geometry> {
    // Separate the open outline from the filled silhouette. Both are device independent.
    type ShapeEntry = ([f32; 6], bool, ID2D1Geometry);
    static SHAPES: Global<[Option<ShapeEntry>; 2]> = Global::new([None, None]);
    let key = [p.left, p.top, p.right, p.bottom, rt, rb];
    let is_notch = notch();
    let slot = &mut SHAPES.get()[aberto as usize];
    if let Some((bounds, style, geometry)) = slot {
        if *bounds == key && *style == is_notch { return Some(geometry.clone()); }
    }
    let geometry = make_shape(p, rt, rb, aberto)?;
    *slot = Some((key, is_notch, geometry.clone()));
    Some(geometry)
}
fn make_shape(p: RectF, rt: f32, rb: f32, aberto: bool) -> Option<ID2D1Geometry> {
    unsafe {
        if !notch() {
            let r = rb.min((p.bottom - p.top) / 2.0).min((p.right - p.left) / 2.0);
            return ui::d2d().CreateRoundedRectangleGeometry(&comum::rr(p, r, r)).ok().map(|g| g.cast().unwrap());
        }
        let g = ui::d2d().CreatePathGeometry().ok()?;
        let sk = g.Open().ok()?;
        let (l, r, bt) = (p.left, p.right, p.bottom);
        let rt = rt.clamp(0.0, (r - l) / 4.0);
        let rb = rb.clamp(0.0, (bt - p.top - rt).min((r - l - 2.0 * rt) / 2.0).max(0.0));
        let qb = |a: Ponto, b: Ponto| D2D1_QUADRATIC_BEZIER_SEGMENT { point1: a, point2: b };
        sk.BeginFigure(pt(l, p.top), if aberto { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED });
        sk.AddQuadraticBezier(&qb(pt(l + rt, p.top), pt(l + rt, p.top + rt)));
        sk.AddLine(pt(l + rt, bt - rb));
        sk.AddQuadraticBezier(&qb(pt(l + rt, bt), pt(l + rt + rb, bt)));
        sk.AddLine(pt(r - rt - rb, bt));
        sk.AddQuadraticBezier(&qb(pt(r - rt, bt), pt(r - rt, bt - rb)));
        sk.AddLine(pt(r - rt, p.top + rt));
        sk.AddQuadraticBezier(&qb(pt(r - rt, p.top), pt(r, p.top)));
        sk.EndFigure(if aberto { D2D1_FIGURE_END_OPEN } else { D2D1_FIGURE_END_CLOSED });
        sk.Close().ok()?;
        Some(g.cast().unwrap())
    }
}
/// contorno do painel do Leopard: desce pela esquerda, contorna a base e sobe pela direita (sem a borda de cima)
fn outline(p: RectF, rb: f32) -> Option<ID2D1PathGeometry> {
    unsafe {
        let g = ui::d2d().CreatePathGeometry().ok()?;
        let sk = g.Open().ok()?;
        let rb = rb.clamp(0.0, (p.bottom - p.top).min((p.right - p.left) / 2.0));
        let qb = |a: Ponto, b: Ponto| D2D1_QUADRATIC_BEZIER_SEGMENT { point1: a, point2: b };
        sk.BeginFigure(pt(p.left, p.top), D2D1_FIGURE_BEGIN_HOLLOW);
        sk.AddLine(pt(p.left, p.bottom - rb));
        sk.AddQuadraticBezier(&qb(pt(p.left, p.bottom), pt(p.left + rb, p.bottom)));
        sk.AddLine(pt(p.right - rb, p.bottom));
        sk.AddQuadraticBezier(&qb(pt(p.right, p.bottom), pt(p.right, p.bottom - rb)));
        sk.AddLine(pt(p.right, p.top));
        sk.EndFigure(D2D1_FIGURE_END_OPEN);
        sk.Close().ok()?;
        Some(g)
    }
}
fn boring_art_morph_active() -> bool {
    let st = s();
    notch() && st.tab == TAB_HOME && !st.hub_music && st.m.has && !anim::reduce_motion()
        && ((st.mode == Mode::Open && st.prev == Mode::Media) || (st.mode == Mode::Media && st.prev == Mode::Open))
        && anim::now() - st.mode_at < 450.0
}
unsafe fn draw_boring_art_morph(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush) {
    if !boring_art_morph_active() { return; }
    let st = s();
    let closed = box_of(Mode::Media);
    let open = box_of(Mode::Open);
    let side = (st.bar_pt - 12.0).max(8.0);
    let closed_x = closed.left + size_of(Mode::Media).rt + 6.0;
    let closed_y = closed.top + st.bar_pt / 2.0 - side / 2.0;
    let open_x = open.left + size_of(Mode::Open).rt + 17.0;
    let (lado, desce) = boring_home_capa(boring_home_folga());
    let open_y = open.top + boring_header_h() + 4.0 + 17.0 + desce - st.panel_scroll;
    let width = (open.right - open.left) - (closed.right - closed.left);
    let t = if width.abs() > 0.1 { ((st.w.x - (closed.right - closed.left)) / width).clamp(0.0, 1.0) } else { 1.0 };
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let x = lerp(closed_x, open_x);
    let y = lerp(closed_y, open_y);
    let size = lerp(side, lado);
    draw_art(dc, br, rf(x, y, x + size, y + size), lerp(4.0, 13.0));
}
fn shape_rect() -> RectF {
    let st = s();
    let (w, h, top) = (st.w.x.max(1.0), st.h.x.max(1.0), top_off());
    rf((wmax() - w) / 2.0, top, (wmax() + w) / 2.0, top + h)
}
/// o recorte da janela para a forma atual (px da janela)
fn rgn_alvo() -> RECT {
    let st = s();
    let k = sc();
    let p = shape_rect();
    let m = if notch() && st.theme != Theme::Leopard { 1.0 } else { 4.0 };
    let esq = bolhas_faixa().map_or(p.left, |f| f.left.min(p.left));
    let r = RECT { left: ((esq - m) * k).floor() as i32, top: ((p.top - m).max(0.0) * k).floor() as i32, right: ((p.right + m) * k).ceil() as i32, bottom: ((p.bottom + m) * k).ceil() as i32 };
    if st.a.x < 0.05 && st.a.t == 0.0 {
        return RECT::default(); // sumindo: o clique já passa
    }
    r
}
fn set_region() {
    let st = s();
    if st.foto.is_some() {
        return;
    }
    let r = rgn_alvo();
    // com as bolhas: o corpo e a coluna delas, sem cobrir a barra de menus nem a mesa em volta
    let k = sc();
    let faixa = if r == RECT::default() { None } else { bolhas_faixa() };
    let coluna = faixa.map_or(RECT::default(), |f| RECT { left: (f.left * k).floor() as i32, top: (f.top * k).floor() as i32, right: (f.right * k).ceil() as i32, bottom: (f.bottom * k).ceil() as i32 });
    if r == st.rgn && coluna == bolhas().faixa {
        return;
    }
    st.rgn = r;
    bolhas().faixa = coluna;
    unsafe {
        use comum::windows::Win32::Graphics::Gdi::{CombineRgn, DeleteObject, RGN_OR};
        let g = CreateRectRgn(if faixa.is_some() { ((shape_rect().left - 1.0) * k).floor() as i32 } else { r.left }, r.top, r.right, r.bottom);
        if faixa.is_some() {
            let c = CreateRectRgn(coluna.left, coluna.top, coluna.right, coluna.bottom);
            CombineRgn(g, g, c, RGN_OR);
            let _ = DeleteObject(c);
        }
        SetWindowRgn(st.wnd, g, false);
    }
}
fn paint() {
    let st = s();
    if (st.wnd.0.is_null() && st.foto.is_none()) || !st.shown {
        return;
    }
    let k = sc();
    if let Some(fp) = st.foto {
        st.s.foto_pos = fp;
    }
    let Some(dc) = ui::gpu_begin(&mut st.s, (wmax() * k).round() as i32, (hmax() * k).round() as i32, k) else { return };
    // dispositivo da interface recriado (driver reiniciado, jogo, troca de placa): a capa do álbum e os ícones da
    // prateleira eram do dispositivo morto, e todo EndDraw falhava com 88990015 (recurso de outro dispositivo)
    let ger = ui::gpu_geracao();
    if st.ger_ui != ger {
        st.ger_ui = ger;
        st.art_gen_ui = u32::MAX;
        st.art = None;
        st.shelf_icons.clear();
    }
    if st.m.art_gen != st.art_gen_ui {
        st.art_gen_ui = st.m.art_gen;
        st.art = if st.m.art.is_empty() { None } else { ui::bitmap(&dc.cast().unwrap(), st.m.aw, st.m.ah, &st.m.art) };
    }
    FRAME_STATUS.store(0, Ordering::Relaxed);
    unsafe { paint_on(&dc) };
    // o buffer tem o tamanho máximo da Ilha (~1000x650 px), mas só a forma aparece: com a forma parada (o equalizador e
    // o relógio repintam ~20x/s com música), o DWM recompõe só ela e uma folga para a sombra, não o buffer inteiro
    let alvo = rgn_alvo();
    let sujo = if alvo == st.rgn && alvo.right > alvo.left && st.s.w == st.ultimo_w && st.s.h == st.ultimo_h {
        let f = (24.0 * k).round() as i32;
        Some(RECT { left: alvo.left - f, top: alvo.top - f, right: alvo.right + f, bottom: alvo.bottom + f })
    } else {
        None
    };
    st.ultimo_w = st.s.w;
    st.ultimo_h = st.s.h;
    ui::gpu_end_sujo(&mut st.s, sujo);
    set_region();
    vidro_pinta();
    let claims = FRAME_STATUS.load(Ordering::Relaxed);
    if PAINTED_STATUS.swap(claims, Ordering::Relaxed) != claims && st.foto.is_none() {
        menubar::notch_status_changed();
    }
}
unsafe fn paint_on(dc: &ID2D1DeviceContext) {
    LUZ.store(false, std::sync::atomic::Ordering::Relaxed);
    *BORING_DRAWN_MUSIC_QUEUE.get() = None;
    let st = s();
    static INK: Global<Option<(ID2D1DeviceContext, ID2D1SolidColorBrush)>> = Global::new(None);
    let ink = INK.get();
    if !ink.as_ref().is_some_and(|(ctx, _)| ctx.as_raw() == dc.as_raw()) {
        let Ok(brush) = dc.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) else { return };
        *ink = Some((dc.clone(), brush));
    }
    let Some((_, br)) = ink.as_ref() else { return };
    let br = br.clone();
    br.SetColor(&col(0.0, 0.0, 0.0, 1.0));
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let mut base = Default::default();
    dc.GetTransform(&mut base);
    let p = shape_rect();
    let alpha = st.a.x.clamp(0.0, 1.0);
    let geo = shape(p, st.rt.x.max(0.0), st.rb.x.max(0.0));
    let rad = st.rb.x.max(0.0).min((p.bottom - p.top) / 2.0).min((p.right - p.left) / 2.0);
    let pill = !notch();
    let wacos_open = painel_wacos_aberto() || st.mode == Mode::CaptureTools;
    let leo_notch = notch() && st.theme == Theme::Leopard && st.mode == Mode::FlowLive;
    if leo_notch && alpha > 0.01 && !wacos_open {
        if let Some(g) = &geo {
            // sombra do Leopard embaixo do painel (larga e macia)
            for i in (1..=5).rev() {
                let e = i as f32 * 1.4;
                dc.SetTransform(&mat::mul(&mat::trans(0.0, e), &base));
                br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.06 * alpha * (6 - i) as f32 / 5.0)));
                dc.DrawGeometry(g, &br, e * 1.6, None);
                dc.FillGeometry(g, &br, None);
            }
            dc.SetTransform(&base);
        }
    }
    if pill && alpha > 0.01 {
        // sombra suave em volta da pílula; no Leopard, a do HUD, mais forte
        let kk = if st.theme == Theme::Leopard { 1.6 } else { 1.0 };
        for i in (1..=4).rev() {
            let e = i as f32 * 1.6;
            br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.07 * kk * alpha * (5 - i) as f32 / 4.0)));
            dc.FillRoundedRectangle(&comum::rr(rf(p.left - e, p.top - e * 0.5, p.right + e, p.bottom + e * 1.3), rad + e, rad + e), &br);
        }
    }
    layer_op(dc, alpha, geo.clone(), None, INF);
    // o corpo: o notch é sempre preto; a pílula muda com o tema
    let mut fill = col(0.0, 0.0, 0.0, 1.0);
    if pill && glassy() {
        fill = col(0.055, 0.055, 0.065, 0.95);
    }
    if pill && st.theme == Theme::Leopard {
        fill = col(0.10, 0.10, 0.11, 0.90);
    }
    // o painel grande no estilo Ilha: preto sólido como no Tahoe, sem o brilho de vidro em cima (01/12/2026: no Golden
    // Gate ficava cinza translúcido, com cara de Leopard)
    // (mesmo dia: a pílula fechada também, "deixe o preto todo preto": nada de brilho nem cinza fora do Leopard)
    let painel_grande = pill && st.theme != Theme::Leopard;
    if painel_grande {
        fill = col(0.0, 0.0, 0.0, 1.0);
    }
    if (is_sobrio() || st.mode == Mode::FlowLive) && !usa_vidro() {
        fill = hexcor(0x101012, 0.98);
    }
    // issue #468: com o fundo de vidro, o corpo fica preto fechado (música, avisos, volume) e só vira vidro ao expandir:
    // o preto some aos poucos por cima do vidro (st.vid), junto com a forma abrindo (07/12/2026: "tem que ficar preto
    // ainda, só quando expande que fica em liquid glass"). Na foto (+vidro no estilo), o vidro é o papel de parede
    // desfocado do modo foto, por baixo do preto
    let gv = vidro_k();
    if gv > 0.0 {
        if st.foto.is_some() {
            crate::backdrop::foto_vidro(dc, rf(p.left, p.top - 1.0, p.right, p.bottom), 0.0, vidro_tinta());
        }
        fill.a *= 1.0 - gv;
    }
    if wacos_open {
        fill = hexcor(0x111417, 1.0);
    }
    bolhas().cor = fill;
    // o tema Claro: daqui para baixo, com o painel grande aberto, as cores passam pela tinta clara
    LUZ.store(!notch() && visual_ilha() == 4 && st.mode == Mode::Open && ia().grande, std::sync::atomic::Ordering::Relaxed);
    br.SetColor(&tinta(&fill));
    let grad = |a: Ponto, b: Ponto, stops: &[(f32, Cor)]| -> Option<ID2D1LinearGradientBrush> {
        let s_: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: *c }).collect();
        let gs = rt.CreateGradientStopCollection(&s_, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
        rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: a, endPoint: b }, None, &gs).ok()
    };
    let body = rf(p.left, p.top - 1.0, p.right, p.bottom);
    if leo_notch && !wacos_open {
        // grafite do HUD: degradê de cima para baixo, e o verniz Aqua na faixa da barra de menus
        match grad(pt(0.0, p.top), pt(0.0, (p.top + st.bar_pt * 1.4).max(p.bottom)), &[(0.0, col(0.24, 0.24, 0.26, 0.96)), (0.22, col(0.13, 0.13, 0.14, 0.95)), (1.0, col(0.07, 0.07, 0.08, 0.95))]) {
            Some(lg) => dc.FillRectangle(&body, &lg),
            None => dc.FillRectangle(&body, &br),
        }
        let band = st.bar_pt.min(p.bottom - p.top);
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.11)));
        dc.FillRectangle(&rf(p.left, p.top, p.right, p.top + band / 2.0), &br);
        if p.bottom - p.top > st.bar_pt + 6.0 {
            // aberto: a faixa vira a barra de título do HUD, com o filete embaixo
            br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.55)));
            dc.FillRectangle(&rf(p.left, p.top + band, p.right, p.top + band + 1.0), &br);
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.09)));
            dc.FillRectangle(&rf(p.left, p.top + band + 1.0, p.right, p.top + band + 2.0), &br);
        }
    } else {
        dc.FillRectangle(&body, &br);
    }
    if gv > 0.0 && st.foto.is_none() {
        // a borda do vidro é o recorte da janela de vidro (sem suavização): um fio da tinta por dentro esconde os degraus
        if let Some(g) = &geo {
            let mut t = vidro_tinta();
            t.a *= gv;
            br.SetColor(&tinta(&t));
            dc.DrawGeometry(g, &br, 1.5, None);
        }
    }
    if pill && !painel_grande && !wacos_open {
        if st.theme == Theme::Leopard {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.13)));
            dc.FillRectangle(&rf(p.left, p.top, p.right, p.top + 11f32.min((p.bottom - p.top) / 2.0)), &br);
        } else {
            let strength = match st.theme {
                Theme::Golden => 0.18,
                Theme::Tahoe => 0.14,
                _ => 0.10,
            };
            if let Some(lg) = grad(pt(0.0, p.top), pt(0.0, p.top + 26f32.min((p.bottom - p.top) * 0.6)), &[(0.0, col(1.0, 1.0, 1.0, strength)), (1.0, col(1.0, 1.0, 1.0, 0.0))]) {
                dc.FillRectangle(&p, &lg);
            }
        }
    }
    // conteúdo: o anterior some em 70 ms enquanto o novo já começa a aparecer
    let t = anim::now() - st.mode_at;
    let layer = |m: Mode, a: f32, tm: f64| {
        if a <= 0.01 || m == Mode::Hidden {
            return;
        }
        let open = m == Mode::Open;
        let k = if open { 1.0 } else { 0.92 + 0.08 * a };
        let b = box_of(m);
        dc.SetTransform(&mat::mul(&mat::scale(k, k, (b.left + b.right) / 2.0, b.top + if notch() { s().bar_pt / 2.0 } else { PILL_H / 2.0 }), &base));
        if !open {
            layer_op(dc, a, None, None, INF);
        }
        draw_content(dc, &br, m, tm);
        if !open {
            dc.PopLayer();
        }
        dc.SetTransform(&base);
    };
    if t < 70.0 {
        layer(st.prev, 1.0 - (t / 70.0) as f32, 1e9);
    }
    st.hits.clear();
    let delay = if st.mode == Mode::Open {
        0.0
    } else if matches!(st.prev, Mode::Open | Mode::Peek | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools) {
        110.0
    } else {
        40.0
    };
    layer(st.mode, anim::ease_out(((t - delay) / 200.0).clamp(0.0, 1.0) as f32), t);
    draw_boring_art_morph(dc, &br);
    let line = if leo_notch && !wacos_open { outline(p, st.rb.x.max(0.0)) } else { None };
    if let Some(l) = &line {
        br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.22)));
        dc.DrawGeometry(l, &br, 2.0, None);
    }
    dc.PopLayer();
    if let Some(l) = &line {
        // o contorno escuro por fora, para o painel não sumir na barra clara
        br.SetColor(&tinta(&col(0.0, 0.0, 0.0, 0.40 * alpha)));
        dc.DrawGeometry(l, &br, 1.0, None);
    }
    if pill && alpha > 0.01 {
        if glassy() && !wacos_open {
            liquid::rim(&rt, p, rad, true, if st.theme == Theme::Golden { 1.0 } else { 0.8 }, 0.35, -1.0, -1.0);
        } else {
            let edge = if wacos_open { hexcor(0x30373d, 0.95 * alpha) } else { col(1.0, 1.0, 1.0, if st.theme == Theme::Leopard { 0.32 } else { 0.13 } * alpha) };
            br.SetColor(&tinta(&edge));
            let r2 = (rad - 0.5).max(0.0);
            dc.DrawRoundedRectangle(&comum::rr(rf(p.left + 0.5, p.top + 0.5, p.right - 0.5, p.bottom - 0.5), r2, r2), &br, 1.0, None);
        }
    }
    // Discord (3mk, 05/12/2026: "make the notch outlined with white line"): ilha_contorno, desligado por padrão. Um fio
    // de 1 px claro que segue a forma em todos os estados (a mesma geometria animada do corpo); no notch, sem a borda de
    // cima, que fica colada no topo da tela. Meio pixel para dentro, para não ser cortado pela região da janela
    if CONTORNO.load(Ordering::Relaxed) && alpha > 0.01 {
        let px1 = 1.0 / sc().max(0.5);
        let q = rf(p.left + px1 / 2.0, p.top, p.right - px1 / 2.0, p.bottom - px1 / 2.0);
        if let Some(g) = shape_ex(q, st.rt.x.max(0.0), (st.rb.x - px1 / 2.0).max(0.0), true) {
            br.SetColor(&tinta(&col(1.0, 1.0, 1.0, 0.55 * alpha)));
            dc.DrawGeometry(&g, &br, px1, None);
        }
    }
    draw_bolhas(dc, &br, alpha);
}
// One timing sample per shell launch. Record no media or calendar content.
fn sample_card_frame(start: f64, end: f64) {
    static SAMPLE: Global<(f64, usize, f64, f64, [u32; 64])> = Global::new((0.0, 0, 0.0, 0.0, [0; 64]));
    let (last, count, sum, render, intervals) = SAMPLE.get();
    if *count >= 240 { return; }
    let dt = start - *last;
    *last = start;
    if dt <= 0.0 || dt > 500.0 { return; }
    *count += 1;
    *sum += dt;
    *render += end - start;
    intervals[(dt.round() as usize).min(63)] += 1;
    if *count == 240 {
        let mut total = 0;
        let p95 = intervals.iter().position(|v| { total += *v; total >= 228 }).unwrap_or(63);
        log!("Music card: 240 frame intervals, {:.1} fps submitted, p95 {} ms, mean draw {:.2} ms", 240000.0 / *sum, p95, *render / 240.0);
    }
}

pub fn foto_repinta() {
    if s().foto.is_some() { paint(); }
}

fn frame() {
    let st = s();
    let now = anim::now();
    let dt = (now - st.frame_at).clamp(1.0, 50.0) as f32;
    st.frame_at = now;
    // abrindo: a mola com um pulinho; fechando: sem quicar; troca de atividade fechada: firme
    // (01/12/2026: "mais bouncy, com molas") abrir quica mais; fechar dá um tiquinho de quique; o resto, leve
    let (mut resp, mut damp) = match st.spring_kind {
        1 => (0.5, 0.64),
        2 => (0.42, 0.86),
        _ => (0.36, 0.72),
    };
    if st.theme == Theme::Leopard {
        resp = if st.spring_kind == 1 { 0.36 } else { 0.32 };
        damp = 1.0;
    }
    // Match Boring Notch's documented interaction timings for the shell panel.
    // FlowLive retains the existing animation parameters and signal renderer.
    if st.mode != Mode::FlowLive && st.prev != Mode::FlowLive {
        (resp, damp) = match st.spring_kind {
            1 => (0.42, 0.8),
            2 => (0.45, 1.0),
            _ => (0.38, 0.8),
        };
    }
    if anim::reduce_motion() {
        resp = 0.2;
        damp = 1.0;
    }
    let mut moving = false;
    moving |= st.w.step(dt, resp, damp, 0.05);
    moving |= st.h.step(dt, resp, damp, 0.05);
    moving |= st.rt.step(dt, resp, damp, 0.05);
    moving |= st.rb.step(dt, resp, damp, 0.05);
    // saindo por cima, some um pouco depois de subir; voltando, desce com um quique leve
    let saindo = st.sobe.t > 0.5;
    moving |= bolhas_passo(dt, now);
    moving |= st.a.step(dt, if saindo { 0.34 } else { 0.25 }, 1.0, 0.004);
    moving |= if saindo { st.sobe.step(dt, 0.32, 1.0, 0.002) } else { st.sobe.step(dt, 0.45, 0.78, 0.002) };
    // o vidro entra junto com a forma abrindo e sai junto com ela fechando (sem quique: é só a troca do fundo)
    st.vid.t = vidro_alvo();
    moving |= st.vid.step(dt, if anim::reduce_motion() { 0.2 } else { 0.32 }, 1.0, 0.004);
    moving |= now - st.mode_at < if ia().grande { 900.0 } else { 320.0 } || now - st.tab_at < if ia().grande { 900.0 } else { 230.0 };
    moving |= st.mode == Mode::Peek && st.peek.ola && now - st.mode_at < 1500.0;
    let music_frames = expanded_music_frames();
    if (music_frames && st.m.playing) || st.eq_timer_ms != 0 {
        step_bars(now, if music_frames { 0 } else { media_bar_interval() });
    }
    paint();
    if music_frames && !st.hub_music && st.foto.is_none() {
        sample_card_frame(now, anim::now());
    }
    moving |= music_frames;
    moving |= px_movendo() || vz_ocupado(); // as molas do painel (hover, rolagem, rodas) se mexendo depois deste quadro
    if !moving {
        st.running = false;
        ui::frame_clock(st.wnd, WM_IL_FRAME, false);
        if st.mode == Mode::Hidden {
            unsafe {
                let _ = ShowWindow(st.wnd, SW_HIDE);
            }
            st.shown = false;
            st.rgn = RECT::default();
            vidro_segue();
        }
        update_timers();
    }
}

// ================= interação
fn weather_at(p: Ponto) -> bool {
    if !notch() || s().mode != Mode::Idle { return false; }
    let b = box_of(Mode::Idle);
    let left = p.x < (b.left+b.right)*0.5;
    inside(&b,p) && (!left || !t3_active()) && idle_slot_kind(left) == "clima"
        && (if left { p.x-b.left } else { b.right-p.x }) <= 68.0
}
fn lp(l: LPARAM) -> Ponto {
    let k = sc();
    pt(get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k)
}
fn inside(r: &RectF, p: Ponto) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}
fn hit_at(p: Ponto) -> Option<Hit> {
    s().hits.iter().rev().find(|h| inside(&h.r, p)).copied()
}
/// traz para a frente o app da sessão de mídia; false: não há janela dele nem como abrir
pub fn activate(aumid: &str) -> bool {
    if aumid.is_empty() {
        return false;
    }
    let al = aumid.to_lowercase();
    if let Some(a) = apps::list().iter_mut().find(|a| !a.wins.is_empty() && (a.id.to_lowercase() == format!("aumid:{al}") || (al.len() > 4 && a.id.rsplit('\\').next().unwrap_or("").to_lowercase() == al))) {
        apps::activate(a);
        return true;
    }
    if !aumid.contains('!') {
        return false;
    }
    let t = format!("shell:AppsFolder\\{aumid}");
    if !apps::activate_packaged(&t, "") {
        shell::abrir(Some("open"), &t, "", "", SW_SHOWNORMAL);
    }
    true
}
/// aberta só por passar o ponteiro (sem clique dentro): fecha quando o ponteiro sai, como antes (issue #565, 02/12/2026:
/// com o Chat sem fechar por saída, a ilha aberta de passagem ficava aberta)
static DE_PASSAGEM: AtomicBool = AtomicBool::new(false);
fn close() {
    escrita_fim();
    ia().medio_menu = false;
    let st = s();
    st.open_on = false;
    if notch() { st.hub_music = false; }
    DE_PASSAGEM.store(false, Ordering::Relaxed);
    unsafe {
        let _ = KillTimer(st.wnd, TM_LEAVE);
    }
    update();
}
fn set_tab(t: usize) {
    let st = s();
    if t == st.tab {
        return;
    }
    st.tab_dir = if t > st.tab { 1.0 } else { -1.0 };
    st.tab = t;
    if t != TAB_HOME && ilha_mirror::active() { stop_boring_mirror(); }
    st.hub_music = false;
    st.panel_scroll = 0.0;
    st.expanded_content_override_h = 0.0;
    if t == TAB_FLOW {
        set_expanded_content_height(flow_panel_natural_h(&st.flow.recent, &st.flow.live.preview));
    }
    st.tab_at = anim::now();
    start_frames();
    update_timers();
    if ia().grande && st.mode == Mode::Open {
        update();
    }
}
fn scroll_t3_tasks(delta: i32) {
    let st = s();
    let Some(thread) = st.t3.threads.get(st.t3_sel.min(st.t3.threads.len().saturating_sub(1))) else { return };
    let max = thread.plan_steps.len().saturating_sub(st.t3_task_rows.max(1));
    let top = (st.t3_task_scroll.min(max) as i32 + delta).clamp(0, max as i32) as usize;
    if top != st.t3_task_scroll {
        st.t3_task_scroll = top;
        st.t3_task_selected = None;
        paint();
    }
}
fn scroll_t3_activity(delta: i32) {
    let st = s();
    let Some(thread) = st.t3.threads.get(st.t3_sel.min(st.t3.threads.len().saturating_sub(1))) else { return };
    let last = thread.activity_feed.len().saturating_sub(3);
    let next = (st.t3_activity_scroll as i32 + delta).clamp(0, last as i32) as usize;
    if next != st.t3_activity_scroll {
        st.t3_activity_scroll = next;
        st.t3_activity_selected = None;
        paint();
    }
}
fn click_hit(h: Hit, p: Ponto) {
    if h.id == HitId::CaptureTool && s().mode == Mode::CaptureTools {
        capture_tool_click(h.arg);
        return;
    }
    let st = s();
    // a lista de IA/modelo aberta fecha com qualquer outro clique
    if !matches!(h.id, HitId::IaProvPill | HitId::IaModPill | HitId::IaMenu) {
        px_ia_fecha_menu();
    }
    if !matches!(h.id, HitId::VzLingua | HitId::VzLinguaItem) {
        vz_fecha_menu();
    }
    // escrevendo na busca de vozes e clicou em outra coisa: a busca solta o editor (o chat não herda o texto)
    if vz_buscando() && !matches!(h.id, HitId::VzBusca | HitId::VzLimpa) {
        escrita_fim();
    }
    match h.id {
        HitId::IaProvPill | HitId::IaModPill | HitId::IaMenu => px_ia_clique(h.id, h.arg),
        HitId::VzLingua | HitId::VzLinguaItem | HitId::VzSo | HitId::VzImporta | HitId::VzPlay | HitId::VzApaga | HitId::VzAcao | HitId::VzLinha | HitId::VzBusca | HitId::VzLimpa => vz_clique(h.id, h.arg),
        HitId::ChatOuvir => px_ouvir(h.arg),
        HitId::TemaIlha => px_tema_escolhe(h.arg),
        HitId::Tab => set_tab(h.arg as usize),
        HitId::MedioBtn => { ia().medio_menu = !ia().medio_menu; start_frames(); },
        HitId::MedioBg => { ia().medio_menu = false; start_frames(); },
        HitId::MedioTab => { ia().medio_menu = false; set_tab(h.arg as usize); start_frames(); },
        HitId::CaptureTool => match h.arg {
            20 => shell::set_setting("captura_grabar_microfono", if shell::setting("captura_grabar_microfono", "0") == "1" { "0" } else { "1" }),
            21 => shell::set_setting("captura_grabar_audio_sistema", if shell::setting("captura_grabar_audio_sistema", "0") == "1" { "0" } else { "1" }),
            13..=15 => { close(); crate::principal::capture_request(13,0); }
            16..=18 => crate::principal::capture_action(h.arg, false, false),
            _ => crate::principal::screenshot(h.arg, false),
        },
        HitId::T3PromptOpt => {
            if let Some(p) = t3_active_prompt() {
                if let Some(opt) = p.options.get(h.arg.max(0) as usize) {
                    send_t3_prompt(&p, &opt.label, false);
                }
            }
        }
        HitId::T3PromptApprove => {
            if let Some(p) = t3_active_prompt() {
                let dec = match h.arg {
                    0 => "accept",
                    1 => "acceptForSession",
                    2 => "decline",
                    _ => "cancel",
                };
                send_t3_prompt(&p, dec, true);
            }
        }
        HitId::T3PromptInput => {
            t3_reply_focus_set(true);
            paint();
        }
        HitId::T3PromptSend => {
            if let Some(p) = t3_active_prompt() {
                let ans = s().t3_reply.trim().to_string();
                if !ans.is_empty() {
                    send_t3_prompt(&p, &ans, false);
                }
            }
        }
        HitId::T3PromptClose => {
            if let Some(p) = t3_active_prompt() {
                s().t3_prompt_hidden = p.request_id;
            }
            t3_reply_focus_set(false);
            update();
        }
        HitId::T3Thread if h.arg >= 100 => {
            let idx = (h.arg - 100) as usize;
            if s().t3_sel == idx {
                let id = s().t3.threads.get(idx).map(|thread| thread.thread_id.clone()).unwrap_or_default();
                close();
                if id.is_empty() { t3code::focus_app(); } else { t3code::focus_thread(&id); }
            } else {
                s().t3_sel = idx;
                s().t3_selected_id = s().t3.threads.get(idx).map(|thread| thread.thread_id.clone()).unwrap_or_default();
                s().t3_task_scroll = 0;
                s().t3_task_selected = None;
                s().t3_activity_scroll = 0;
                s().t3_activity_selected = None;
                paint();
            }
        }
        HitId::T3View => {
            s().t3_view = h.arg.clamp(0, 2) as usize;
            update();
            paint();
        }
        HitId::T3ActivityRow => {
            let idx = h.arg.max(0) as usize;
            let th = s().t3.threads.get(s().t3_sel.min(s().t3.threads.len().saturating_sub(1)));
            if th.is_some_and(|thread| idx < thread.activity_feed.len()) {
                s().t3_activity_selected = Some(idx);
                let rows = 3;
                if idx < s().t3_activity_scroll { s().t3_activity_scroll = idx; }
                else if idx >= s().t3_activity_scroll + rows { s().t3_activity_scroll = idx + 1 - rows; }
                paint();
            }
        }
        HitId::T3ActivityPage => scroll_t3_activity(h.arg * 3),
        HitId::T3CopyDetail => {
            let st = s();
            if let Some(th) = st.t3.threads.get(st.t3_sel.min(st.t3.threads.len().saturating_sub(1))) {
                let detail = match (st.t3_view, h.arg) {
                    (1, _) => st.t3_activity_selected.and_then(|idx| th.activity_feed.get(idx)).map(|e| format!("{}\n{}", e.verb, e.detail)),
                    (2, _) => st.t3_task_selected.and_then(|idx| th.plan_steps.get(idx)).map(|step| step.text.clone()).or_else(|| th.plan_steps.iter().find(|step| step.status == "in_progress").map(|step| step.text.clone())),
                    _ => th.activity_feed.last().map(|e| format!("{}\n{}", e.verb, e.detail)),
                };
                if let Some(detail) = detail.filter(|detail| !detail.trim().is_empty()) { copy_text(&detail); }
            }
        }
        HitId::T3CurrentStep => {
            let idx = h.arg.max(0) as usize;
            let st = s();
            if let Some(th) = st.t3.threads.get(st.t3_sel.min(st.t3.threads.len().saturating_sub(1))) {
                if idx < th.plan_steps.len() {
                    st.t3_task_selected = Some(idx);
                    st.t3_task_scroll = idx.saturating_sub(1);
                    paint();
                }
            }
        }
        HitId::T3TaskRow => {
            let idx = h.arg.max(0) as usize;
            let st = s();
            let count = st.t3.threads.get(st.t3_sel.min(st.t3.threads.len().saturating_sub(1))).map_or(0, |thread| thread.plan_steps.len());
            if idx < count {
                let rows = st.t3_task_rows.max(1);
                st.t3_task_selected = Some(idx);
                if idx < st.t3_task_scroll {
                    st.t3_task_scroll = idx;
                } else if idx >= st.t3_task_scroll + rows {
                    st.t3_task_scroll = idx + 1 - rows;
                }
                paint();
            }
        }
        HitId::T3TaskPage => scroll_t3_tasks(h.arg * s().t3_task_rows.max(1) as i32),
        HitId::T3Thread | HitId::T3Focus => {
            let id = s().t3.threads.get(s().t3_sel.min(s().t3.threads.len().saturating_sub(1))).map(|thread| thread.thread_id.clone()).unwrap_or_default();
            close();
            if id.is_empty() { t3code::focus_app(); } else { t3code::focus_thread(&id); }
        }
        HitId::T3Wing => {
            set_tab(TAB_T3);
            st.open_on = true;
            update();
        }
        HitId::IaQuotaRefresh => {
            crate::ia_uso::refresh_now();
        }
        HitId::BoringCalendarDay => {
            BORING_AGENDA_UPCOMING.store(h.arg == 100, Ordering::Relaxed);
            if h.arg != 100 { BORING_DAY.store(h.arg.clamp(-7, 14), Ordering::Relaxed); }
            BORING_AGENDA_SCROLL.store(0, Ordering::Relaxed);
        }
        HitId::BoringCalendarList => {}
        HitId::BoringReminderComplete => {
            if st.foto.is_none() {
                let due = BORING_DRAWN_AGENDA.get().as_ref().and_then(|agenda| {
                    agenda.items.iter().find(|item| item.reminder && item.id == h.arg).map(|item| item.due)
                });
                if let Some(due) = due {
                    shell::abrir(Some("open"), &format!("{}\\{}", shell::dir(), comum::nomes::EXE_REMINDERS), &format!("--notch-complete {} --notch-due {due}", h.arg), "", SW_HIDE);
                    BORING_AGENDA_CACHE.lock().unwrap().invalidate();
                }
            }
        }
        HitId::BoringMeetingJoin => {
            if st.foto.is_none() {
                let url = BORING_DRAWN_AGENDA.get().as_ref().and_then(|agenda| agenda.links.get(&h.arg).cloned());
                if let Some(url) = url {
                    close();
                    shell::abrir(Some("open"), &url, "", "", SW_SHOWNORMAL);
                }
            }
        }
        HitId::BoringCalendarOpen => {
            close();
            shell::abrir(Some("open"), &format!("{}\\{}", shell::dir(), comum::nomes::EXE_CALENDAR), if h.arg == -2 { "--google-calendar" } else { "" }, "", SW_SHOWNORMAL);
        }
        HitId::BoringShelfPreview => {
            if let Some(path) = st.shelf.get(h.arg.max(0) as usize).cloned() {
                close();
                crate::quicklook::toggle(&path);
            }
        }
        HitId::BoringHudVolume | HitId::BoringHudBrightness => boring_hud_set(h.id, p),
        HitId::BoringMediaVolume => {
            st.hub_music = true;
            st.tab = TAB_HOME;
            st.panel_scroll = 0.0;
            update();
        }
        HitId::BoringMusicQueue => {
            BORING_MUSIC_QUEUE.fetch_xor(true, Ordering::Relaxed);
            update();
        }
        HitId::BoringQueueTrack => {
            let pressed = st.pressed_queue_video_id.take();
            let track = BORING_DRAWN_MUSIC_QUEUE.get().as_deref().and_then(|queue| queue.get(h.arg as usize));
            if let Some(track) = track.filter(|track| pressed.as_deref() == Some(track.id.as_str()) && st.foto.is_none()) {
                simpmusic::play_item(track);
            }
        }
        HitId::BoringMusicCompact => {
            st.music_compact_on = st.m.has;
            close();
        }
        HitId::LyricJump => boring_seek_to(h.arg as f64 / 1000.0),
        HitId::BoringMediaSkip => {
            if notch() || simpmusic::clock(&st.m.aumid, None).is_some() { boring_seek_to(boring_media_pos() + h.arg as f64); return; }
            if st.m.len > 0.0 {
                let pos = st.m.pos + if st.m.playing { (anim::now() - st.m.at) / 1000.0 } else { 0.0 };
                st.m.pos = (pos + h.arg as f64).clamp(0.0, st.m.len);
                st.m.at = anim::now();
                media_cmd(5, st.m.pos);
            }
        }
        HitId::BoringBatteryDetails => {
            if !BORING_BATTERY_DETAILS.fetch_xor(true, Ordering::Relaxed) && st.foto.is_none() { refresh_boring_power(); }
            update();
        }
        HitId::BoringBatterySettings => {
            close();
            shell::abrir(Some("open"), "ms-settings:batterysaver", "", "", SW_SHOWNORMAL);
        }
        HitId::BoringMirrorCamera => {
            if st.foto.is_none() {
                ilha_mirror::next_camera();
                BORING_MIRROR_BITMAP.with(|cache| *cache.borrow_mut() = None);
                update();
            }
        }
        HitId::Cafeina => {
            if st.foto.is_none() {
                crate::cafeina::proximo();
                cafeina_mudou(false);
            }
        }
        HitId::Pomodoro => {
            if st.foto.is_none() {
                pomodoro_comeca();
            }
        }
        HitId::BoringMirror => {
            if st.foto.is_none() {
                if ilha_mirror::active() { stop_boring_mirror(); }
                else {
                    ilha_mirror::start();
                    unsafe { SetTimer(st.wnd, TM_BORING_MIRROR, 100, None); }
                }
                update();
            }
        }
        HitId::BoringShelfSelect => {
            if let Some(path) = st.shelf.get(h.arg.max(0) as usize).cloned() {
                let mut selected = BORING_SHELF_SELECTION.lock().unwrap();
                if let Some(i) = selected.iter().position(|p| *p == path) { selected.remove(i); }
                else { selected.push(path); }
                drop(selected);
                update();
            }
        }
        HitId::BoringShelfShare => {
            if !st.shelf.is_empty() && st.foto.is_none() {
                let selected = BORING_SHELF_SELECTION.lock().unwrap().clone();
                let paths: Vec<String> = st.shelf.iter().filter(|p| selected.is_empty() || selected.contains(p)).cloned().collect();
                if paths.is_empty() { return; }
                if let Err(e) = ilha_share::show(st.wnd, paths) {
                    log!("ilha: compartilhamento indisponível: {e}");
                }
            }
        }
        HitId::BoringShelfRemove => {
            let i = h.arg.max(0) as usize;
            if i < st.shelf.len() {
                st.shelf.remove(i);
                shelf_save();
                update();
            }
        }
        HitId::Gear => {
            ia().medio_menu = false;
            close();
            shell::open_settings("ilha");
        }
        HitId::Play => {
            st.m.playing = !st.m.playing; // já mostra o novo estado; o evento confirma
            media_cmd(1, 0.0);
        }
        HitId::Next => media_cmd(2, 0.0),
        HitId::Prev => media_cmd(3, 0.0),
        HitId::Shuf => letra_toggle(), // #342: liga/desliga a letra na ilha e na barra
        HitId::Embaralha => {
            st.m.shuffle = !st.m.shuffle; // já mostra o novo estado; o evento confirma
            media_cmd(4, if st.m.shuffle { 1.0 } else { 0.0 });
        }
        HitId::Repete => {
            // como no Music: nenhum -> a lista -> a faixa -> nenhum
            st.m.repeat = match st.m.repeat {
                0 => 2,
                2 => 1,
                _ => 0,
            };
            media_cmd(6, st.m.repeat as f64);
        }
        HitId::Out => {
            close();
            match menubar::sound_icon() {
                Some(r) => som::toggle(r),
                None => shell::open_settings("som"),
            }
        }
        HitId::Seek => {
            if notch() { let frac = ((p.x - h.r.left) / (h.r.right - h.r.left).max(1.0)).clamp(0.0, 1.0) as f64; boring_seek_to(frac * boring_media_length().0); return; }
            let f = ((p.x - h.r.left) / (h.r.right - h.r.left)).clamp(0.0, 1.0) as f64;
            st.m.pos = f * st.m.len;
            st.m.at = anim::now();
            media_cmd(5, st.m.pos);
        }
        HitId::Art => {
            if notch() && st.m.has {
                if st.tab != TAB_HOME { set_tab(TAB_HOME); }
                if ilha_mirror::active() { stop_boring_mirror(); }
                st.hub_music = true;
                st.panel_scroll = 0.0;
                st.open_on = true;
                st.tab_at = anim::now();
                update();
                return;
            }
            close();
            if st.m.has {
                activate(&st.m.aumid.clone());
            }
        }
        HitId::Preset => px_timer_inicia(h.arg.max(0) as u32 * 60),
        HitId::Roda => px_roda_clique(h, p),
        HitId::TIniciar => {
            let secs = px_sel_secs();
            if secs > 0 && st.foto.is_none() {
                let v = px_sel();
                shell::set_setting("ilha_timer_sel", &format!("{},{},{}", v[0], v[1], v[2]));
            }
            px_timer_inicia(secs);
        }
        HitId::TRecente => px_timer_inicia(h.arg.max(0) as u32),
        HitId::Quick => px_timer_inicia(h.arg.max(0) as u32 * 60),
        HitId::TSom => {
            // o próximo som da lista, tocando para ouvir
            let atual = px_som_timer();
            let i = SONS_TIMER.iter().position(|x| *x == atual).unwrap_or(0);
            let novo = SONS_TIMER[(i + 1) % SONS_TIMER.len()];
            shell::set_setting("ilha_timer_som", novo);
            shell::sound(novo);
        }
        HitId::Tarefa => px_tarefa(h.arg.max(0) as usize),
        HitId::ChatMsg => {
            if let Some(t) = px().chat_txt.get(h.arg.max(0) as usize).cloned() {
                copy_text(&t);
                px().copiado_i = h.arg;
                px().copiado_at = anim::now();
                start_frames();
            }
        }
        HitId::MemFundo => px().mem_sel = -1,
        HitId::AjToggle | HitId::AjPagina | HitId::AjCc => px_aj_clique(h.id, h.arg),
        HitId::VzBarra => {
            vz_barra_ponto(p);
            start_frames();
        }
        HitId::VzPagina => vz_pagina(h.arg),
        HitId::GuiaAnt | HitId::GuiaProx | HitId::GuiaPonto => guia_clique(h.id, h.arg),
        HitId::Fonte => fonte_abre(h.arg),
        HitId::AjOuvir | HitId::AjWhisper | HitId::AjWModelo | HitId::AjGroq => aj_ouvir_clique(h.id, h.arg),
        HitId::AjSlider => {
            px_aj_ponto(h.arg, p);
            if h.arg == 1 {
                px_toca("Pop"); // ouvir o volume novo dos sons
            }
        }
        HitId::LigaIni => px_liga_comeca(),
        HitId::LigaFim => px_liga_encerra(),
        HitId::LigaMudo => px_liga_mudo(),
        HitId::LigaToque => px_liga_interrompe(),
        HitId::ConvNova => conversa_nova(),
        HitId::ConvItem => conversa_abre(h.arg.max(0) as usize),
        HitId::ConvApaga => conversa_apaga(h.arg.max(0) as usize),
        HitId::AjMais => {
            close();
            shell::open_settings("ilha");
        }
        HitId::CcWifi | HitId::CcBt | HitId::CcFoco | HitId::CcEscuro | HitId::CcMudo | HitId::CcBrilho | HitId::CcVolume => px_cc_clique(h.id, p),
        HitId::TPause => {
            if st.t_paused {
                st.t_end = anim::now() + st.t_left;
                st.t_paused = false;
            } else {
                st.t_left = timer_left();
                st.t_paused = true;
            }
            if POMODORO.load(Ordering::Relaxed) != 0 {
                pomodoro_silencio_ajusta();
            }
            let left = timer_left();
            let prog = if st.t_total > 0.0 { (left / st.t_total) as f32 } else { 0.0 };
            crate::isla_bridge::push_timer(&tr("Timer"), &clock(left / 1000.0), prog, st.t_paused);
            update_timers();
        }
        HitId::TStop => timer_stop(),
        HitId::TPlus => {
            if st.t_paused {
                st.t_left += 60000.0;
            } else {
                st.t_end += 60000.0;
            }
            st.t_total = st.t_total.max(timer_left());
            if pomodoro_silencia() {
                pomodoro_silencio_ajusta();
            }
        }
        HitId::TMinus => {
            // −1 min (só se sobra mais de um minuto: tirar até zero é o "parar")
            if timer_left() > 61000.0 {
                if st.t_paused {
                    st.t_left -= 60000.0;
                } else {
                    st.t_end -= 60000.0;
                }
                if pomodoro_silencia() {
                    pomodoro_silencio_ajusta();
                }
            }
        }
        HitId::Clip => {
            if let Some(c) = st.clips.get(h.arg as usize).cloned() {
                copy_text(&c);
                st.flash_clip = h.arg;
                st.flash_at = anim::now();
                unsafe { SetTimer(st.wnd, TM_FLASH, 1250, None) };
            }
        }
        HitId::ClipClr => {
            st.clips.clear();
            st.clip_top = 0;
            save_clips();
        }
        HitId::Shelf => {
            if let Some(f) = st.shelf.get(h.arg as usize).cloned() {
                shell::abrir(Some("open"), &f, "", "", SW_SHOWNORMAL);
            }
        }
        HitId::ShelfClr => {
            st.shelf.clear();
            shelf_save();
        }
        HitId::IaX => ia_fecha(),
        HitId::IaMic => {
            let a = ia();
            a.no_painel = st.mode == Mode::Open && a.grande && a.fase != IaFase::Ouvindo;
            ia_comeca();
        }
        HitId::IaSub => ia().sub = SUB_ORDEM[(h.arg.max(0) as usize).min(SUB_ORDEM.len() - 1)],
        HitId::IaExp => {
            ia_fecha();
            ia().sub = SUB_INICIO;
            set_tab(TAB_IA);
            st.tab_at = anim::now();
            st.open_on = true;
            update();
        }
        HitId::Painel if h.arg == HUB_MUSIC_ARG => {
            st.hub_music = true;
            st.panel_scroll = 0.0;
            st.tab_at = anim::now();
            start_frames();
            update();
        }
        HitId::Painel if h.arg == HUB_BACK_ARG => {
            st.hub_music = false;
            st.panel_scroll = 0.0;
            st.tab_at = anim::now();
            start_frames();
            update();
        }
        HitId::Painel => ir_secao(h.arg.max(0) as usize),
        HitId::MCor => {
            if let Some(&n) = MASC_COR.get(h.arg.max(0) as usize) {
                ia().m_cor = h.arg as usize;
                shell::set_setting("ilha_mascote_cor", n);
            }
        }
        HitId::MOlhos => {
            if let Some(&n) = MASC_OLHOS.get(h.arg.max(0) as usize) {
                ia().m_olhos = h.arg as usize;
                shell::set_setting("ilha_mascote_olhos", n);
            }
        }
        HitId::MAcess => {
            if let Some(&n) = MASC_ACESS.get(h.arg.max(0) as usize) {
                ia().m_acess = h.arg as usize;
                shell::set_setting("ilha_mascote_acessorio", n);
            }
        }
        HitId::MTipo => {
            if let Some(&n) = MASC_TIPO.get(h.arg.max(0) as usize) {
                ia().m_tipo = h.arg as usize;
                shell::set_setting("ilha_mascote_tipo", n);
            }
        }
        HitId::MHumor => {
            ia().prev_humor = h.arg.max(0) as usize;
            update_timers();
        }
        HitId::Entrada => escrita_comeca(),
        HitId::AppVol => app_vol_do_ponto(p),
        HitId::AppMute => app_vol_mudo(),
        HitId::Sugestao => {
            if let Some(t) = SUGESTOES.get(h.arg.max(0) as usize) {
                ia_escreve(tr(t));
            }
        }
        HitId::Enviar => {
            let q = ia().escrito.trim().to_string();
            if q.is_empty() {
                escrita_comeca();
            } else {
                ia().escrito.clear();
                escrita_fim();
                ia_escreve(q);
            }
        }
        HitId::IaItem if st.tab == TAB_IA && ia().sub == SUB_MEMORIA => px_mem_clica(h.arg),
        HitId::IaItem => ia_item(h.arg.max(0) as usize, false),
        HitId::SimpItem => {
            if let Some(item) = simpmusic::items().get(h.arg.max(0) as usize) {
                simpmusic::play_item(item);
            }
        }
        HitId::FlowWing => {
            set_tab(TAB_FLOW);
            st.open_on = true;
            update();
        }
        HitId::FlowFocus => {
            close();
            flow::focus_app();
        }
        HitId::FlowItem => {
            if let Some(d) = st.flow.recent.get(h.arg.max(0) as usize).cloned() {
                if flow::copy_text(&d.text) {
                    show_peek(
                        Peek {
                            title: tr_pick("Ditado copiado", "Dictation copied"),
                            sub: d.text,
                            glyph: 0xE8C8,
                            sym: "mic.fill".into(),
                            color: hexcor(0xb9e957, 1.0),
                            click: Some(Box::new(|| flow::focus_app())),
                            ola: false,
                        },
                        2500,
                    );
                }
            }
        }
        _ => {}
    }
    if !st.running {
        paint();
    }
}
fn ola() {
    let st = s();
    if !st.on || shell::setting("ilha_ola", "1") == "0" || unsafe { GlobalFindAtomW(w!("WacOS.IlhaOla")) } != 0 {
        return;
    }
    if st.full || st.peek_on || st.hud_on || st.mode == Mode::Open || st.hover_in {
        // ocupada: tenta de novo por até 1 min
        st.ola_tentativas += 1;
        if st.ola_tentativas < 30 {
            unsafe { SetTimer(st.wnd, TM_OLA, 2000, None) };
        } else {
            unsafe { GlobalAddAtomW(w!("WacOS.IlhaOla")) };
        }
        return;
    }
    unsafe { GlobalAddAtomW(w!("WacOS.IlhaOla")) };
    const OLA: [&str; 12] = ["olá", "hello", "hola", "bonjour", "hallo", "ciao", "こんにちは", "你好", "안녕하세요", "привет", "cześć", "merhaba"];
    let l = idioma::current();
    log!("ilha: olá ({})", idioma::code());
    show_peek(Peek { ola: true, title: OLA.get(l).unwrap_or(&OLA[1]).to_string(), ..Default::default() }, 3200);
    start_frames();
}
unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let st = s();
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            paint();
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wp.0 == TM_CAPTURE_TOOLS => {
            let until = *CAPTURE_PAUSE.get();
            let recording = CAPTURE_RECORDING.get();
            crate::native_video::visible(st.mode == Mode::CaptureTools && IsWindowVisible(h).as_bool() && matches!(recording.status, 1 | 2));
            if recording.status != 0 {
                if recording.status > 2 && GetTickCount64().saturating_sub(recording.changed_at) >= 3000 {
                    recording.status = 0;
                    let _ = KillTimer(h, TM_CAPTURE_TOOLS);
                    update();
                } else if st.mode == Mode::CaptureTools {
                    paint();
                }
                return LRESULT(0);
            }
            if until == 0 && capture_toolbar_active() && st.mode == Mode::CaptureTools {
                let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            if GetTickCount64() >= until {
                if capture_toolbar_active() { close_capture_toolbar(); }
                let _ = KillTimer(h, TM_CAPTURE_TOOLS);
                *CAPTURE_PAUSE.get() = 0;
                update();
            }
            return LRESULT(0);
        }
        WM_IL_SIMP => {
            update();
            if s().shown && !s().running { paint(); }
            return LRESULT(0);
        }
        WM_IL_PCINFO | WM_IL_CC => {
            // chegaram a GPU e os discos, ou o estado da Central de Controle (ilha_painel.rs)
            if st.shown && st.mode == Mode::Open && !st.running {
                paint();
            }
            return LRESULT(0);
        }
        WM_IL_FRAME => {
            ui::frame_ack(h, WM_IL_FRAME);
            if st.running {
                frame();
            }
            return LRESULT(0);
        }
        WM_IL_VOLUME_READY => {
            let result = VOLUME_RESULT.lock().unwrap().take();
            if let Some(value) = result.filter(|v| v.aumid == st.m.aumid && v.at == av().at) {
                *av() = value;
                if st.shown && st.mode == Mode::Open && !st.running && !crate::leve::tela_apagada() { paint(); }
            }
            return LRESULT(0);
        }
        WM_IL_POWER => {
            update_timers();
            if st.shown && !st.running && !crate::leve::tela_apagada() {
                paint();
            }
            return LRESULT(0);
        }
        WM_IL_AGENDA => {
            if st.shown && st.mode == Mode::Open && st.tab == TAB_HOME && notch() && !st.hub_music && !st.running {
                paint();
            }
            return LRESULT(0);
        }
        WM_IL_LETRA => {
            if st.letra_on {
                update();
                menubar::update();
                if !st.running && st.shown {
                    paint();
                }
            }
            return LRESULT(0);
        }
        WM_IL_MEDIA => {
            if wp.0 == 0 {
                MEDIA_NA_FILA.store(false, Ordering::Release); // o próximo aviso da thread da mídia pode entrar na fila
            }
            let was = st.m.playing;
            let md = with_m(|x| x.md.clone());
            // a mídia "sumiu": muitos apps passam um instante por "sem sessão" ao trocar de faixa; só vale depois de 1,5 s
            if !md.has && st.m.has && wp.0 != 1 {
                SetTimer(h, TM_GONE, 1500, None);
                return LRESULT(0);
            }
            let _ = KillTimer(h, TM_GONE);
            if !md.has || md.aumid != st.m.aumid {
                st.music_compact_on = false;
            }
            st.m = md;
            LETRA_ATIVA.store(st.letra_on && st.m.has, Ordering::Relaxed);
            // #342: faixa nova, letra nova. A busca online só é feita com a letra ligada.
            if st.letra_on && st.m.has {
                crate::letra::pedir(&st.m.title, &st.m.artist, if st.m.len > 1.0 { st.m.len } else { 0.0 });
            }
            if was && !st.m.playing && st.m.has {
                st.pause_hold = true;
                SetTimer(h, TM_PAUSE, 5000, None);
            }
            if st.m.playing {
                st.pause_hold = false;
                let _ = KillTimer(h, TM_PAUSE);
            }
            if !st.m.has {
                st.pause_hold = false;
            }
            update();
            if wp.0 == 2 {
                menubar::update();
            }
            if !st.running {
                paint();
            }
            return LRESULT(0);
        }
        WM_IL_PRIV => {
            // o registro (thread da vigia, w) ou a bandeja (l = 1: só relê o ícone do Windows)
            if l.0 == 0 {
                st.priv_reg = wp.0 as i32;
            }
            // privacidade_sem_wacos: com o WacOS usando o microfone, relê a cada meio segundo (ver TM_PRIVSEM)
            if PRIV_SEM_WACOS.load(Ordering::Relaxed) && (st.priv_reg & 4 != 0 || tray::privacy_so_wacos()) {
                SetTimer(h, TM_PRIVSEM, 500, None);
            } else {
                let _ = KillTimer(h, TM_PRIVSEM);
            }
            let v = priv_efetivo(st.priv_reg);
            if v != st.priv_ {
                st.priv_ = v;
                log!("ilha: microfone {} câmera {}", v & 1, (v >> 1) & 1);
                menubar::update(); // a bolinha da barra de menus (issue #8)
                update();
                if !st.running {
                    paint();
                }
            }
            return LRESULT(0);
        }
        WM_IL_DOWN => {
            let full = *Box::from_raw(l.0 as *mut String);
            if st.on && !st.full {
                let f2 = full.clone();
                show_peek(
                    Peek {
                        title: tr("Download concluído"),
                        sub: full.rsplit('\\').next().unwrap_or(&full).to_string(),
                        glyph: 0xE896,
                        sym: "",
                        color: col(0.35, 0.65, 1.0, 1.0),
                        click: Some(Box::new(move || shell::abrir(Some("open"), "explorer.exe", &format!("/select,\"{f2}\""), "", SW_SHOWNORMAL))),
                        ola: false,
                    },
                    4000,
                );
            }
            return LRESULT(0);
        }
        WM_IL_CLAUDE => { claude_chegou(); return LRESULT(0); }
        WM_IL_IA_USO => { ia_uso_chegou(); return LRESULT(0); }
        WM_IL_T3 => {
            let previous_id = if st.t3_selected_id.is_empty() { st.t3.threads.get(st.t3_sel).map(|thread| thread.thread_id.clone()).unwrap_or_default() } else { st.t3_selected_id.clone() };
            st.t3 = t3code::snapshot();
            if let Some(idx) = st.t3.threads.iter().position(|thread| thread.thread_id == previous_id) {
                st.t3_sel = idx;
            } else {
                st.t3_sel = st.t3_sel.min(st.t3.threads.len().saturating_sub(1));
            }
            st.t3_selected_id = st.t3.threads.get(st.t3_sel).map(|thread| thread.thread_id.clone()).unwrap_or_default();
            let mut chosen: Option<t3code::T3Notice> = None;
            while let Some(n) = t3code::pop_notice() {
                let prio = |k: t3code::NoticeKind| match k {
                    t3code::NoticeKind::Approval | t3code::NoticeKind::UserInput => 3,
                    t3code::NoticeKind::Failed => 2,
                    t3code::NoticeKind::Completed => 1,
                };
                if chosen.as_ref().is_none_or(|c| prio(n.kind) >= prio(c.kind)) {
                    chosen = Some(n);
                }
            }
            if let Some(n) = chosen {
                if st.on && st.notes_on && !st.full && st.foto.is_none() {
                    let (sym_name, glyph, color, ms) = match n.kind {
                        t3code::NoticeKind::Completed => ("checkmark", 0xE73E, GREEN, 4500),
                        t3code::NoticeKind::Failed => ("bolt.fill", 0xE783, RED, 5500),
                        t3code::NoticeKind::Approval => ("bell.badge.fill", 0xE7BA, ORANGE, 6500),
                        t3code::NoticeKind::UserInput => ("captions.bubble.fill", 0xE8F2, ORANGE, 6500),
                    };
                    if matches!(n.kind, t3code::NoticeKind::Approval | t3code::NoticeKind::UserInput) {
                        px_toca("Pop");
                    }
                    show_peek(
                        Peek {
                            title: n.title,
                            sub: n.sub,
                            glyph,
                            sym: sym_name.into(),
                            color,
                            click: Some(Box::new(|| t3code::focus_app())),
                            ola: false,
                        },
                        ms,
                    );
                }
            }
            update();
            if !st.running {
                paint();
            }
            return LRESULT(0);
        }
        WM_IL_T3_REPLY => {
            if let Some(request) = st.t3_sending.take() {
                if wp.0 != 0 {
                    st.t3_prompt_hidden = request;
                    st.t3_reply.clear();
                    t3_reply_focus_set(false);
                    st.t3_reply_error = None;
                    update();
                } else {
                    st.t3_reply_error = Some(request);
                }
                if !st.running {
                    paint();
                }
            }
            return LRESULT(0);
        }
        WM_IL_FLOW => {
            let next_flow = flow::snapshot();
            if next_flow.live.state == flow::LiveState::Recording && st.flow.live.state != flow::LiveState::Recording {
                st.flow_signal_energy = 0.0;
                st.flow_signal_phase = 0.0;
                st.flow_signal_last = 0.0;
            }
            st.flow = next_flow;
            if st.mode == Mode::Open && st.tab == TAB_FLOW {
                set_expanded_content_height(flow_panel_natural_h(&st.flow.recent, &st.flow.live.preview));
            }
            if let Some(n) = flow::pop_notice() {
                if st.on && st.notes_on && !st.full && st.foto.is_none() {
                    show_peek(
                        Peek {
                            title: format!("Flow · {} {}", n.word_count, tr_pick("palavras", "words")),
                            sub: n.text,
                            glyph: 0xE720,
                            sym: "flow.logo".into(),
                            color: hexcor(0xb9e957, 1.0),
                            click: Some(Box::new(|| flow::focus_app())),
                            ola: false,
                        },
                        4200,
                    );
                }
            }
            update();
            return LRESULT(0);
        }
        WM_IL_CAPS => {
            SetTimer(h, TM_CAPS, 40, None); // o Windows ainda não trocou o estado da tecla
            return LRESULT(0);
        }
        WM_IL_IA => {
            // Win+J (`assistente`): ouve; de novo enquanto ouve, desiste; respondendo, interrompe e ouve de novo
            ia().no_painel = false;
            if wp.0 == 1 {
                // `assistente_texto`: a frase já vem escrita (sem microfone)
                if l.0 == 0 {
                    return LRESULT(0);
                }
                let q = *Box::from_raw(l.0 as *mut String);
                let a = ia();
                if q.trim().is_empty() || !a.on || st.full {
                    return LRESULT(0);
                }
                crate::voz::parar();
                crate::voz::calar();
                crate::voz::palavra_parar();
                a.pal_atual.clear();
                media_start();
                a.feito.clear();
                a.resp.clear();
                a.erro = false;
                a.fim_marcado = false;
                a.resp_h = 0.0;
                let _ = KillTimer(h, TM_IAFIM);
                st.open_on = false;
                ia_pergunta(q);
                return LRESULT(0);
            }
            ia_comeca();
            return LRESULT(0);
        }
        WM_IL_INTERROMPE => {
            let a = ia();
            if a.on && matches!(a.fase, IaFase::Resposta | IaFase::Pensando) {
                if px().liga {
                    // na ligação, a mesma coisa: volta a ouvir (a gravação já começou)
                    SEM_OUVIR.store(true, Ordering::SeqCst);
                    a.fase = IaFase::Nada;
                    ia_comeca();
                } else {
                    REOUVIR.store(CONTINUO.load(Ordering::SeqCst), Ordering::SeqCst);
                    SEM_OUVIR.store(true, Ordering::SeqCst);
                    a.fase = IaFase::Nada;
                    ia_comeca();
                }
            }
            return LRESULT(0);
        }
        WM_IL_PALAVRA => {
            // (02/12/2026) com o Whisper, o que veio junto com o nome ("Jarvis, como está o tempo?") já é a pergunta
            let pergunta = if wp.0 == 1 && l.0 != 0 { Some(*Box::from_raw(l.0 as *mut String)) } else { None };
            let a = ia();
            if a.on && a.palavra && a.fase == IaFase::Nada {
                ia_comeca();
                if let Some(q) = pergunta {
                    crate::voz::parar();
                    ia_pergunta(q);
                }
            }
            return LRESULT(0);
        }
        WM_IL_VOZ => {
            let txt = crate::voz::texto(l);
            if ia().fase != IaFase::Ouvindo {
                return LRESULT(0);
            }
            match crate::voz::Tipo::de(wp) {
                crate::voz::Tipo::Parcial => {
                    ia().ouvido = txt;
                    if !st.running {
                        paint();
                    }
                }
                crate::voz::Tipo::Final => {
                    if txt.trim().is_empty() && px().liga {
                        px_liga_proxima(250); // na ligação, o silêncio só volta a ouvir
                    } else if txt.trim().is_empty() && CONTINUO.load(Ordering::SeqCst) {
                        // na conversa contínua, um silêncio encerra (sem mensagem de erro)
                        log!("ilha: conversa contínua encerrada (silêncio)");
                        px_toca("Pop");
                        ia_fecha();
                    } else if txt.trim().is_empty() {
                        ia_resposta(tr("Não ouvi nada. Fale de novo com Win+J."), true, false);
                    } else {
                        ia_pergunta(txt);
                    }
                }
                _ if px().liga => px_liga_erro(txt),
                _ => {
                    CONTINUO.store(false, Ordering::SeqCst);
                    ia_resposta(txt, true, false) // erro do microfone/reconhecimento: a mensagem fica na ilha
                }
            }
            return LRESULT(0);
        }
        WM_IL_IARESP => {
            let f = if l.0 != 0 { *Box::from_raw(l.0 as *mut IaFim) } else { return LRESULT(0) };
            let a = ia();
            if wp.0 as i32 != a.num || a.fase != IaFase::Pensando {
                return LRESULT(0); // pergunta antiga (fechou, perguntou de novo)
            }
            let nivel_antes = crate::assistente::nivel(crate::assistente::xp());
            a.feito = if f.erro { String::new() } else { ia_executa(&f) };
            let a = ia();
            if !f.erro {
                crate::assistente::ganha_xp(3); // cada conversa conta
                let nv = crate::assistente::nivel(crate::assistente::xp());
                if nv > nivel_antes {
                    // subiu de nível: festa
                    a.adereco = Adereco::Festa;
                    if !a.feito.is_empty() {
                        a.feito += " · ";
                    }
                    a.feito += &format!("{} {nv}!", tr("Nível"));
                    log!("ilha: IA subiu para o nível {nv}");
                }
            }
            let mut fala = f.texto.clone();
            if fala.is_empty() && !f.erro {
                fala = if a.feito.is_empty() { tr("Pronto.") } else { format!("{}.", a.feito) };
            }
            if !f.erro {
                a.hist.push_back((a.ouvido.clone(), f.bruto.clone()));
                conversa_poe(&a.ouvido, &f.bruto); // a conversa do painel, guardada em disco
                while a.hist.len() > 6 {
                    a.hist.pop_front();
                }
                a.hist_at = GetTickCount64();
            }
            // o mascote ri de piada, fica todo carinhoso com um obrigado e bravinho com xingamento
            a.emocao = None;
            if !f.erro {
                let q = format!(" {} ", simples(&a.ouvido));
                let r = format!(" {} ", simples(&f.texto));
                let tem = |x: &str, l: &[&str]| l.iter().any(|w| x.contains(w));
                if tem(&q, &[" obrigad", " valeu", " te amo", " thank", " love you", " gentil", " fofo", " fofa"]) {
                    a.emocao = Some(Humor::Carinho);
                } else if tem(&q, &[" piada", " joke", " engracad", " funny", " me faz rir"]) || tem(&r, &[" haha", " kkk", " hehe", " rsrs"]) {
                    a.emocao = Some(Humor::Rindo);
                } else if tem(&q, &[" idiota", " burr", " inutil", " stupid", " useless"]) {
                    a.emocao = Some(Humor::Bravo);
                }
            }
            log!("ilha: IA respondeu ({} letras, {} ações{})", fala.chars().count(), f.acoes.len(), if f.erro { ", erro" } else { "" });
            let falar = a.voz && !f.erro;
            ia_resposta(fala, f.erro, falar);
            return LRESULT(0);
        }
        WM_IL_BOTAO => {
            // gancho do mouse: botão esquerdo apertado (w = 1) ou solto (w = 0)
            if wp.0 != 0 && (!st.on || st.style == Style::Aviso) && !st.faixa.0.is_null() && shell::setting("ilha_arrastar", "1") != "0" {
                st.botao_em = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
                SetTimer(h, TM_ARRASTO, 150, None);
            } else if wp.0 == 0 {
                let _ = KillTimer(h, TM_ARRASTO);
                if !st.faixa.0.is_null() && IsWindowVisible(st.faixa).as_bool() {
                    let _ = ShowWindow(st.faixa, SW_HIDE);
                }
            }
            return LRESULT(0);
        }
        WM_IL_BRI => {
            if l.0 != 0 {
                st.bri = (wp.0 as i32).clamp(0, 100) as f32 / 100.0;
                if st.shown && !st.running { paint(); }
                return LRESULT(0);
            }
            // o brilho da tela mudou; arrastando na Central não mostra
            if st.on && st.vol_on && !st.full && !st.overview && !st.peek_on && (notch() || st.mode != Mode::Open) && !central::is_open() {
                st.bri = (wp.0 as i32).clamp(0, 100) as f32 / 100.0;
                show_hud(Hud::Bri, 1500);
                // !47 (Hoàng Việt Quang): o aviso de brilho do Windows 11 aparecia junto com o da Ilha; é a mesma janela do
                // aviso de volume, escondida pelo mesmo caminho
                crate::som::esconde_osd_windows();
            }
            return LRESULT(0);
        }
        WM_CLIPBOARDUPDATE => {
            if st.self_copy {
                st.self_copy = false;
                return LRESULT(0);
            }
            if st.on {
                st.clip_tentou = 0;
                read_clipboard();
                if st.mode == Mode::Open && st.tab == TAB_CLIP && !st.running {
                    paint();
                }
                // aviso rápido "Copiado"; rajadas do mesmo app contam uma vez só
                let any = [13u32, CF_HDROP.0 as u32, 8, 2].iter().any(|f| IsClipboardFormatAvailable(*f).is_ok());
                if st.copy_on && any && !st.full && !st.peek_on && st.mode != Mode::Open && GetTickCount().wrapping_sub(st.copy_at) > 700 {
                    st.copy_at = GetTickCount();
                    st.copy_files = IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok();
                    show_hud(Hud::Copy, 1300);
                }
            }
            return LRESULT(0);
        }
        WM_IL_PERIPH => {
            // The backing window follows the current peripheral count. Its
            // region remains limited to the visible island by set_region().
            place();
            update();
            if st.shown && !st.running { paint(); }
            return LRESULT(0);
        }
        0x0219 => {
            // Invalidate connected-device batteries after PnP arrival or removal.
            if (wp.0 == 0x8000 || wp.0 == 0x8004) && peripherals_enabled_in_notch() {
                crate::perifericos::invalidate();
                crate::perifericos::refresh();
            }
        }
        WM_POWERBROADCAST => {
            if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize && st.on {
                let mut ps = SYSTEM_POWER_STATUS::default();
                if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 {
                    let ac = ps.ACLineStatus == 1;
                    let pct = ps.BatteryLifePercent as i32;
                    let low = !ac && matches!(pct, 20 | 10 | 5) && pct != st.bat_pct;
                    if ac != st.bat_ac || low {
                        st.bat_ac = ac;
                        st.bat_pct = pct;
                        st.saver = ps.SystemStatusFlag != 0;
                        if ac {
                            st.charge_start = GetTickCount64();
                            SetTimer(h, 7291, 16, None);
                        }
                        show_hud(Hud::Bat, 2500);
                    }
                    st.bat_pct = pct;
                    if notch() && st.mode == Mode::Idle && !st.running { paint(); }
                }
            }
            return LRESULT(1);
        }
        WM_TIMER => {
            match wp.0 {
                7291 => {
                    if !st.hud_on || st.hud != Hud::Bat || !st.bat_ac || GetTickCount64().saturating_sub(st.charge_start) >= 2200 {
                        let _ = KillTimer(h, 7291);
                    }
                    if !st.running { paint(); }
                }
                TM_CAPTURE_RECORDING => {
                    let _ = KillTimer(h, TM_CAPTURE_RECORDING);
                    if CAPTURE_RECORDING.get().status > 2 {
                        CAPTURE_RECORDING.get().status = 0;
                        update();
                        if !st.running { paint(); }
                    }
                }
                TM_CLAUDE => { if claude_anima() || !st.running { paint(); } return LRESULT(0); }
                TM_T3 => {
                    if st.shown && !st.running {
                        paint();
                    }
                }
                TM_BORING_MIRROR => {
                    if st.mode != Mode::Open || st.tab != TAB_HOME || !ilha_mirror::active() || crate::leve::tela_apagada() {
                        stop_boring_mirror();
                        update();
                    } else if !st.running {
                        paint();
                    }
                }
                TM_BORING_STATUS => {
                    if notch() && st.mode == Mode::Open {
                        central::refresh_bluetooth_batteries();
                        if BORING_BATTERY_DETAILS.load(Ordering::Relaxed) && st.has_battery { refresh_boring_power(); }
                        update();
                    }
                    if matches!(st.mode, Mode::Open | Mode::Idle) && !st.running {
                        paint();
                    }
                }
                TM_FULL => {
                    let _ = KillTimer(h, TM_FULL);
                    st.full_pendente = false;
                    st.full_checado = 0;
                    set_fullscreen(bloqueio::active());
                }
                TM_SOME => {
                    let _ = KillTimer(h, TM_SOME);
                    if st.full && st.shown {
                        hide_now();
                    }
                }
                TM_CLIP => {
                    let _ = KillTimer(h, TM_CLIP);
                    read_clipboard();
                    if st.mode == Mode::Open && st.tab == TAB_CLIP && !st.running {
                        paint();
                    }
                }
                TM_EQ => {
                    if st.eq_timer_ms != 0 && !st.running && !crate::leve::tela_apagada() {
                        step_bars(anim::now(), media_bar_interval());
                        paint();
                        set_media_timer(media_timer_interval());
                    }
                }
                TM_HOVER => {
                    let _ = KillTimer(h, TM_HOVER);
                    if st.press_hit != HitId::None { return LRESULT(0); }
                    if st.hover_in && !matches!(st.mode, Mode::Open | Mode::Peek | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools) {
                        if st.mode == Mode::Claude { st.tab = TAB_CLAUDE; }
                        if st.mode == Mode::Timer {
                            st.tab = TAB_TIMER;
                        } else if st.mode == Mode::Claude {
                            st.tab = TAB_CLAUDE;
                        }
                        st.open_on = true;
                        DE_PASSAGEM.store(true, Ordering::Relaxed);
                        update();
                    }
                }
                TM_LEAVE => {
                    let _ = KillTimer(h, TM_LEAVE);
                    let passagem = DE_PASSAGEM.load(Ordering::Relaxed) && !ia().digitando && !px().liga && !st.drag_in;
                    // Discord (Ether, build-66): a ilha grande aberta desce para baixo da barra de menus; o ponteiro que a
                    // abriu (lá no alto) ficava fora do painel, ela fechava, subia de novo sob o ponteiro e reabria (piscava
                    // sem parar). Com o ponteiro na faixa logo acima do painel, ela espera
                    if passagem && st.open_on && ia().grande && st.mode == Mode::Open && st.foto.is_none() {
                        let mut c = POINT::default();
                        let mut wr = RECT::default();
                        let _ = GetCursorPos(&mut c);
                        let _ = GetWindowRect(h, &mut wr);
                        let k = sc();
                        let b = box_of(Mode::Open);
                        let (l_, r_) = (wr.left + (b.left * k) as i32, wr.left + (b.right * k) as i32);
                        let topo = wr.top + (b.top * k) as i32 + 4;
                        if c.x >= l_ && c.x < r_ && c.y < topo && c.y >= wr.top - 2 {
                            SetTimer(h, TM_LEAVE, 250, None);
                            return LRESULT(0);
                        }
                    }
                    if st.open_on && st.foto.is_none() && !passagem && (aba_chat() || ia().digitando || px().liga || st.drag_in) {
                        // o Chat: não fecha porque o ponteiro saiu; espera um clique fora (TM_FORA)
                        fora_vigia();
                    } else if st.open_on && st.foto.is_none() && !passagem {
                        // as outras abas: ficam 3,5 s esperando o ponteiro voltar (o clique fora fecha antes)
                        fora_vigia();
                        if !st.hover_in {
                            SetTimer(h, TM_SAIDA, 3500, None);
                        }
                    } else if !st.hover_in && !st.drag_in && !ia().digitando && !px().liga {
                        log!("ilha: ponteiro saiu, fecha");
                        close();
                        if st.peek_on {
                            SetTimer(h, TM_PEEK, 1500, None);
                        }
                        if st.temp {
                            SetTimer(h, TM_TEMPOFF, 700, None);
                        }
                    }
                }
                TM_FORA => {
                    if !st.open_on {
                        fora_vigia();
                    } else {
                        let apertado = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) as u16 & 0x8001 != 0);
                        let mut c = POINT::default();
                        let _ = GetCursorPos(&mut c);
                        let sob = WindowFromPoint(c);
                        // a janela da Ilha (ou algo dela) sob o ponteiro: não é fora
                        let dela = sob == h || GetAncestor(sob, GA_ROOT) == h || sob == st.faixa;
                        if apertado && !dela && !st.drag_in && !px().liga {
                            let _ = KillTimer(h, TM_FORA);
                            log!("ilha: clique fora, fecha");
                            close();
                            if st.peek_on {
                                SetTimer(h, TM_PEEK, 1500, None);
                            }
                            if st.temp {
                                SetTimer(h, TM_TEMPOFF, 700, None);
                            }
                        }
                    }
                }
                TM_MONITOR => monitor_segue(),
                TM_PRIVSEM => {
                    // o comando começou ou acabou sem o registro mudar: recalcula a bolinha (o WM_IL_PRIV decide se
                    // o relógio continua)
                    post(WM_IL_PRIV, 0, 1);
                }
                TM_PALAVRA => {
                    let a = ia();
                    if !a.on || !a.palavra {
                        let _ = KillTimer(h, TM_PALAVRA);
                    } else if a.fase == IaFase::Nada && !a.nome.is_empty() && !crate::voz::ouvindo() && !crate::voz::palavra_viva() {
                        log!("ilha: a escuta do nome tinha parado; ligando de novo");
                        a.pal_atual.clear();
                        ia_palavra_liga();
                    }
                }
                TM_SAIDA => {
                    let _ = KillTimer(h, TM_SAIDA);
                    if st.open_on && !st.hover_in && !st.drag_in && !ia().digitando && !px().liga && !aba_chat() {
                        log!("ilha: 3,5 s sem o ponteiro voltar, fecha");
                        close();
                        if st.peek_on {
                            SetTimer(h, TM_PEEK, 1500, None);
                        }
                        if st.temp {
                            SetTimer(h, TM_TEMPOFF, 700, None);
                        }
                    }
                }
                TM_TEMPOFF => {
                    let _ = KillTimer(h, TM_TEMPOFF);
                    if st.temp && !st.open_on && !st.drag_in && !st.hover_in {
                        st.temp = false;
                        update();
                    }
                }
                TM_ARRASTO => {
                    // botão apertado e andando: a faixa espera o arquivo no topo
                    let botao = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    if GetAsyncKeyState(botao.0 as i32) >= 0 {
                        let _ = KillTimer(h, TM_ARRASTO);
                        let _ = ShowWindow(st.faixa, SW_HIDE);
                    } else if !IsWindowVisible(st.faixa).as_bool() && ((p.x - st.botao_em.x).abs() > 12 || (p.y - st.botao_em.y).abs() > 12) {
                        poe_faixa();
                    }
                }
                TM_PEEK => {
                    let _ = KillTimer(h, TM_PEEK);
                    if !(st.hover_in && st.mode == Mode::Peek) {
                        st.peek_on = false;
                        st.peek = Peek::default();
                        update();
                    }
                }
                TM_HUD => {
                    if matches!(st.press_hit, HitId::BoringHudVolume | HitId::BoringHudBrightness) {
                        SetTimer(h, TM_HUD, 800, None);
                    } else {
                        let _ = KillTimer(h, TM_HUD);
                        st.hud_on = false;
                        update();
                        if !st.running { paint(); }
                    }
                }
                TM_PAUSE => {
                    let _ = KillTimer(h, TM_PAUSE);
                    st.pause_hold = false;
                    update();
                }
                TM_GONE => {
                    let _ = KillTimer(h, TM_GONE);
                    post(WM_IL_MEDIA, 1, 0); // w = 1: aplica mesmo sem mídia
                }
                TM_STATS => {
                    sample_stats();
                    if !st.running {
                        paint();
                    }
                }
                TM_IA => {
                    step_ia_bars();
                    let a = ia();
                    // a voz acabou: fica mais um pouco para ler e fecha
                    if a.fase == IaFase::Resposta && !a.fim_marcado && !crate::voz::falando() {
                        a.fim_marcado = true;
                        if px().liga && LIGA_FIM.swap(false, Ordering::SeqCst) {
                            px_liga_encerra(); // pediram para encerrar: a ligação acaba depois da despedida
                        } else if px().liga {
                            px_liga_proxima(350); // a ligação: acabou de falar, volta a ouvir
                        } else if CONTINUO.load(Ordering::SeqCst) {
                            SetTimer(h, TM_CONT, 450, None); // a conversa contínua: volta a ouvir
                        } else {
                            SetTimer(h, TM_IAFIM, 2600, None);
                        }
                    }
                    if !st.running {
                        paint();
                    }
                    update_timers();
                }
                TM_CONT => {
                    let _ = KillTimer(h, TM_CONT);
                    if ia().fase == IaFase::Resposta {
                        cont_ouvir();
                    }
                }
                TM_LIGA => {
                    let _ = KillTimer(h, TM_LIGA);
                    px_liga_ouvir();
                }
                TM_IAFIM => {
                    let _ = KillTimer(h, TM_IAFIM);
                    if ia().fase == IaFase::Resposta && px().liga {
                        px_liga_ouvir();
                    } else if ia().fase == IaFase::Resposta && CONTINUO.load(Ordering::SeqCst) {
                        cont_ouvir(); // sem voz, depois do tempo de ler
                    } else if ia().fase == IaFase::Resposta {
                        if st.hover_in {
                            SetTimer(h, TM_IAFIM, 1500, None); // o ponteiro em cima segura
                        } else {
                            ia_fecha();
                        }
                    }
                }
                TM_IALEMBRA => {
                    // um lembrete chegou na hora: a ilha mostra e fala (ocupada ou em tela cheia: na próxima volta)
                    if !ia().on || !crate::assistente::tem_pendentes() {
                        let _ = KillTimer(h, TM_IALEMBRA);
                    } else if ia().fase == IaFase::Nada && !st.full {
                        let v = crate::assistente::vencidos();
                        if !v.is_empty() {
                            log!("ilha: IA lembrete ({})", v.len());
                            crate::voz::palavra_parar();
                            let a = ia();
                            a.pal_atual.clear();
                            a.ouvido = tr("Lembrete");
                            a.adereco = Adereco::Sino;
                            a.feito.clear();
                            let falar = a.voz;
                            ia_resposta(format!("{} {}", tr("Lembrete:"), v.join("; ")), false, falar);
                        }
                    }
                }
                TM_PISCA => {
                    // o mascote pisca ou faz uma cena a cada 3 a 6 s (só enquanto aparece parado: a IA já tem quadros)
                    let _ = KillTimer(h, TM_PISCA);
                    if ia().mascote && st.shown && (matches!(st.mode, Mode::Idle | Mode::Timer) || (st.mode == Mode::Media && !st.m.playing) || (st.mode == Mode::Open && (ia().grande || (st.tab == TAB_IA && ia().sub == SUB_INICIO)))) {
                        sorteia_cena();
                        SetTimer(h, TM_PISCAQ, 33, None);
                    }
                    SetTimer(h, TM_PISCA, 3000 + GetTickCount() % 3000, None);
                }
                TM_PISCAQ => {
                    if anim::now() - ia().pisca_at > 260.0 && anim::now() - ia().cena_at > CENA_MS + 40.0 {
                        let _ = KillTimer(h, TM_PISCAQ);
                    }
                    if !st.running {
                        paint();
                    }
                }
                TM_IAMUSICA => {
                    let _ = KillTimer(h, TM_IAMUSICA);
                    let m = std::mem::take(&mut ia().musica);
                    if !m.is_empty() {
                        ia_musica(&m);
                    }
                }
                TM_OLA => {
                    let _ = KillTimer(h, TM_OLA);
                    ola();
                }
                TM_CAPS => {
                    let _ = KillTimer(h, TM_CAPS);
                    st.caps = GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0;
                    if st.on && !st.full {
                        show_hud(Hud::Caps, 1300);
                    }
                }
                TM_FLASH => {
                    let _ = KillTimer(h, TM_FLASH);
                    st.flash_clip = -1;
                    if !st.running {
                        paint();
                    }
                }
                TM_TICK => {
                    if st.t_run && crate::isla_bridge::enabled() && st.t_total > 0.0 {
                        let left = timer_left();
                        crate::isla_bridge::push_timer(&tr("Timer"),&clock(left/1000.0),(left/st.t_total) as f32,st.t_paused);
                    }
                    if st.t_run && !st.t_paused && timer_left() <= 0.0 {
                        crate::isla_bridge::dismiss_timer();
                        st.t_run = false;
                        let _ = KillTimer(h, TM_TICK);
                        crate::isla_bridge::dismiss_timer();
                        shell::sound(&px_som_timer()); // o som escolhido no Timer do painel
                        log!("ilha: timer concluído");
                        let fase = POMODORO.load(Ordering::Relaxed);
                        if fase != 0 {
                            let nova = fase + 1;
                            pomodoro_fase(nova);
                            if st.on {
                                show_peek(Peek { title: pomodoro_nome(nova), sub: format!("Pomodoro · {} min", pomodoro_minutos(nova)), glyph: 0xE916, color: ORANGE, ..Default::default() }, 6000);
                            }
                        } else if st.on {
                            show_peek(Peek { title: tr("Timer concluído"), sub: clock(st.t_total / 1000.0), glyph: 0xE916, color: ORANGE, ..Default::default() }, 6000);
                        } else {
                            update();
                        }
                    } else if st.shown && !st.running {
                        paint();
                    }
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if st.mode == Mode::T3Prompt && st.t3_reply_focus {
                let vk = wp.0 as u32;
                if vk == VK_RETURN.0 as u32 {
                    if let Some(p) = t3_active_prompt() {
                        let ans = st.t3_reply.trim().to_string();
                        if !ans.is_empty() {
                            send_t3_prompt(&p, &ans, false);
                        }
                    }
                    return LRESULT(0);
                } else if vk == VK_ESCAPE.0 as u32 {
                    t3_reply_focus_set(false);
                    paint();
                    return LRESULT(0);
                }
            }
            // o campo de escrever do painel: Ctrl/Alt+A/C/X/V, setas, Home/End, Delete (ilha_painel.rs)
            if px_tecla(h, wp.0 as u32) {
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
        }
        WM_SYSCHAR if ia().digitando => return LRESULT(0), // Alt+letra: sem o bipe
        WM_CHAR => {
            if st.mode == Mode::T3Prompt && st.t3_reply_focus {
                let ch_u = wp.0 as u32;
                if ch_u == 8 {
                    st.t3_reply.pop();
                    paint();
                } else if ch_u >= 32 {
                    if let Some(ch) = char::from_u32(ch_u) {
                        st.t3_reply.push(ch);
                        paint();
                    }
                }
                return LRESULT(0);
            }
            // o campo de escrever do painel: o cursor, a seleção e os atalhos ficam no ilha_painel.rs
            if ia().digitando {
                px_char(wp.0 as u32);
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
        }
        WM_ACTIVATE => {
            if wp.0 & 0xFFFF == 0 && st.t3_reply_focus {
                t3_reply_focus_set(false);
                if !st.running {
                    paint();
                }
            }
            if wp.0 & 0xFFFF == 0 && ia().digitando {
                // WA_INACTIVE: clicou fora
                escrita_fim();
                if !st.running {
                    paint();
                }
            }
        }
        WM_GESTURENOTIFY if notch() && boring_gestures() => {
            use comum::windows::Win32::UI::Input::Touch::*;
            // Single-finger vertical pan, without inertia; native Windows gesture messages.
            let cfg = GESTURECONFIG { dwID: GID_PAN, dwWant: 0x01 | 0x02, dwBlock: 0x04 | 0x10 };
            let _ = SetGestureConfig(h, 0, &[cfg], std::mem::size_of::<GESTURECONFIG>() as u32);
            return LRESULT(0);
        }
        WM_GESTURE if notch() && boring_gestures() => {
            use comum::windows::Win32::UI::Input::Touch::*;
            let handle = HGESTUREINFO(l.0 as *mut std::ffi::c_void);
            let mut info = GESTUREINFO { cbSize: std::mem::size_of::<GESTUREINFO>() as u32, ..Default::default() };
            if GetGestureInfo(handle, &mut info).is_ok() && info.dwID == GID_PAN.0 {
                let y = info.ptsLocation.y as i32;
                if info.dwFlags & GF_BEGIN != 0 {
                    let mut q = POINT { x: info.ptsLocation.x as i32, y };
                    let _ = comum::windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut q);
                    let p = pt(q.x as f32 / sc(), q.y as f32 / sc());
                    // Do not steal scroll gestures from the calendar, shelf, or transcription.
                    let header = p.y <= top_off() + head_h() + 4.0;
                    let eligible = header && !matches!(st.mode, Mode::FlowLive | Mode::T3Prompt | Mode::Ia | Mode::Peek | Mode::Hud | Mode::CaptureTools);
                    BORING_GESTURE_Y.store(if eligible { y } else { i32::MIN }, Ordering::Relaxed);
                }
                let start = BORING_GESTURE_Y.load(Ordering::Relaxed);
                if start != i32::MIN {
                    let delta = (y - start) as f32 / sc().max(0.5);
                    if delta >= boring_gesture_threshold() && st.mode != Mode::Open {
                        let _ = KillTimer(h, TM_HOVER);
                        st.open_on = true;
                        DE_PASSAGEM.store(false, Ordering::Relaxed);
                        BORING_GESTURE_Y.store(i32::MIN, Ordering::Relaxed);
                        update();
                    } else if delta <= -boring_gesture_threshold() && boring_close_gesture() && st.mode == Mode::Open && !ia().digitando && !px().liga && !st.drag_in {
                        BORING_GESTURE_Y.store(i32::MIN, Ordering::Relaxed);
                        close();
                    }
                }
                if info.dwFlags & GF_END != 0 { BORING_GESTURE_Y.store(i32::MIN, Ordering::Relaxed); }
                let _ = CloseGestureInfoHandle(handle);
                return LRESULT(0);
            }
        }
        WM_MOUSEWHEEL => {
            if notch() && boring_gestures() && matches!(st.mode, Mode::Idle | Mode::Media | Mode::Timer | Mode::Open) {
                let mut q = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
                let _ = comum::windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut q);
                let p = pt(q.x as f32 / sc(), q.y as f32 / sc());
                let header_h = if st.mode == Mode::Open { boring_header_h() } else { head_h() };
                if p.y <= top_off() + header_h {
                    let delta = ((wp.0 >> 16) as u16 as i16) as i32;
                    let now = GetTickCount64();
                    let mut acc = BORING_SCROLL_GESTURE.lock().unwrap();
                    if now.saturating_sub(acc.0) > 300 || (acc.1 != 0 && acc.1.signum() != delta.signum()) { acc.1 = 0; }
                    acc.0 = now;
                    acc.1 = acc.1.saturating_add(delta);
                    let threshold = (boring_gesture_threshold() * 2.5) as i32;
                    let open = acc.1 <= -threshold && st.mode != Mode::Open;
                    let close_it = acc.1 >= threshold && st.mode == Mode::Open && boring_close_gesture() && !ia().digitando && !px().liga && !st.drag_in;
                    if open || close_it { acc.1 = 0; }
                    drop(acc);
                    if open {
                        let _ = KillTimer(h, TM_HOVER);
                        st.open_on = true;
                        DE_PASSAGEM.store(false, Ordering::Relaxed);
                        update();
                    } else if close_it { close(); }
                    return LRESULT(0);
                }
            }
            if notch() && st.mode == Mode::Open && st.tab == TAB_HOME {
                let mut q = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
                let _ = comum::windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut q);
                if let Some(hit) = hit_at(pt(q.x as f32 / sc(), q.y as f32 / sc())) {
                    let step = ((wp.0 >> 16) as u16 as i16) as i32 / 120;
                    if matches!(hit.id, HitId::Seek | HitId::AppVol) {
                        static WHEEL: Global<(HitId, f64, i32)> = Global::new((HitId::None, 0.0, 0));
                        let wheel = WHEEL.get();
                        let now = anim::now();
                        if wheel.0 != hit.id || now - wheel.1 > 400.0 { *wheel = (hit.id, now, 0); }
                        wheel.1 = now;
                        let ticks = wheel_ticks(&mut wheel.2, (wp.0 >> 16) as i16);
                        if ticks != 0 {
                            let fine = wp.0 & 4 != 0; // MK_SHIFT
                            if hit.id == HitId::Seek {
                                boring_seek_to(boring_media_pos() + ticks as f64 * if fine { 1.0 } else { 5.0 });
                            } else if av().tem && !av().geral && av().aumid == st.m.aumid {
                                app_vol_poe(av().v + ticks as f32 * if fine { 0.01 } else { 0.05 });
                            }
                            if !st.running { paint(); }
                        }
                        return LRESULT(0);
                    }
                    if hit.id == HitId::BoringCalendarDay {
                        let day = BORING_DAY.load(Ordering::Relaxed);
                        BORING_AGENDA_UPCOMING.store(false, Ordering::Relaxed);
                        BORING_DAY.store((day - step).clamp(-7, 14), Ordering::Relaxed);
                        BORING_AGENDA_SCROLL.store(0, Ordering::Relaxed);
                        paint();
                        return LRESULT(0);
                    }
                    if matches!(hit.id, HitId::BoringCalendarList | HitId::BoringReminderComplete | HitId::BoringCalendarOpen | HitId::BoringMeetingJoin) {
                        let limit = BORING_DRAWN_AGENDA.get().as_ref().map_or(0, |agenda| agenda.items.len().saturating_sub(boring_agenda_linhas(120.0 + boring_home_folga()))) as i32;
                        let cur = BORING_AGENDA_SCROLL.load(Ordering::Relaxed);
                        BORING_AGENDA_SCROLL.store((cur - step).clamp(0, limit), Ordering::Relaxed);
                        paint();
                        return LRESULT(0);
                    }
                }
            }
            if px_roda(wp, l) {
                return LRESULT(0);
            }
            if st.mode == Mode::Open && st.tab == TAB_T3 && ia().grande {
                let delta = -(((wp.0 >> 16) as u16 as i16) as i32 / 120);
                if delta != 0 {
                    let mut q = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
                    let _ = comum::windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut q);
                    let p = pt(q.x as f32 / sc(), q.y as f32 / sc());
                    if st.t3_view == 1 && hit_at(p).is_some_and(|hit| matches!(hit.id, HitId::T3ActivityRow | HitId::T3ActivityPage)) {
                        scroll_t3_activity(delta);
                        return LRESULT(0);
                    }
                    if hit_at(p).is_some_and(|hit| matches!(hit.id, HitId::T3TaskList | HitId::T3TaskRow | HitId::T3TaskPage)) {
                        scroll_t3_tasks(delta);
                        return LRESULT(0);
                    }
                }
            }
            if st.mode == Mode::Open && st.tab == TAB_IA {
                let a = ia();
                let d = ((wp.0 >> 16) as u16 as i16) as i32 / 120;
                let top = (a.rol[a.sub] as i32 - d).clamp(0, ia_qtd(a.sub).saturating_sub(linhas()) as i32) as usize;
                if top != a.rol[a.sub] {
                    a.rol[a.sub] = top;
                    if !st.running {
                        paint();
                    }
                }
                return LRESULT(0);
            }
            if st.mode == Mode::Open && ia().grande {
                let layout = expanded_layout();
                if layout.max_scroll > 0.0 {
                    let d = ((wp.0 >> 16) as u16 as i16) as i32 / 120;
                    let next = (st.panel_scroll - d as f32 * 36.0).clamp(0.0, layout.max_scroll);
                    if (next - st.panel_scroll).abs() > 0.1 {
                        st.panel_scroll = next;
                        if !st.running {
                            paint();
                        }
                    }
                    return LRESULT(0);
                }
            }
            if st.mode == Mode::Open && st.tab == TAB_CLIP && st.clips.len() > CLIP_ROWS {
                let d = ((wp.0 >> 16) as u16 as i16) as i32 / 120;
                let top = (st.clip_top as i32 - d).clamp(0, (st.clips.len() - CLIP_ROWS) as i32) as usize;
                if top != st.clip_top {
                    st.clip_top = top;
                    if !st.running {
                        paint();
                    }
                }
                return LRESULT(0);
            }
        }
        WM_MOUSEMOVE => {
            let p = lp(l);
            if !st.hover_in {
                st.hover_in = true;
                let _ = KillTimer(h, TM_SAIDA); // voltou: não fecha
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                if st.hover_open && !matches!(st.mode, Mode::Open | Mode::Peek | Mode::Hud | Mode::Ia | Mode::FlowLive | Mode::T3Prompt | Mode::CaptureTools) {
                    if !weather_at(lp(l)) { SetTimer(h, TM_HOVER, 300, None); }
                }
            }
            let _ = KillTimer(h, TM_LEAVE);
            if st.press_hit == HitId::VzBarra && wp.0 & 1 != 0 {
                vz_barra_ponto(p);
                start_frames();
                return LRESULT(0);
            }
            if st.press_hit == HitId::AjSlider && wp.0 & 1 != 0 {
                px_aj_ponto(st.press_arg, p);
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
            if matches!(st.press_hit, HitId::CcBrilho | HitId::CcVolume) && wp.0 & 1 != 0 {
                // arrastando um controle deslizante da Central de Controle
                px_cc_ponto(st.press_hit, p);
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
            if st.press_hit == HitId::Roda && wp.0 & 1 != 0 && px_arrasta(p) {
                // arrastando uma roda do timer
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
            if notch() && st.mode == Mode::Open && st.tab == TAB_HOME && st.press_hit == HitId::Seek && wp.0 & 1 != 0 {
                if let Some(hit) = st.hits.iter().find(|h| h.id == HitId::Seek).copied() {
                    let frac = ((p.x - hit.r.left) / (hit.r.right - hit.r.left).max(1.0)).clamp(0.0, 1.0) as f64;
                    BORING_SEEK_PREVIEW.store((frac * 10000.0).round() as i32, Ordering::Relaxed);
                    start_frames();
                }
                return LRESULT(0);
            }
            if matches!(st.press_hit, HitId::BoringHudVolume | HitId::BoringHudBrightness) && wp.0 & 1 != 0 {
                boring_hud_set(st.press_hit, p);
                paint();
                return LRESULT(0);
            }
            if st.press_hit == HitId::AppVol && wp.0 & 1 != 0 {
                // arrastando o volume do app
                app_vol_do_ponto(p);
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
            // arrastar um arquivo da Estante para fora
            if st.press_hit == HitId::Shelf && wp.0 & 1 != 0 && ((get_x_lparam(l) - st.press_pt.x).abs() > 5 || (get_y_lparam(l) - st.press_pt.y).abs() > 5) {
                let i = st.press_arg as usize;
                st.press_hit = HitId::None;
                if GetCapture() == h {
                    let _ = ReleaseCapture();
                }
                shelf_drag_out(i);
                if !st.running {
                    paint();
                }
                return LRESULT(0);
            }
            let ht = hit_at(p);
            let (mut id, arg) = ht.map(|x| (x.id, x.arg)).unwrap_or((HitId::None, -1));
            if id == HitId::Art {
                id = HitId::None;
            }
            if id != st.hover_hit || arg != st.hover_arg {
                st.hover_hit = id;
                st.hover_arg = arg;
                if ia().grande && st.mode == Mode::Open {
                    start_frames(); // o hover do painel anima com mola
                } else if !st.running {
                    paint();
                }
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            st.hover_in = false;
            let _ = KillTimer(h, TM_HOVER);
            if st.hover_hit != HitId::None {
                st.hover_hit = HitId::None;
                st.hover_arg = -1;
                if !st.running {
                    paint();
                }
            }
            if st.open_on {
                SetTimer(h, TM_LEAVE, 100, None); // Boring Notch hover-exit delay
            }
            if st.peek_on {
                SetTimer(h, TM_PEEK, 1500, None);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            DE_PASSAGEM.store(false, Ordering::Relaxed); // clicou dentro: agora fica aberta como aberta de propósito
            let ht = if matches!(st.mode, Mode::Open | Mode::Ia | Mode::T3Prompt | Mode::CaptureTools) || (notch() && matches!(st.mode, Mode::Hud | Mode::Media)) { hit_at(lp(l)) } else { None };
            st.press_hit = ht.map(|x| x.id).unwrap_or(HitId::None);
            st.press_arg = ht.map(|x| x.arg).unwrap_or(-1);
            st.pressed_queue_video_id = ht.filter(|hit| hit.id == HitId::BoringQueueTrack)
                .and_then(|hit| BORING_DRAWN_MUSIC_QUEUE.get().as_deref()?.get(hit.arg as usize))
                .map(|track| track.id.clone());
            st.press_pt = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
            if notch() && st.mode == Mode::Open && st.tab == TAB_HOME && st.press_hit == HitId::Seek {
                if let Some(hit) = ht {
                    let frac = ((lp(l).x - hit.r.left) / (hit.r.right - hit.r.left).max(1.0)).clamp(0.0, 1.0);
                    BORING_SEEK_PREVIEW.store((frac * 10000.0).round() as i32, Ordering::Relaxed);
                }
            }
            if matches!(st.press_hit, HitId::BoringHudVolume | HitId::BoringHudBrightness) {
                boring_hud_set(st.press_hit, lp(l));
            }
            if st.press_hit == HitId::AppVol {
                app_vol_do_ponto(lp(l));
            }
            if matches!(st.press_hit, HitId::CcBrilho | HitId::CcVolume) {
                px_cc_ponto(st.press_hit, lp(l));
            }
            if st.press_hit == HitId::Roda {
                let p = lp(l);
                let g = px().giro[st.press_arg.clamp(0, 2) as usize] as f32;
                px().arrasto = Some((st.press_arg.clamp(0, 2) as usize, p.y, g, g, false));
            }
            if st.press_hit != HitId::None {
                SetCapture(h);
                if !st.running {
                    paint();
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let p = lp(l);
            if weather_at(p) {
                let b = box_of(Mode::Idle);
                {
                    let _ = KillTimer(h, TM_HOVER);
                    if GetCapture() == h { let _ = ReleaseCapture(); }
                    st.press_hit = HitId::None;
                    let mut win = RECT::default();
                    let _ = GetWindowRect(h, &mut win);
                    let x = (win.left + win.right)/2;
                    let y = win.top + (b.bottom * sc()) as i32;
                    crate::clima_barra::toggle_notch(RECT {left:x, right:x, top:y, bottom:y});
                    return LRESULT(0);
                }
            }
            let (pressed, parg) = (st.press_hit, st.press_arg);
            st.press_hit = HitId::None;
            if GetCapture() == h {
                let _ = ReleaseCapture();
            }
            if notch() && st.mode == Mode::Open && st.tab == TAB_HOME && pressed == HitId::Seek {
                let preview = BORING_SEEK_PREVIEW.swap(-1, Ordering::Relaxed);
                if let Some(hit) = st.hits.iter().find(|h| h.id == HitId::Seek).copied() {
                    click_hit(hit, p);
                } else if preview >= 0 {
                    boring_seek_to(preview as f64 / 10000.0 * boring_media_length().0);
                }
                paint();
                return LRESULT(0);
            }
            if matches!(pressed, HitId::BoringHudVolume | HitId::BoringHudBrightness) {
                boring_hud_set(pressed, p);
                SetTimer(h, TM_HUD, 1500, None);
                paint();
                return LRESULT(0);
            }
            if pressed == HitId::Roda && px_solta() {
                start_frames();
                return LRESULT(0); // arrastou a roda: não é clique
            }
            if pressed != HitId::None {
                match hit_at(p) {
                    Some(ht) if ht.id == pressed && ht.arg == parg => click_hit(ht, p),
                    _ => {
                        if !st.running {
                            paint();
                        }
                    }
                }
                st.pressed_queue_video_id = None;
                return LRESULT(0);
            }
            if matches!(st.mode, Mode::Ia | Mode::T3Prompt | Mode::CaptureTools) {
                return LRESULT(0); // a IA: só a bolinha e o X respondem ao clique
            }
            if st.mode == Mode::FlowLive {
                flow::focus_app();
                return LRESULT(0);
            }
            if st.mode == Mode::Peek {
                let click = st.peek.click.take();
                st.peek_on = false;
                st.peek = Peek::default();
                let _ = KillTimer(h, TM_PEEK);
                update();
                if let Some(c) = click {
                    c();
                }
            } else if st.mode != Mode::Open {
                if st.mode == Mode::Claude { st.tab = TAB_CLAUDE; }
                if hit_at(p).is_some_and(|x| x.id == HitId::T3Wing) {
                    st.tab = TAB_T3;
                }
                let _ = KillTimer(h, TM_HOVER);
                if st.mode == Mode::Claude {
                    st.tab = TAB_CLAUDE;
                }
                st.open_on = true;
                update();
            }
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            let ht = if st.mode == Mode::Open { hit_at(lp(l)) } else { None };
            match ht {
                Some(x) if x.id == HitId::IaItem => {
                    // a aba Assistente: apaga o item
                    ia_item(x.arg.max(0) as usize, true);
                    if !st.running {
                        paint();
                    }
                }
                Some(x) if x.id == HitId::Shelf && (x.arg as usize) < st.shelf.len() => {
                    // tira da Estante (o arquivo fica onde está)
                    st.shelf.remove(x.arg as usize);
                    shelf_save();
                    if !st.running {
                        paint();
                    }
                }
                _ if st.mode == Mode::Open => close(),
                _ if st.mode == Mode::Ia => ia_fecha(),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            place();
            if st.shown {
                update();
                paint();
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, m, wp, l)
}
fn fmt(size: f32, wt: DWRITE_FONT_WEIGHT, a: DWRITE_TEXT_ALIGNMENT, icons: bool) -> IDWriteTextFormat {
    let tf = if !icons && s().theme == Theme::Leopard {
        // Leopard: a Lucida da barra de menus do tema
        let f = ui::format_face("Lucida Sans Unicode", size - 0.5, if wt.0 >= DWRITE_FONT_WEIGHT_SEMI_BOLD.0 { DWRITE_FONT_WEIGHT_BOLD } else { wt });
        unsafe {
            let _ = comum::cjk::alinhar(&f, a);
        }
        f
    } else {
        ui::format(size, wt, icons, a)
    };
    unsafe {
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = comum::cjk::quebrar(&tf, DWRITE_WORD_WRAPPING_NO_WRAP);
        if !icons {
            let sign = ui::dw().CreateEllipsisTrimmingSign(&tf).ok();
            let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let _ = tf.SetTrimming(&t, sign.as_ref());
        }
    }
    tf
}
/// fontes nas proporções do Atoll (título 12,5, artista 11, tempo 10,5); recriadas ao trocar de tema
fn make_fonts() {
    use DWRITE_FONT_WEIGHT_NORMAL as N;
    use DWRITE_FONT_WEIGHT_SEMI_BOLD as SB;
    use DWRITE_TEXT_ALIGNMENT_CENTER as C;
    use DWRITE_TEXT_ALIGNMENT_LEADING as L;
    use DWRITE_TEXT_ALIGNMENT_TRAILING as T;
    let letra_tf = fmt(11.5, SB, C, false);
    unsafe {
        let _ = comum::cjk::quebrar(&letra_tf, DWRITE_WORD_WRAPPING_WRAP);
        // Lyric lines wrap into the available height instead of replacing their ending with an ellipsis.
        let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_NONE, delimiter: 0, delimiterCount: 0 };
        let _ = letra_tf.SetTrimming(&t, None);
    }
    s().fonts = Some(Fonts {
        title: fmt(12.5, SB, L, false),
        sub: fmt(11.0, N, L, false),
        small: fmt(10.5, N, L, false),
        small_r: fmt(10.5, N, T, false),
        small_c: fmt(10.5, N, C, false),
        wing_r: fmt(11.0, SB, T, false),
        big: fmt(28.0, SB, L, false),
        val: fmt(17.0, SB, L, false),
        chip: fmt(12.0, SB, C, false),
        icon_s: fmt(12.0, N, C, true),
        icon_l: fmt(20.0, N, C, true),
        sub_c: fmt(11.0, N, C, false),
        letra: letra_tf,
    });
    // a resposta da IA, com quebra de linha
    let tf = if s().theme == Theme::Leopard { ui::format_face("Lucida Sans Unicode", 12.0, N) } else { ui::format(12.5, N, false, L) };
    unsafe {
        let _ = comum::cjk::quebrar(&tf, DWRITE_WORD_WRAPPING_WRAP);
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    }
    ia().tf_resp = Some(tf);
}
unsafe extern "system" fn def_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}
// ---- issue #468: o fundo de vidro da ilha (ilha_vidro=1), como no C++: uma janela de vidro logo abaixo da ilha, com o
// formato dela (o entalhe: as quinas de cima ficam fora da tela), e o corpo preto vira transparente por cima
struct Vidro {
    back: HWND,
    ok: bool,
    on: bool,
    /// a região da janela de vidro (a mesma da ilha): sem ela, a janela inteira (o painel grande: ~970x650) pegava os
    /// cliques e a rolagem do PC embaixo dela, pois WS_EX_TRANSPARENT sem WS_EX_LAYERED não deixa o clique passar
    /// (issues #507 #516 #546, 02/12/2026)
    /// 07/12/2026: o recorte é o contorno da forma deste quadro (com as orelhas do notch), não mais o retângulo da ilha
    /// None = ainda sem recorte: a janela começa sem nenhum (o retângulo inteiro dela, invisível, pegava os cliques no
    /// alto do Chrome até a 1ª abertura; 07/12/2026)
    rgn: Option<Vec<POINT>>,
    /// a peça de vidro (px): o tamanho FINAL da forma aberta, com folga, e só cresce enquanto o vidro aparece. Antes a
    /// peça mudava a cada quadro da mola e o vidro real ficava parado num tamanho do meio da abertura (~600x340) até a
    /// mola parar, e pulava para o tamanho certo (~360 ms): "quando abre ele fica meio que bugado". Agora a peça é
    /// desenhada uma vez e o que anda com a mola é o recorte da janela, que o DWM aplica junto com o da ilha
    peca: Option<RectF>,
}
static VIDRO: Global<Vidro> = Global::new(Vidro { back: HWND(std::ptr::null_mut()), ok: false, on: false, rgn: None, peca: None });
/// a foto com o vidro: --painel=ilha:notch+vidro:aberta (o vidro de verdade é outra janela, que a foto não tem)
static VIDRO_FOTO: AtomicBool = AtomicBool::new(false);
fn vidro() -> &'static mut Vidro {
    VIDRO.get()
}
fn usa_vidro() -> bool {
    let v = vidro();
    !notch() && v.on && v.ok && s().theme != Theme::Leopard && s().foto.is_none()
}
/// expandida (painel aberto, a barra do assistente): vidro; fechada, música, avisos e volume: preto
fn vidro_alvo() -> f32 {
    if matches!(s().mode, Mode::Open | Mode::Ia) {
        1.0
    } else {
        0.0
    }
}
/// quanto do corpo é vidro agora (0 sem o fundo de vidro)
fn vidro_k() -> f32 {
    let st = s();
    let foto = st.foto.is_some() && VIDRO_FOTO.load(Ordering::Relaxed) && st.theme != Theme::Leopard;
    if usa_vidro() || foto {
        st.vid.x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn vidro_tinta() -> Cor {
    crate::backdrop::surface_tint(true)
}
/// o contorno da forma (o mesmo do shape_ex) em pontos, para o recorte da janela de vidro; `d` recua a borda para dentro
fn contorno_pts(p: RectF, rt: f32, rb: f32, d: f32) -> Vec<Ponto> {
    let mut v: Vec<Ponto> = Vec::with_capacity(64);
    let quad = |v: &mut Vec<Ponto>, a: Ponto, c: Ponto, b: Ponto| {
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            v.push(pt(u * u * a.x + 2.0 * u * t * c.x + t * t * b.x, u * u * a.y + 2.0 * u * t * c.y + t * t * b.y));
        }
    };
    if !notch() {
        let p = rf(p.left + d, p.top + d, p.right - d, p.bottom - d);
        let r = rb.min((p.bottom - p.top) / 2.0).min((p.right - p.left) / 2.0).max(0.0);
        let (l, t, rr, b) = (p.left, p.top, p.right, p.bottom);
        v.push(pt(l, t + r));
        quad(&mut v, pt(l, t + r), pt(l, t), pt(l + r, t));
        v.push(pt(rr - r, t));
        quad(&mut v, pt(rr - r, t), pt(rr, t), pt(rr, t + r));
        v.push(pt(rr, b - r));
        quad(&mut v, pt(rr, b - r), pt(rr, b), pt(rr - r, b));
        v.push(pt(l + r, b));
        quad(&mut v, pt(l + r, b), pt(l, b), pt(l, b - r));
        return v;
    }
    // o notch: as orelhas em cima (rt) e os cantos de baixo (rb), recuado d nos lados e embaixo (em cima fica colado)
    let (l, r, top, bt) = (p.left + d, p.right - d, p.top, p.bottom - d);
    let rt = rt.clamp(0.0, ((r - l) / 4.0).max(0.0));
    let rb = rb.clamp(0.0, (bt - top - rt).min((r - l - 2.0 * rt) / 2.0).max(0.0));
    v.push(pt(l, top));
    quad(&mut v, pt(l, top), pt(l + rt, top), pt(l + rt, top + rt));
    v.push(pt(l + rt, bt - rb));
    quad(&mut v, pt(l + rt, bt - rb), pt(l + rt, bt), pt(l + rt + rb, bt));
    v.push(pt(r - rt - rb, bt));
    quad(&mut v, pt(r - rt - rb, bt), pt(r - rt, bt), pt(r - rt, bt - rb));
    v.push(pt(r - rt, top + rt));
    quad(&mut v, pt(r - rt, top + rt), pt(r - rt, top), pt(r, top));
    v
}
fn vidro_cria(hi: HINSTANCE) {
    let v = vidro();
    if !v.back.0.is_null() {
        return;
    }
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(def_proc), hInstance: hi, lpszClassName: w!("ShellIlhaFundo"), ..Default::default() });
        v.back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT, w!("ShellIlhaFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
    }
    if !v.back.0.is_null() {
        // nasce com o recorte vazio: nada dela aparece nem pega clique até o vidro ter uma forma
        unsafe {
            SetWindowRgn(v.back, CreateRectRgn(0, 0, 0, 0), false);
        }
        v.rgn = Some(Vec::new());
        apps::ours().push(v.back);
        v.ok = crate::backdrop::attach(v.back);
        log!("ilha: fundo de vidro {}", if v.ok { "pronto" } else { "indisponível (fica o fundo preto)" });
    }
}
/// a janela de vidro segue a da ilha (logo abaixo dela), ou some
fn vidro_segue() {
    let v = vidro();
    if v.back.0.is_null() {
        return;
    }
    let st = s();
    unsafe {
        // o recorte segue a forma deste quadro (o mesmo instante do recorte da ilha); sumindo ou preto: recorte vazio
        let pts: Vec<POINT> = if st.rgn.right > st.rgn.left && st.vid.x > 0.001 {
            let k = sc();
            contorno_pts(shape_rect(), st.rt.x.max(0.0), st.rb.x.max(0.0), 0.5).iter().map(|q| POINT { x: (q.x * k).round() as i32, y: (q.y * k).round() as i32 }).collect()
        } else {
            Vec::new()
        };
        if v.rgn.as_ref() != Some(&pts) {
            let g = if pts.len() >= 3 {
                comum::windows::Win32::Graphics::Gdi::CreatePolygonRgn(&pts, comum::windows::Win32::Graphics::Gdi::WINDING)
            } else {
                CreateRectRgn(0, 0, 0, 0)
            };
            SetWindowRgn(v.back, g, true);
            v.rgn = Some(pts);
        }
        if st.shown && usa_vidro() && IsWindowVisible(st.wnd).as_bool() {
            let mut r = RECT::default();
            let _ = GetWindowRect(st.wnd, &mut r);
            let _ = SetWindowPos(v.back, st.wnd, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        } else {
            let _ = ShowWindow(v.back, SW_HIDE);
        }
    }
}
/// o formato do vidro neste quadro, com a mesma transparência da ilha
fn vidro_pinta() {
    if !usa_vidro() {
        return;
    }
    let st = s();
    let k = sc();
    let v = vidro();
    if st.vid.x <= 0.001 && st.vid.t == 0.0 {
        // preto de novo: a próxima abertura monta a peça do tamanho dela
        v.peca = None;
    } else {
        // a peça cobre a forma de agora e a final (o alvo da mola), com folga para o quique da mola; só cresce
        let p = shape_rect();
        let z = size_of(st.mode);
        let alvo = rf((wmax() - z.w) / 2.0, p.top, (wmax() + z.w) / 2.0, p.top + z.h);
        let f = 16.0;
        let mut q = rf(p.left.min(alvo.left) - f, -40.0, p.right.max(alvo.right) + f, p.bottom.max(alvo.bottom) + f);
        q = rf((q.left * k).floor(), (q.top * k).floor(), (q.right * k).ceil(), (q.bottom * k).ceil());
        v.peca = Some(match v.peca {
            Some(o) if o.left <= q.left && o.top <= q.top && o.right >= q.right && o.bottom >= q.bottom => o,
            Some(o) => rf(o.left.min(q.left), o.top.min(q.top), o.right.max(q.right), o.bottom.max(q.bottom)),
            None => q,
        });
    }
    if let Some(r) = v.peca {
        let pc = crate::backdrop::Piece { r, radius: 0.0, ..Default::default() };
        crate::backdrop::set_pieces(v.back, wmax() * k, hmax() * k, &[pc], vidro_tinta(), crate::backdrop::PANEL_FROST);
    }
    // o vidro fica inteiro embaixo do preto: quem faz a troca é o preto do corpo da ilha (que anda no mesmo quadro)
    crate::backdrop::fade(v.back, if st.vid.x > 0.001 { st.a.x.clamp(0.0, 1.0) } else { 0.0 }, 1.0, 0.0, 0.0);
    vidro_segue();
}
pub fn create(hi: HINSTANCE) -> bool {
    let st = s();
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: w!("ShellIlha"), ..Default::default() });
        st.wnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, w!("ShellIlha"), w!("Ilha Dinâmica"), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        if st.wnd.0.is_null() {
            return false;
        }
        WND.store(st.wnd.0 as isize, Ordering::Relaxed);
        st.s.hwnd = st.wnd;
        st.theme = theme_now();
        make_fonts();
        let mut ps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag & 128 == 0 {
            st.has_battery = true;
            st.bat_ac = ps.ACLineStatus == 1;
            st.bat_pct = ps.BatteryLifePercent as i32;
        }
        shelf_load();
        let dt: IDropTarget = Alvo { faixa: false, files: std::cell::Cell::new(false) }.into();
        let _ = RegisterDragDrop(st.wnd, &dt);
        std::mem::forget(dt);
        // a faixa invisível do arrasto com a Ilha desligada (issue #40)
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(def_proc), hInstance: hi, lpszClassName: w!("ShellIlhaArrasto"), ..Default::default() });
        st.faixa = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("ShellIlhaArrasto"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        if !st.faixa.0.is_null() {
            let _ = SetLayeredWindowAttributes(st.faixa, COLORREF(0), 1, LWA_ALPHA);
            let ft: IDropTarget = Alvo { faixa: true, files: std::cell::Cell::new(false) }.into();
            let _ = RegisterDragDrop(st.faixa, &ft);
            std::mem::forget(ft);
            apps::ours().push(st.faixa);
        }
    }
    vidro().on = shell::setting("ilha_vidro", "0") == "1";
    if vidro().on {
        vidro_cria(hi);
    }
    place();
    reload();
    unsafe { SetTimer(st.wnd, TM_OLA, 2500, None) }; // o "olá" depois que a mesa assenta (issue #8)
    true
}
pub fn weather_changed() {
    let st = s();
    if st.mode == Mode::Idle && st.shown {
        update();
        if !st.running {
            paint();
        }
    }
}
pub fn reload() {
    let st = s();
    if st.wnd.0.is_null() && st.foto.is_none() {
        return;
    }
    let was = st.on;
    st.on = shell::setting("ilha", "0") == "1";
    st.claude_on = shell::setting("ilha_claude","0") == "1";
    claude_liga();
    if !shell::foto() { crate::isla_bridge::probe(); }
    vidro().on = shell::setting("ilha_vidro", "0") == "1"; // issue #468
    if vidro().on {
        if let Ok(hi) = unsafe { comum::windows::Win32::System::LibraryLoader::GetModuleHandleW(None) } {
            vidro_cria(hi.into());
        }
    }
    vidro_segue();
    st.letra_on = shell::setting("ilha_letra", "0") == "1"; // desligada até a pessoa pedir (a busca usa a internet)
    LETRA_ATIVA.store(st.letra_on && st.m.has, Ordering::Relaxed);
    {
        // a IA (desligada por padrão; precisa de um serviço escolhido em Apple Intelligence e Siri)
        let a = ia();
        a.on = shell::setting("ilha_ia", "0") == "1";
        a.voz = shell::setting("ilha_ia_voz", "1") != "0";
        a.palavra = shell::setting("ilha_ia_palavra", "0") == "1";
        // o nome que a pessoa escolheu para chamar a IA (Ajustes: "Nome do assistente"); padrão "Hey Siri"
        a.nome = shell::setting("ilha_ia_nome", "Hey Siri");
        if !(2..=40).contains(&a.nome.chars().count()) {
            a.nome = "Hey Siri".into();
        }
        a.motor = shell::setting("ilha_ia_motor", "windows");
        a.voz_nome = if a.motor == "windows" { shell::setting("ilha_ia_voz_nome", "") } else { shell::setting(&format!("ilha_ia_voz_{}", a.motor), "") };
        a.mascote = shell::setting("ilha_mascote", "0") == "1";
        let indice = |k: &str, v: &[&str]| {
            let x = shell::setting(k, v[0]);
            v.iter().position(|y| *y == x).unwrap_or(0)
        };
        a.m_cor = indice("ilha_mascote_cor", &MASC_COR);
        a.m_olhos = indice("ilha_mascote_olhos", &MASC_OLHOS);
        a.m_acess = indice("ilha_mascote_acessorio", &MASC_ACESS);
        a.m_tipo = indice("ilha_mascote_tipo", &MASC_TIPO);
        // Preserve the selectable expanded-panel design, including medium size and Flow style.
        let tam = shell::setting("ilha_tamanho", "normal");
        let panel_design = shell::setting("ilha_painel_estilo", "limpo");
        // One visual system for the notch; the other legacy modes retain their settings.
        let boring = shell::setting("ilha_estilo", "notch") == "notch";
        st.hub_style = tam == "hub" || panel_design == "hub";
        a.grande = boring || tam == "grande" || tam == "medio" || st.hub_style;
        a.panel_z = if tam == "medio" { PANEL_Z_MEDIO } else { PANEL_Z_GRANDE };
        st.painel_estilo = panel_design;
        st.expanded_content_override_h = 0.0;
        if !st.hub_style && !boring {
            st.hub_music = false;
            st.panel_scroll = 0.0;
        }
        CAPA_BUSCA.store(shell::setting("ilha_capa_busca", "1") != "0", Ordering::Relaxed);
        crate::isla_bridge::probe();
    }
    if st.foto.is_none() {
        if !ia().on {
            ia_fecha();
            if st.tab == TAB_IA && !(ia().mascote && ia().sub == SUB_PERSONALIZAR) {
                st.tab = TAB_HOME;
            }
        }
        ia_palavra_liga();
        unsafe {
            if ia().on && ia().palavra {
                SetTimer(st.wnd, TM_PALAVRA, 5000, None);
            } else {
                let _ = KillTimer(st.wnd, TM_PALAVRA);
            }
            if ia().on && crate::assistente::tem_pendentes() {
                SetTimer(st.wnd, TM_IALEMBRA, 20000, None);
            }
            if ia().mascote {
                SetTimer(st.wnd, TM_PISCA, 3500, None);
            } else {
                let _ = KillTimer(st.wnd, TM_PISCA);
            }
        }
    }
    let est = shell::setting("ilha_estilo", "notch");
    let ns = match est.as_str() {
        "ilha" => Style::Ilha,
        "notificacao" => Style::Aviso,
        _ => Style::Notch,
    };
    st.notes_on = shell::setting("ilha_notificacoes", "1") != "0";
    st.vol_on = shell::setting("ilha_volume", "1") != "0";
    st.copy_on = shell::setting("ilha_copiado", "1") != "0";
    st.hover_open = ns == Style::Notch || shell::setting("ilha_passar", "1") != "0";
    // a posição e o "aparecer com a barra oculta" (Discord, 04/12/2026); ver DESVIO_Y e NO_TOPO
    NO_TOPO.store(shell::setting("ilha_no_topo", "0") == "1" && shell::setting("barra_ocultar", "0") == "1", Ordering::Relaxed);
    let dy = shell::setting("ilha_desvio_y", "0").trim().parse::<f32>().unwrap_or(0.0).clamp(0.0, 200.0).round() as i32;
    DESVIO_Y.store(dy, Ordering::Relaxed);
    // Discord, rodada 2 (05/12/2026): tamanho, contorno, monitor e a bolinha sem a escuta do WacOS; ver ESCALA, CONTORNO,
    // TODOS e PRIV_SEM_WACOS. Lidos aqui (o Setting tem cache) e guardados em atômicos para o desenho
    let pct = shell::setting("ilha_escala", "100").trim().parse::<f32>().unwrap_or(100.0).clamp(70.0, 150.0).round() as i32;
    ESCALA.store(pct, Ordering::Relaxed);
    CONTORNO.store(shell::setting("ilha_contorno", "0") == "1", Ordering::Relaxed);
    TODOS.store(shell::setting("ilha_monitor", "principal") == "todos", Ordering::Relaxed);
    PRIV_SEM_WACOS.store(shell::setting("privacidade_sem_wacos", "0") == "1", Ordering::Relaxed);
    st.claude_on = shell::setting("ilha_claude", "0") == "1";
    claude_liga();
    let th = theme_now();
    if th != st.theme || st.fonts.is_none() {
        st.theme = th;
        make_fonts();
    }
    if st.on && st.foto.is_none() {
        media_start();
        static THREADS: AtomicBool = AtomicBool::new(false);
        if !THREADS.swap(true, Ordering::Relaxed) {
            // microfone/câmera, downloads e a área de transferência: só depois de ligar a ilha
            start_privacy();
            std::thread::spawn(downloads_thread);
            flow::start(st.wnd, WM_IL_FLOW);
            t3code::start(st.wnd, WM_IL_T3);
            simpmusic::set_notify(st.wnd, WM_IL_SIMP);
            if st.clips.is_empty() {
                load_clips();
            }
            unsafe {
                let _ = AddClipboardFormatListener(st.wnd);
            }
        }
    }
    if st.on != was || ns != st.style {
        log!("ilha: {} ({est})", if st.on { "ligada" } else { "desligada" });
    }
    if ns != st.style && st.shown {
        // trocou de estilo: some e volta no outro formato
        st.style = ns;
        unsafe {
            let _ = ShowWindow(st.wnd, SW_HIDE);
        }
        st.shown = false;
        st.rgn = RECT::default();
        st.mode = Mode::Hidden;
    }
    st.style = ns;
    if !st.vol_on && st.hud == Hud::Vol {
        st.hud_on = false;
    }
    if !st.notes_on {
        st.peek_on = false;
    }
    monitor_vigia();
    // o filtro da bolinha pode ter mudado: recalcula já
    if st.foto.is_none() {
        post(WM_IL_PRIV, 0, 1);
    }
    place();
    update();
    // o vidro (ou o tema) pode ter mudado sem a ilha mudar de tamanho: redesenha já (01/12/2026: desligado o vidro, o corpo
    // continuava pintado transparente até a ilha mexer, e o vidro "não saía")
    vidro_segue();
    if st.shown && st.foto.is_none() && !st.running {
        st.rgn = RECT::default();
        paint();
    }
}
/// tela cheia no monitor principal: Direct3D exclusivo ou apresentação, ou a janela mais de cima daquele monitor
/// cobrindo a tela inteira (pula as nossas, as escondidas, as transparentes ao clique e os avisos pequenos). Vale também
/// a tela cheia que esconde o Dock e a barra: um app da Loja continua "maximizado com título" em tela cheia, e uma janela
/// média por cima do vídeo fazia a Ilha ficar. Janela nula: Direct3D exclusivo ou apresentação
fn janela_cheia() -> Option<HWND> {
    if let Some(h) = crate::mydockfinder::launchpad_on(mon_ilha()) {
        return Some(h);
    }
    unsafe {
        if let Ok(q) = SHQueryUserNotificationState() {
            if q == QUNS_RUNNING_D3D_FULL_SCREEN || q == QUNS_PRESENTATION_MODE {
                return Some(HWND::default());
            }
        }
        if let Some(j) = crate::principal::janela_cheia(mon_ilha()) {
            return Some(j);
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        // o monitor onde a ilha está (com ilha_monitor=todos pode não ser o principal)
        if !GetMonitorInfoW(mon_ilha(), &mut mi).as_bool() {
            return None;
        }
        let m = mi.rcMonitor;
        let mon_area = (m.right - m.left) * (m.bottom - m.top);
        let mut h = GetTopWindow(None).unwrap_or_default();
        while !h.0.is_null() {
            let next = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
            let skip = !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || shell::nossa(h);
            if !skip {
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                let sty = GetWindowLongW(h, GWL_STYLE) as u32;
                let transp = ex & WS_EX_TRANSPARENT.0 != 0 || ex & WS_EX_NOACTIVATE.0 != 0 || (ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_LAYERED.0 != 0);
                let mut r = RECT::default();
                let mut x = RECT::default();
                if cloaked == 0 && !transp && GetWindowRect(h, &mut r).is_ok() && IntersectRect(&mut x, &r, &m).as_bool() {
                    let cls = shell::class_name(h);
                    if cls != "Shell_TrayWnd" && cls != "Shell_SecondaryTrayWnd" {
                        if mesa::is_desk_class(&cls) {
                            return None; // chegou na mesa: nada em tela cheia
                        }
                        if r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom {
                            return (!(IsZoomed(h).as_bool() && sty & WS_CAPTION.0 == WS_CAPTION.0)).then_some(h); // maximizada com título não é
                        }
                        if (x.right - x.left) * (x.bottom - x.top) >= mon_area / 4 {
                            return None; // uma janela normal na frente
                        }
                    }
                }
            }
            h = next;
        }
        None
    }
}
/// a saída pode ser animada? Só por cima de vídeo, navegador e afins. Jogo: uma janela "sempre no topo" por cima dele pode
/// tirá-lo da tela cheia. Janela que já é "sempre no topo" (captura de tela): a Ilha sairia na foto
fn sai_animada(j: HWND) -> bool {
    !j.0.is_null() && unsafe { GetWindowLongW(j, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 == 0 && !crate::menubar::janela_de_jogo(j)
}
/// `cheia`: a janela em tela cheia (nula: tela travada, Direct3D exclusivo ou apresentação)
fn apply_full(cheia: Option<HWND>) {
    let st = s();
    let on = cheia.is_some();
    if on == st.full {
        // um jogo entrou (ou a tela travou) no meio da saída animada
        if on && st.shown && !sai_animada(cheia.unwrap_or_default()) {
            hide_now();
        }
        return;
    }
    st.full = on;
    if st.wnd.0.is_null() {
        return;
    }
    if let Some(j) = cheia {
        let anima = st.shown && sai_animada(j);
        log!("ilha: tela cheia, some {} ({})", if anima { "animando" } else { "na hora" }, if j.0.is_null() { "sem janela".into() } else { shell::class_name(j) });
        if anima {
            escrita_fim();
            st.open_on = false;
            st.hover_in = false;
            DE_PASSAGEM.store(false, Ordering::Relaxed);
            unsafe {
                let _ = KillTimer(st.wnd, TM_HOVER);
                let _ = KillTimer(st.wnd, TM_LEAVE);
                SetTimer(st.wnd, TM_SOME, 1200, None);
            }
            st.sobe.t = if anim::reduce_motion() { 0.0 } else { 1.0 };
        } else {
            hide_now();
        }
    } else {
        log!("ilha: saiu da tela cheia");
        unsafe {
            let _ = KillTimer(st.wnd, TM_SOME);
        }
        // escondida: desce do topo; no meio da saída: volta de onde está
        if !st.shown {
            st.sobe = Spr { x: if anim::reduce_motion() { 0.0 } else { 1.0 }, v: 0.0, t: 0.0 };
        }
        st.sobe.t = 0.0;
    }
    update();
}
fn hide_now() {
    let st = s();
    set_media_timer(0);
    unsafe {
        let _ = KillTimer(st.wnd, TM_HOVER);
        let _ = KillTimer(st.wnd, TM_LEAVE);
        let _ = KillTimer(st.wnd, TM_SOME);
        if st.running {
            st.running = false;
            ui::frame_clock(st.wnd, WM_IL_FRAME, false);
        }
        let _ = ShowWindow(st.wnd, SW_HIDE);
        let _ = ShowWindow(st.faixa, SW_HIDE);
    }
    st.shown = false;
    st.rgn = RECT::default();
    // com ilha_vidro=1 o fundo de vidro é outra janela: só o vidro_segue a esconde, e o caminho que o chama
    // (fim da animação para Hidden) não roda aqui, porque o modo já foi trocado à força. Sem isto a pílula de
    // vidro ficava por cima do vídeo em tela cheia
    vidro_segue();
    st.mode = Mode::Hidden;
    st.prev = Mode::Hidden;
    st.open_on = false;
    st.hover_in = false;
    let z = size_of(Mode::Hidden);
    st.w = Spr { x: z.w, v: 0.0, t: z.w };
    st.h = Spr { x: z.h, v: 0.0, t: z.h };
    st.rt = Spr { x: z.rt, v: 0.0, t: z.rt };
    st.rb = Spr { x: z.rb, v: 0.0, t: z.rb };
    st.a = Spr::default();
    st.vid = Spr::default();
    st.sobe = Spr::default();
}
pub fn set_overview(open: bool) {
    let st = s();
    if st.wnd.0.is_null() || st.overview == open {
        return;
    }
    st.overview = open;
    if open {
        hide_now();
    } else {
        update();
    }
}
/// a cada mudança da janela da frente: nada com a Ilha desligada; ligada, no máximo a cada 250 ms, com uma última
/// conferência 250 ms depois do último movimento
pub fn set_fullscreen(locked: bool) {
    let st = s();
    if locked {
        apply_full(Some(HWND::default()));
        return;
    }
    if st.wnd.0.is_null() || !st.on {
        return;
    }
    if let Some(h) = crate::mydockfinder::launchpad_on(mon_ilha()) {
        apply_full(Some(h));
        return;
    }
    let agora = unsafe { GetTickCount64() };
    if agora - st.full_checado < 250 {
        if !st.full_pendente {
            st.full_pendente = true;
            unsafe { SetTimer(st.wnd, TM_FULL, 250, None) };
        }
        return;
    }
    st.full_checado = agora;
    apply_full(janela_cheia());
}
/// Discord (meedo, 07/12): o Launchpad abre TOPMOST por cima de tudo e a Ilha sumia atrás dele até a próxima
/// atualização a pôr de volta em cima (o "notch" piscava). O Launchpad chama isto logo depois de aparecer
pub fn raise() {
    let st = s();
    if st.wnd.0.is_null() || !st.on || !st.shown || st.foto.is_some() {
        return;
    }
    if crate::mydockfinder::launchpad_on(mon_ilha()).is_some() {
        st.full = true;
        hide_now();
        return;
    }
    unsafe {
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}
/// a notificação na Ilha (no lugar do banner do canto); false = a Ilha está desligada
/// `clique`: o que um clique na espiada faz (abrir o app da notificação)
pub fn notificacao(app: &str, titulo: &str, texto: &str, clique: Option<Box<dyn Fn()>>) -> bool {
    let st = s();
    if st.wnd.0.is_null() || !st.on || !st.notes_on || st.full {
        return false;
    }
    let title = if titulo.is_empty() { app.to_string() } else { titulo.to_string() };
    let sub = if !texto.is_empty() {
        texto.to_string()
    } else if titulo.is_empty() {
        String::new()
    } else {
        app.to_string()
    };
    px_toca("Pop"); // ilha_sons
    show_peek(Peek { title, sub, glyph: 0xEA8F, color: WHITE, click: clique, ..Default::default() }, 4500);
    true
}
pub fn volume(level: f32, mute: bool) -> bool {
    let st = s();
    if st.wnd.0.is_null() || !st.on || !st.vol_on || st.full || st.peek_on {
        return false;
    }
    st.vol = level;
    st.mute = mute;
    show_hud(Hud::Vol, 1500);
    true
}
pub fn brilho_repouso(pct: i32) {
    post(WM_IL_BRI, pct.clamp(0, 100) as usize, 1);
}

pub fn brilho(pct: i32) {
    post(WM_IL_BRI, pct.max(0) as usize, 0);
}
pub fn botao_mouse(down: bool, p: POINT) {
    post(WM_IL_BOTAO, down as usize, ((p.y as u16 as isize) << 16) | p.x as u16 as isize);
}
pub fn caps_lock() {
    if s().on {
        post(WM_IL_CAPS, 0, 0);
    }
}
/// o ícone de privacidade do Windows na bandeja mudou (o 25H2 não grava mais o uso de todo programa no registro)
pub fn privacidade_mudou() {
    post(WM_IL_PRIV, 0, 1);
}
/// tomada/bateria, tela apagada/acesa (leve.rs): os timers do visualizador e da IA no ritmo novo
pub fn energia_mudou() {
    post(WM_IL_POWER, 0, 0);
}
/// a Captura de Tela salvou ou copiou
pub fn captura(copiada: bool) {
    let st = s();
    if st.wnd.0.is_null() || !st.on || st.full || st.peek_on || st.mode == Mode::Open {
        return;
    }
    st.shot_clip = copiada;
    st.copy_at = unsafe { GetTickCount() };
    show_hud(Hud::Shot, 1600);
}
/// aviso curto na Ilha, no mesmo formato do "Copiado"
pub fn peripheral_alert(name: &str, icon: &str, level: i32, details: &str) {
    let st = s();
    if st.wnd.0.is_null() || !st.on || st.full { return; }
    st.peripheral = (name.into(), icon.into(), level, details.into());
    show_hud(Hud::Peripheral, 5000);
}
pub fn aviso(texto: &str) {
    let st = s();
    if st.wnd.0.is_null() || !st.on || st.full || st.peek_on || st.mode == Mode::Open {
        return;
    }
    st.aviso_txt = texto.to_string();
    show_hud(Hud::Aviso, 1400);
}
pub fn on() -> bool {
    s().on
}
/// a IA da Ilha (ajuste ilha_ia): Win+J chama; ouve, responde em voz alta e faz as ações permitidas
pub fn ia_on() -> bool {
    ia().on
}
/// qualquer thread: abre a escuta (de novo enquanto ouve: desiste)
pub fn assistente() {
    if ia_on() {
        post(WM_IL_IA, 0, 0);
    }
}
/// a frase como se tivesse sido falada (WM_COPYDATA 'ILIA': scripts e testes)
pub fn assistente_texto(t: &str) {
    if !ia_on() || t.trim().is_empty() {
        return;
    }
    let p = Box::into_raw(Box::new(t.to_string()));
    if !post(WM_IL_IA, 1, p as isize) {
        unsafe { drop(Box::from_raw(p)) };
    }
}
/// #342: a letra — o botão da ilha e o item da barra de menus usam estes
fn letra_h() -> f32 {
    let st = s();
    if st.letra_on && st.m.has && crate::letra::tem() { 34.0 } else { 0.0 }
}
pub fn letra_toggle() {
    let st = s();
    st.letra_on = !st.letra_on;
    LETRA_ATIVA.store(st.letra_on && st.m.has, Ordering::Relaxed);
    media_wake(false);
    shell::set_setting("ilha_letra", if st.letra_on { "1" } else { "0" });
    if st.letra_on && st.m.has {
        crate::letra::tentar_novamente(&st.m.title, &st.m.artist, if st.m.len > 1.0 { st.m.len } else { 0.0 });
    }
    update();
    menubar::update();
    if !st.running && st.shown {
        paint();
    }
}
pub fn letra_pronta() {
    media_wake(false);
    post(WM_IL_LETRA, 0, 0);
}
/// As barras só consultam lyrics em baixa frequência enquanto a opção está ligada e há letra carregada.
pub fn letra_ativa() -> bool {
    let st = s();
    st.letra_on && st.m.has && crate::letra::tem()
}
/// a linha da letra agora (vazio: sem faixa, sem letra ou desligada)
pub fn letra_texto() -> String {
    let st = s();
    // In notch mode lyrics belong to the dedicated music view, not the top bar.
    if notch() && st.on { return String::new(); }
    if !st.m.has || !st.letra_on || !crate::letra::tem() {
        return String::new();
    }
    let len = if st.m.len > 1.0 { st.m.len } else { crate::letra::duracao() };
    let pos = boring_media_pos().min(len.max(0.0));
    crate::letra::texto(pos)
}
/// microfone/câmera em uso (1 microfone, 2 câmera) para a barra de menus; a 1ª chamada começa a vigiar o registro
pub fn privacidade() -> i32 {
    start_privacy();
    // com privacidade_sem_wacos, a escuta do nome pelo próprio WacOS fica de fora (priv_efetivo)
    priv_efetivo(s().priv_reg)
}
/// modo foto: a Ilha no topo da tela com dados de exemplo (nunca lê a mídia, a área de transferência nem o registro).
/// `estilo` notch|ilha|aviso; `modo` parada|musica|aberta|timer|volume|aviso|ola|sistema
pub fn foto(tela_w: f32, estilo: &str, modo: &str) {
    // "painel~grafite": o tema do painel só na foto (as páginas painel-x tratam isso no px_foto)
    let modo = match modo.split_once('~') {
        Some((m, v)) if !m.starts_with("painel-") || m == "painel-musica" => {
            *VISUAL_FOTO.get() = VISUAIS.iter().position(|x| x.0 == v).map(|i| i as u8);
            m
        }
        _ => modo,
    };
    let st = s();
    let k = ui::foto_scale();
    st.foto = Some((((tela_w - wmax()) / 2.0) * k, 0.0));
    st.theme = theme_now();
    make_fonts();
    st.on = true;
    // "notch+vidro": a foto com o fundo de vidro (ilha_vidro=1)
    let (estilo, com_vidro) = match estilo.split_once('+') {
        Some((e, "vidro")) => (e, true),
        _ => (estilo, false),
    };
    VIDRO_FOTO.store(com_vidro, Ordering::Relaxed);
    st.style = match estilo {
        "ilha" => Style::Ilha,
        "aviso" | "notificacao" => Style::Aviso,
        _ => Style::Notch,
    };
    st.bar_pt = menubar::bar_pt();
    if notch() {
        ia().grande = true;
        ia().panel_z = PANEL_Z_MEDIO;
        st.hub_style = false;
    }
    if crate::foto::exemplo() {
        st.has_battery = true;
        st.bat_pct = 82;
    }
    let musica = || Media { has: true, playing: true, can_seek: true, can_shuffle: true, can_repeat: true, title: tr("Música de exemplo"), artist: tr("Artista"), tint: col(1.0, 0.55, 0.45, 1.0), pos: 74.0, len: 213.0, at: anim::now(), ..Default::default() };
    match modo {
        "musica" => st.m = musica(),
        "hub-agenda" => {
            st.open_on = true;
            st.tab = TAB_HOME;
            st.hub_style = true;
            BORING_AGENDA_UPCOMING.store(true, Ordering::Relaxed);
            BORING_DAY.store(0, Ordering::Relaxed);
        }
        "boring-music" | "boring-music-lyrics" => {
            st.m = musica();
            st.open_on = true;
            st.tab = TAB_HOME;
            st.hub_music = true;
            st.letra_on = modo == "boring-music-lyrics";
        }
        "boring-shelf" => {
            st.open_on = true;
            st.tab = TAB_SHELF;
        }
        "boring-flow" | "boring-recording" => {
            st.flow.available = true;
            st.flow.running = true;
            st.flow.total_dictations = 2;
            st.flow.recent = vec![
                flow::DictationItem { id: 1, text: "Example dictation with a longer sentence to verify wrapping in the notch.".into(), app_name: "Example editor".into(), duration_secs: 15, word_count: 12 },
                flow::DictationItem { id: 2, text: "Second example dictation.".into(), app_name: "Example editor".into(), duration_secs: 4, word_count: 3 },
            ];
            if modo == "boring-recording" {
                st.flow.recording = true;
                st.flow.live = flow::LiveBubble { state: flow::LiveState::Recording, elapsed: "00:12".into(), preview: "This example transcript grows as words arrive. The native Flow visualizer remains unchanged.".into(), level_milli: 580, timestamp_ms: 0 };
            } else {
                st.open_on = true;
                st.tab = TAB_FLOW;
            }
        }
        "hub-capture" | "hub-timer" | "hub-timer-running" => {
            st.open_on = true;
            st.hub_style = true;
            st.tab = if modo == "hub-capture" { TAB_CAPTURE } else { TAB_TIMER };
            if modo == "hub-timer-running" {
                st.t_run = true;
                st.t_total = 600000.0;
                st.t_end = anim::now() + 420000.0;
                st.t_paused = false;
            }
        }
        "boring-t3" | "hub-t3" => {
            st.open_on = true;
            st.tab = TAB_T3;
            if modo == "hub-t3" {
                st.hub_style = true;
            }
            st.t3.server_alive = true;
            st.t3.active_runs = 1;
            st.t3.threads = vec![t3code::ActiveThread {
                thread_id: "example".into(), title: "Review notch layout".into(), project_name: "Example project".into(),
                provider: "openai".into(), model: "GPT".into(), run_status: "running".into(), started_hhmm: "12:00".into(),
                elapsed: "2m".into(), branch: "example-branch".into(), activity: "Reviewing".into(),
                last_action: "Read example file".into(), activity_feed: vec![t3code::ActivityEntry { kind: "fileChange".into(), verb: "Review".into(), detail: "example.rs".into(), running: true }],
                plan_done: 1, plan_total: 2, current_step: "Validate layout".into(),
                plan_steps: vec![t3code::PlanStep { status: "completed".into(), text: "Inspect layout".into() }, t3code::PlanStep { status: "in_progress".into(), text: "Validate layout".into() }],
                subagent_count: 0, pending_requests: 0, pending_kind: String::new(), is_delegated: false, is_recent: false,
            }];
            if modo == "hub-t3" {
                st.t3.threads.push(t3code::ActiveThread {
                    thread_id: "example-tests".into(), title: "Improve the expanded T3 Code thread activity and task plan view".into(), project_name: "WacOS Shell".into(),
                    provider: "openai".into(), model: "GPT-5".into(), run_status: "running".into(), started_hhmm: "12:04".into(),
                    elapsed: "6m".into(), branch: "example-ui".into(), activity: "Implementing views".into(),
                    last_action: "Update notch view".into(), activity_feed: vec![
                        t3code::ActivityEntry { kind: "fileChange".into(), verb: "Updated".into(), detail: "ilha.rs · T3 views".into(), running: true },
                        t3code::ActivityEntry { kind: "command".into(), verb: "Checked".into(), detail: "cargo check -p wacos-shell".into(), running: false },
                    ],
                    plan_done: 2, plan_total: 4, current_step: "Verify the responsive thread detail and copy action".into(),
                    plan_steps: vec![
                        t3code::PlanStep { status: "completed".into(), text: "Add navigable thread views".into() },
                        t3code::PlanStep { status: "completed".into(), text: "Keep the selected thread stable".into() },
                        t3code::PlanStep { status: "in_progress".into(), text: "Verify responsive detail and copy actions".into() },
                        t3code::PlanStep { status: "pending".into(), text: "Review the final notch capture".into() },
                    ],
                    subagent_count: 0, pending_requests: 0, pending_kind: String::new(), is_delegated: false, is_recent: false,
                });
                st.t3.threads.push(t3code::ActiveThread {
                    thread_id: "example-build".into(), title: "Check the Rust shell after the calendar integration changes".into(), project_name: "WacOS".into(),
                    provider: "anthropic".into(), model: "Claude".into(), run_status: "waiting".into(), started_hhmm: "12:10".into(),
                    elapsed: "1m".into(), branch: String::new(), activity: "Waiting".into(), last_action: String::new(), activity_feed: Vec::new(),
                    plan_done: 0, plan_total: 0, current_step: String::new(), plan_steps: Vec::new(), subagent_count: 0,
                    pending_requests: 0, pending_kind: String::new(), is_delegated: false, is_recent: false,
                });
                st.t3.active_runs = 2;
                st.t3_sel = 1;
                st.t3_selected_id = "example-tests".into();
            }
        }
        "boring-clip" => {
            st.open_on = true;
            st.tab = TAB_CLIP;
            st.clips = VecDeque::from(["Example clipboard entry".into(), "Another example clipboard entry".into()]);
        }
        "boring-bubbles" => {
            // no meio da troca: a do Início se soltando e a do Timer sendo puxada
            st.m = musica();
            st.open_on = true;
            *BOLHAS_FOTO.get() = Some((TAB_HOME, TAB_CAPTURE, 0.62));
        }
        "boring-hud-open" => {
            st.m = musica();
            st.open_on = true;
            st.vol = 0.6;
            st.hud = Hud::Vol;
            st.hud_on = true;
        }
        "aberta" => {
            st.m = musica();
            st.open_on = true;
        }
        "timer" => {
            st.t_run = true;
            st.t_paused = true;
            st.t_total = 5.0 * 60000.0;
            st.t_left = 3.0 * 60000.0 + 12000.0;
            st.open_on = true;
            st.tab = TAB_TIMER;
        }
        "sistema" => {
            st.open_on = true;
            st.tab = TAB_STATS;
            for i in 0..40 {
                let x = i as f32 / 6.0;
                st.st.cpu.push_back(0.25 + 0.15 * x.sin());
                st.st.mem.push_back(0.55 + 0.02 * (x * 0.5).cos());
                st.st.net.push_back(120e3 * (1.0 + (x * 1.7).sin()));
            }
            (st.st.cpu_now, st.st.mem_now, st.st.down, st.st.up) = (0.31, 0.56, 180e3, 24e3);
        }
        "peripheral" => {
            st.peripheral = ("AirPods Pro".into(), "tabler.device-airpods".into(), 15, "L 15%   R 19%   Case 55%".into());
            st.hud = Hud::Peripheral;
            st.hud_on = true;
        }
        "volume" => {
            st.vol = 0.6;
            st.hud = Hud::Vol;
            st.hud_on = true;
        }
        "aviso" => {
            st.peek = Peek { title: tr("Download concluído"), sub: "exemplo.zip".into(), glyph: 0xE896, color: col(0.35, 0.65, 1.0, 1.0), ..Default::default() };
            st.peek_on = true;
        }
        "ola" => {
            st.peek = Peek { title: "olá".into(), ola: true, ..Default::default() };
            st.peek_on = true;
        }
        // o Claude na Ilha: trabalhando (fechada), com música, a aba aberta e a seção do painel grande; com --exemplo,
        // números inventados; sem, os do PC (uma leitura só dos arquivos locais)
        "claude" | "claude-musica" | "claude-aberta" | "claude-painel" => {
            st.claude_on = true;
            st.cl = if crate::foto::exemplo() { crate::ilha_claude::exemplo() } else { crate::ilha_claude::ler_uma_vez() };
            st.cl.ativo = true;
            st.cl.n_ativos = st.cl.n_ativos.max(1);
            if modo == "claude-musica" {
                st.m = musica();
            }
            if modo == "claude-aberta" || modo == "claude-painel" {
                st.open_on = true;
                st.tab = TAB_CLAUDE;
            }
            if modo == "claude-painel" {
                let a = ia();
                (a.grande, a.panel_z) = (true, PANEL_Z_GRANDE);
            }
        }
        // o painel do assistente (ilha_tamanho=grande): o Início ou a Música
        m if m.starts_with("painel-") && m != "painel-musica" => px_foto(m),
        "painel" | "painel-musica" => {
            st.m = musica();
            st.open_on = true;
            let a = ia();
            (a.grande, a.panel_z, a.on, a.mascote, a.nome) = (true, PANEL_Z_GRANDE, true, true, "Jarvis".into());
            if modo == "painel" {
                st.tab = TAB_IA;
                a.sub = SUB_INICIO;
            } else {
                st.tab = TAB_HOME;
            }
        }
        _ => {}
    }
    st.foto = Some((((tela_w - wmax()) / 2.0) * k, 0.0)); // o painel grande alarga a janela
    st.bars = [0.55, 0.8, 0.4, 0.65];
    st.mode = want();
    st.prev = st.mode;
    st.mode_at = anim::now() - 5000.0;
    let z = size_of(st.mode);
    st.w = Spr { x: z.w, v: 0.0, t: z.w };
    st.h = Spr { x: z.h, v: 0.0, t: z.h };
    st.rt = Spr { x: z.rt, v: 0.0, t: z.rt };
    st.rb = Spr { x: z.rb, v: 0.0, t: z.rb };
    st.a = Spr { x: 1.0, v: 0.0, t: 1.0 };
    let g = vidro_alvo();
    st.vid = Spr { x: g, v: 0.0, t: g };
    st.shown = st.mode != Mode::Hidden;
    paint();
}

// ---- o painel: chat, memória, timer, copiados, Meu PC, Início, edição do campo e molas
include!("ilha_painel.rs");
include!("ilha_bolhas.rs");

include!("ilha_claude_ui.rs");
include!("ilha_ia_uso_ui.rs");
