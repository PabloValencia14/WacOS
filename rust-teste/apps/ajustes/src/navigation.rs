//! Shared order, search terms and direct destinations for every Settings theme.
pub const GROUPS: &[(&str, &str, &str, &[&str])] = &[
    ("System", "Sistema", "Sistema", &["geral", "energia", "notificacoes", "foco", "acessibilidade"]),
    ("Desktop & appearance", "Escritorio y aspecto", "Mesa e aparência", &["aparencia", "dock", "ilha", "central", "captura", "fundo", "protetor"]),
    ("Network & connections", "Red y conexiones", "Rede e conexões", &["wifi", "bluetooth", "rede"]),
    ("Devices", "Dispositivos", "Dispositivos", &["telas", "som", "teclado", "mouse", "trackpad", "impressoras"]),
    ("Accounts & security", "Cuentas y seguridad", "Contas e segurança", &["bloqueio", "senha", "privacidade", "usuarios", "contas", "nuvem"]),
    ("Apps & services", "Apps y servicios", "Apps e serviços", &["spotlight", "inteligencia", "tempo", "jogos"]),
    ("Advanced", "Avanzado", "Avançado", &["experimental"]),
];

pub fn local<'a>(en: &'a str, es: &'a str, pt: &'a str) -> &'a str {
    if comum::idioma::code() == "es" { es } else if comum::idioma::pt() { pt } else { en }
}

pub fn heading(group: i32) -> &'static str {
    if group == -1 { return local("Pinned", "Fijados", "Fixados"); }
    GROUPS.get(group as usize).map(|&(en, es, pt, _)| local(en, es, pt)).unwrap_or("")
}

pub fn position(id: &str) -> (usize, usize) {
    GROUPS.iter().enumerate().find_map(|(g, &(_, _, _, ids))|
        ids.iter().position(|&x| x == id).map(|i| (g, i))).unwrap_or((9, 0))
}

pub fn aliases(id: &str) -> &'static str {
    match id {
        "geral" => "general system sistema actualizaciones update espacio disco inicio sesion idioma language aplicaciones apps predeterminadas finder fecha hora region",
        "energia" => "app nap ahorro bateria suspension reposo exclusions exclusiones segundo plano rendimiento power sleep battery",
        "aparencia" => "appearance aspecto apariencia modo claro oscuro tema colores transparencia cristal vidrio glass animaciones iconos",
        "dock" => "escritorio desktop dock barra tareas ventanas minimizar zoom magnification esquinas activas widgets",
        "ilha" => "notch isla dinamica dynamic island simpmusic musica letras lyrics calendario tareas google calendar tasks t3 code flow temporizador captura avisos dispositivos gestos bateria",
        "captura" => "capturas pantalla grabacion region microfono audio guardar recortes screenshots recording snipping tool",
        "central" => "centro control menu bar barra superior reloj bandeja iconos cpu gpu ram clima temperatura",
        "fundo" => "fondo pantalla wallpaper escritorio imagen",
        "protetor" => "salvapantallas protector pantalla screensaver",
        "bluetooth" => "auriculares inalambricos dispositivos emparejar bluetooth headphones",
        "wifi" => "wi fi wifi wireless redes conocidas contraseña internet",
        "rede" => "red redes internet ethernet vpn dns proxy firewall network",
        "telas" => "monitor pantallas resolucion escala brillo frecuencia refresco hz display displays hdr luz nocturna",
        "som" => "audio sonido volumen microfono altavoces entrada salida mezclador sound mixer",
        "teclado" => "keyboard atajos teclado escritura idioma distribucion",
        "mouse" => "raton mouse puntero cursor velocidad desplazamiento",
        "trackpad" => "panel tactil gestos trackpad touchpad",
        "impressoras" => "impresoras escaner scanner printer",
        "bloqueio" => "lock screen bloqueo pantalla authux macos fondo win l login",
        "senha" => "password contrasena pin huella inicio sesion windows hello",
        "privacidade" => "privacy seguridad privacidad permisos ubicacion camara microfono",
        "usuarios" | "conta" => "usuario perfil cuenta account users",
        "contas" => "cuentas internet correo mail",
        "nuvem" => "nube cloud onedrive icloud copia seguridad",
        "notificacoes" => "notificaciones avisos sonidos alertas banners notifications",
        "foco" => "concentracion focus no molestar silencio",
        "acessibilidade" => "accesibilidad accessibility contraste movimiento narrador zoom",
        "spotlight" => "busqueda buscar search indice spotlight",
        "inteligencia" => "inteligencia artificial ia ai asistente voz siri copilot",
        "tempo" => "tiempo uso limites familia screen time",
        "jogos" => "juegos game center xbox",
        "experimental" => "avanzado experimental pruebas beta",
        _ => "",
    }
}

