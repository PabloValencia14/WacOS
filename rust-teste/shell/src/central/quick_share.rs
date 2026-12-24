pub(super) fn label(en: &str, es: &str, pt: &str) -> String {
    match comum::idioma::code() {
        "es" => es,
        _ if comum::idioma::pt() => pt,
        _ => en,
    }.into()
}

fn pick_file(tx:mpsc::Sender<Option<String>>) {
    use comum::windows::Win32::System::Com::*;
    use comum::windows::Win32::UI::Shell::*;
    use comum::windows::core::HSTRING;
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() { return; }
        let pick = || -> comum::windows::core::Result<String> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let title = label("Send with Quick Share", "Enviar con Quick Share", "Enviar com Quick Share");
            dialog.SetTitle(&HSTRING::from(title))?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
            dialog.Show(None)?;
            let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let value = path.to_string();
            CoTaskMemFree(Some(path.0.cast()));
            Ok(value?)
        };
        let file = pick();
        CoUninitialize();
        let _=tx.send(file.ok());
    });
}
use serde_json::{json, Value};
use std::{collections::BTreeMap,io::{BufRead,BufReader,Write},sync::mpsc,process::{Command,Stdio},os::windows::process::CommandExt};

#[derive(Default)]
pub(super) struct Panel {
    tx:Option<mpsc::Sender<Value>>,rx:Option<mpsc::Receiver<Value>>,
    picker:Option<mpsc::Receiver<Option<String>>>,
    pub devices:BTreeMap<String,(String,u8)>,
    pub clip:Option<String>,pub visible:bool, pub file:String,pub target:String,pub active:String,
    pub status:String,pub pending:bool,
    pub owner:comum::windows::Win32::Foundation::HWND,pub received:Option<String>,accepted:Option<String>,
}
impl Panel {
    pub fn picking(&self)->bool { self.picker.is_some() }
    pub fn start(&mut self){
        if self.tx.is_some(){return}
        self.status.clear();
        let (tx,cmd)=mpsc::channel::<Value>();
        let (out,rx)=mpsc::sync_channel(128);
        self.tx=Some(tx); self.rx=Some(rx);
        std::thread::spawn(move || {
            let run=|| -> std::io::Result<()> {
                let mut child=Command::new(std::env::current_exe()?.with_file_name("WacOSQuickShare.exe"))
                    .arg(folder()).creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
                let mut input=child.stdin.take().unwrap();
                std::thread::spawn(move || for v in cmd {if writeln!(input,"{v}").is_err(){break}});
                for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok){
                    if let Ok(v)=serde_json::from_str(&line){if out.send(v).is_err(){break}}
                }
                child.wait()?; Ok(())
            };
            let _=run();let _=out.send(json!({"event":"closed"}));
        });
    }
    fn send(&self,v:Value){if let Some(tx)=&self.tx {let _=tx.send(v);}}
    pub fn stop(&mut self){
        if self.active.is_empty() || self.pending {self.send(json!({"cmd":"quit"}));*self=Self::default();}
        else {self.send(json!({"cmd":"visible","on":false}));}
    }
    pub fn toggle(&mut self){ self.start();self.send(json!({"cmd":"visible","on":!self.visible})); }
    pub fn rows(&self)->usize{
        if !self.active.is_empty(){return 2+self.pending as usize}
        3+self.received.is_some() as usize+self.devices.len().clamp(1,6)+((self.clip.is_some()||!self.file.is_empty())&&!self.target.is_empty()) as usize
    }
    pub fn click(&mut self,i:i32){
        if !self.active.is_empty(){
            match i {
                -5 if self.pending=>{self.accepted=Some(self.active.clone());self.send(json!({"cmd":"accept","id":self.active}));self.pending=false;}
                -6=>{self.send(json!({"cmd":"cancel","id":self.active}));self.pending=false;}
                _=>{}
            }
            return
        }
        match i {
            -2=>self.toggle(),
            -8=>{
                if let Some(text)=&self.received {
                    if comum::util::clipboard_set_text(self.owner,text) {
                        self.received=None;
                        self.status=label("Copied","Copiado","Copiado");
                    } else {
                        self.status=label("Clipboard busy","Portapapeles ocupado","Área de transferência ocupada");
                    }
                }
            }
            -7 if !self.picking()=>{
                self.clip=comum::clipboard_get_text(comum::windows::Win32::Foundation::HWND::default())
                    .filter(|s| !s.trim().is_empty() && s.len() <= 65536);
                self.file.clear();
                self.target.clear();
                self.status=if self.clip.is_none(){label("Copy text first (max 64 KiB)","Copia texto primero (máx. 64 KiB)","Copie texto primeiro (máx. 64 KiB)")}else{String::new()};
            }
            -4 if (self.clip.is_some() || !self.file.is_empty()) && self.devices.contains_key(&self.target)=>{
                self.active=self.target.clone();self.status=label("Connecting…","Conectando…","Conectando…");
                if let Some(text)=self.clip.take(){
                    self.send(json!({"cmd":"send","id":self.active,"text":text}));
                }else{self.send(json!({"cmd":"send","id":self.active,"paths":[self.file]}));}
            }
            -3 if !self.picking()=>{let(tx,rx)=mpsc::channel();self.picker=Some(rx);pick_file(tx);}
            n if n>=0=>{if let Some(id)=self.devices.keys().nth(n as usize){self.target=id.clone();if self.file.is_empty() && self.clip.is_none(){self.click(-3)}}}
            _=>{}
        }
    }
    pub fn poll(&mut self){
        if let Some(rx)=&self.picker {match rx.try_recv(){
            Ok(Some(f))=>{self.clip=None;self.file=f;self.picker=None;self.status.clear();}
            Err(mpsc::TryRecvError::Empty)=>{}
            _=>self.picker=None
        }}
        while let Some(v)=self.rx.as_ref().and_then(|r|r.try_recv().ok()){
            let val=|k:&str|v[k].as_str().unwrap_or("");
            let id=val("id").to_string();
            match val("event"){
                "visibility"=>self.visible=v["on"]==true,
                "peer"=>{let name=clean(val("name"));if self.target==id && self.devices.get(&id).is_some_and(|x|x.0!=name){self.target.clear()}
                    self.devices.insert(id,(name,if val("kind")=="Phone"{1}else{0}));}
                "removed"=>{self.devices.remove(&id);if self.target==id{self.target.clear()}}
                "closed"|"error"=>{if val("event")=="closed"{*self=Self::default();}
                    self.accepted=None;self.active.clear();self.pending=false;self.status=label("Quick Share unavailable","Quick Share no disponible","Quick Share indisponível");}
                "state"=>{
                    let state=val("state");
                    self.pending=state=="WaitingForUserConsent" && v["in"]==true;
                    if matches!(state,"Finished"|"Disconnected"|"Rejected"|"Cancelled"){
                        if self.accepted.take().as_deref()==Some(id.as_str()) && state=="Finished" && v["in"]==true {
                            if let Some(text)=v["received"].as_str().filter(|s| !s.is_empty() && s.len()<=65536) {
                                self.received=Some(text.to_owned());
                            } else if let Some(count) = v["count"].as_u64().filter(|n| *n > 0) {
                                let title = if count == 1 {
                                    label("File received", "Archivo recibido", "Arquivo recebido")
                                } else {
                                    format!("{count} {}", label("files received", "archivos recibidos", "arquivos recebidos"))
                                };
                                let file = std::path::Path::new(val("file")).file_name()
                                    .and_then(|name| name.to_str()).map(clean).unwrap_or_default();
                                let body = [file, clean(val("peer"))].into_iter()
                                    .filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                                crate::notificacoes::quick_share_received(&folder(), title, body);
                            }
                        }
                        self.active.clear();
                        self.status=if state=="Finished"{self.file.clear();label("Completed","Completado","Concluído")}else{label("Transfer stopped","Transferencia interrumpida","Transferência interrompida")};
                    }else{
                        self.active=id;
                        let size=v["size"].as_u64().unwrap_or(0);
                        let percent=v["done"].as_u64().unwrap_or(0).saturating_mul(100)/size.max(1);
                        let name=if self.pending && v["count"].is_null(){
                            format!("{} · {}",clean(val("peer")),label("Data","Datos","Dados"))
                        }else if self.pending{format!("{} · {} ({})",clean(val("peer")),clean(val("file")),v["count"])}else{format!("{percent}%")};
                        self.status=format!("{}  {}",val("code"),name);
                    }
                }
                _=>{}
            }
        }
    }
}
fn clean(s:&str)->String{s.chars().filter(|c|!c.is_control()&&!matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(36).collect()}
pub(super) fn folder()->std::path::PathBuf{std::path::PathBuf::from(crate::menubar::known_folder(&comum::windows::Win32::UI::Shell::FOLDERID_Downloads)).join("WacOS")}
pub(super) fn open_folder(){let p=folder();if std::fs::create_dir_all(&p).is_ok(){let _=Command::new("explorer.exe").arg(p).spawn();}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choosing_a_file_and_device_requires_confirmation() {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let mut panel = Panel { tx: Some(tx), rx: Some(rx), file: "report.pdf".into(), ..Default::default() };
        events.send(json!({"event":"peer","id":"a","name":"Phone"})).unwrap();
        panel.poll();
        panel.click(0);
        assert!(commands.try_recv().is_err());
        events.send(json!({"event":"removed","id":"a"})).unwrap();
        panel.poll();
        panel.click(-4);
        assert!(commands.try_recv().is_err());
        events.send(json!({"event":"peer","id":"b","name":"Tablet"})).unwrap();
        panel.poll();
        panel.click(0);
        panel.click(-4);
        assert_eq!(commands.try_recv().unwrap(),json!({"cmd":"send","id":"b","paths":["report.pdf"]}));
        panel.stop();
        assert_eq!(commands.try_recv().unwrap(),json!({"cmd":"visible","on":false}));
    }
    #[test]
    fn clipboard_requires_a_selected_peer_and_confirmation() {
        let (tx, commands) = mpsc::channel();
        let mut panel = Panel { tx: Some(tx), clip: Some("example".into()), ..Default::default() };
        panel.devices.insert("a".into(), ("Phone".into(),1));
        panel.click(-4);
        panel.click(0);
        assert!(commands.try_recv().is_err());
        panel.click(-4);
        assert_eq!(commands.try_recv().unwrap(),json!({"cmd":"send","id":"a","text":"example"}));
        assert!(panel.clip.is_none());
    }
    #[test]
    fn incoming_text_requires_matching_consent() {
        let (events, rx) = mpsc::channel();
        let mut panel = Panel { rx: Some(rx), ..Default::default() };
        for consent in [false,true] {
            events.send(json!({"event":"state","id":"a","in":true,"state":"WaitingForUserConsent"})).unwrap();
            panel.poll();
            if consent { panel.click(-5); }
            events.send(json!({"event":"state","id":"a","in":true,"state":"Finished","received":"sample"})).unwrap();
            panel.poll();
            assert_eq!(panel.received.as_deref(), consent.then_some("sample"));
        }
    }
    #[test]
    fn incoming_offer_requires_explicit_consent() {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let mut panel = Panel { tx: Some(tx), rx: Some(rx), ..Default::default() };
        events.send(json!({"event":"state","id":"offer","in":true,"state":"WaitingForUserConsent","code":"1234","file":"a.txt","count":1})).unwrap();
        panel.poll();
        assert!(panel.pending && panel.status.contains("1234"));
        assert!(commands.try_recv().is_err());
        panel.click(-5);
        assert_eq!(commands.try_recv().unwrap(),json!({"cmd":"accept","id":"offer"}));
        panel.click(-5);
        assert!(commands.try_recv().is_err());
    }
}