// Use existing routes so opening a result never executes a toggle or an action row.
pub const LINKS: &[(&str, &str, &str, &str)] = &[
    ("geral","airdrop","Sharing between devices","quick share quickshare airdrop nearby compartir proximidad continuidad"),
    ("geral","compartilhamento","Compartilhamento","escritorio remoto nombre equipo red compartir"),
    ("geral","senhas","Preenchimento Automático e Senhas","autorrelleno contrasenas autofill"),
    ("geral","sobre","Sobre","about acerca version equipo informacion"),
    ("geral","windowsupdate","Windows Update","actualizaciones windows update"),
    ("geral","instalados","Aplicativos Instalados","aplicaciones instaladas desinstalar programas installed apps uninstall"),
    ("geral","ms-settings:storage","Armazenamento","almacenamiento storage disco espacio libre"),
    ("geral","datahora","Data e Hora","fecha hora zona horaria date time"),
    ("geral","idiomaregiao","Idioma e Região","region formato regional language region"),
    ("geral","ms-settings:startupapps","Itens de Início","arranque programas inicio startup login items"),
    ("rede","proxies","Proxies","proxy servidor"),
    ("wifi","redesconhecidas","Redes Conhecidas","redes conocidas guardadas known networks"),
    ("telas","graficos","Gráficos","graficos gpu graphics"),
    ("privacidade","camera","Câmera","permisos camara camera"),
    ("privacidade","microfone","Microfone","permisos microfono microphone"),
    ("privacidade","localizacao","Localização","ubicacion location gps"),
];

pub fn normalize(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á'|'à'|'ã'|'â'|'ä' => 'a', 'é'|'è'|'ê'|'ë' => 'e',
            'í'|'ì'|'î'|'ï' => 'i', 'ó'|'ò'|'ô'|'õ'|'ö' => 'o',
            'ú'|'ù'|'û'|'ü' => 'u', 'ñ' => 'n', 'ç' => 'c',
            '\u{300}'..='\u{36f}' => continue,
            _ => c,
        };
        if c.is_alphanumeric() { result.push(c); }
        else if !result.is_empty() && !result.ends_with(' ') { result.push(' '); }
    }
    result.truncate(result.trim_end().len());
    result
}

pub fn matches(haystack: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| haystack.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_is_unique_and_searchable() {
        let mut ids = std::collections::HashSet::new();
        for (_, _, _, list) in GROUPS {
            for id in *list { assert!(ids.insert(id)); assert!(!aliases(id).is_empty()); }
        }
        assert_eq!(ids.len(), 32);
        for &(id, link, _, _) in LINKS {
            assert_eq!(crate::w_mapa::lado(link), Some(id), "{link}");
        }
    }
    #[test]
    fn accent_case_spacing_and_order() {
        assert_eq!(normalize("  Wi‑Fi  "), "wi fi");
        assert!(matches(&normalize("Frecuencia de actualización"), "actualizacion frecuencia"));
        assert!(matches(&normalize("Configuracio\u{301}n del RATÓN"), "raton configuracion"));
        assert!(!matches("fondo de pantalla", "fondo musica"));
    }
}


pub fn title(id: &str, fallback: &str) -> String {
    match id {
        "senha" => local("Sign-in & Windows Hello", "Acceso y Windows Hello", "Login e Windows Hello"),
        "nuvem" => local("OneDrive & backup", "OneDrive y copias", "OneDrive e backup"),
        "jogos" => local("Gaming", "Juegos", "Jogos"),
        "captura" => local("Capture & recording", "Capturas y grabación", "Captura e gravação"),
        "inteligencia" => local("AI & voice assistant", "IA y asistente de voz", "IA e assistente de voz"),
        "central" => local("Menu & Control Center", "Barra y centro de control", "Barra e Central de Controle"),
        "mouse" => local("Mouse", "Ratón", "Mouse"),
        "ilha" => local("Dynamic Island", "Isla dinámica", "Ilha Dinâmica"),
        "airdrop" => local("Sharing between devices", "Compartir entre dispositivos", "Compartilhar entre dispositivos"),
        _ => return comum::idioma::tr(fallback),
    }.into()
}
