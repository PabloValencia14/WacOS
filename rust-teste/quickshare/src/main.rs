// SPDX-License-Identifier: GPL-3.0-only
// Standalone Quick Share adapter. Only the launching process owns the pipes.
use rqs_lib::{channel::{self, ChannelAction, ChannelDirection, ChannelMessage, TransferType}, RQS, State, Visibility, SendInfo, OutboundPayload};
use serde_json::{Value, json};
use tokio::{sync::broadcast, io::{AsyncBufReadExt, BufReader}, time::{Duration, Instant}};
use std::{collections::BTreeMap, path::PathBuf};

fn emit(obj: Value) { println!("{obj}"); }

fn status(msg: &ChannelMessage) {
    let m = msg.meta.as_ref();
    let received = m.filter(|meta| msg.rtype == Some(TransferType::Inbound)
        && msg.state == Some(State::Finished)
        && matches!(meta.text_type, Some(rqs_lib::TextPayloadType::Text | rqs_lib::TextPayloadType::Url)))
        .and_then(|meta| meta.text_payload.as_deref())
        .filter(|text| !text.is_empty() && text.len() <= 65536 && !text.contains('\0'));
    emit(json!({"received":received,"event":"state","id":msg.id,"state":msg.state,"in":msg.rtype==Some(TransferType::Inbound),
        "code":m.and_then(|m| m.pin_code.as_ref()),
        "peer":m.and_then(|m| m.source.as_ref()).map(|s| &s.name),
        "file":m.and_then(|m| m.files.as_ref()).and_then(|f| f.first()),
        "count":m.and_then(|m| m.files.as_ref()).map(Vec::len),
        "size":m.map(|m|m.total_bytes),"done":m.map(|m|m.ack_bytes)}));
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let destination = PathBuf::from(args.next().ok_or("missing folder")?);
    if !destination.is_absolute() { return Err("invalid folder".into()); }
    let test_port = if cfg!(debug_assertions) { args.next().and_then(|s| s.to_str()?.parse::<u16>().ok()) } else {None};
    let mut engine = RQS::new(Visibility::Invisible, test_port.map(u32::from), Some(destination.clone()));
    engine.set_device_name(Some(format!("{} · WacOS",std::env::var("COMPUTERNAME").unwrap_or_else(|_|"PC".into()))));
    let mut events = engine.message_sender.subscribe();
    let mut progress = channel::subscribe_progress();
    let (send, _) = engine.run().await?;
    let (tx, mut discovery) = broadcast::channel(64);
    engine.discovery(tx)?;
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let mut peers = BTreeMap::new();
    let mut active = String::new();
    let mut pending = false;
    let mut visible = false;
    let mut deadline = Instant::now();
    let mut timer = tokio::time::interval(Duration::from_millis(250));
    let mut dirty = false;
    let sender = engine.message_sender.clone(); let respond = |id: &str, action| {
        let _ = sender.send(ChannelMessage { id:id.to_string(), action:Some(action), ..Default::default() });
    };
    emit(json!({"event":"ready"}));
    loop {
        tokio::select! {
            line = input.next_line() => {
                let Some(line) = line? else {break};
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let id = v["id"].as_str().unwrap_or("");
                match v["cmd"].as_str().unwrap_or("") {
                    "quit" => break,
                    "visible" => {
                        visible = v["on"] == true;
                        deadline = Instant::now()+Duration::from_secs(300);
                        engine.change_visibility(if visible {Visibility::Visible} else {Visibility::Invisible});
                        emit(json!({"event":"visibility","on":visible}));
                    }
                    "send" if active.is_empty() => {
                        let paths: Vec<String> = serde_json::from_value(v["paths"].clone()).unwrap_or_default();
                        let text = v["text"].as_str().filter(|s| !s.trim().is_empty() && s.len() <= 65536 && paths.is_empty());
                        let mut peer = peers.get(id).cloned();
                        if test_port.is_some() && id.parse::<std::net::SocketAddr>().is_ok_and(|a| a.ip().is_loopback()) { peer = Some("Loopback".to_string()); }
                        if let Some(name) = peer.filter(|_| text.is_some() || (!paths.is_empty() && paths.iter().all(|f| PathBuf::from(f).is_file()))) {
                            active = id.to_owned();
                            send.send(SendInfo {id:active.clone(),name,addr:active.clone(),ob:match text { Some(t) => OutboundPayload::Text(t.to_owned()), None => OutboundPayload::Files(paths) }}).await?;
                        } else { emit(json!({"event":"error"})); }
                    }
                    "accept" if pending && id == active => {
                        if std::fs::create_dir_all(&destination).is_ok() { respond(id,ChannelAction::AcceptTransfer); }
                        else { respond(id,ChannelAction::RejectTransfer); }
                        pending=false;
                    }
                    "cancel" if !active.is_empty() && id == active => {
                        respond(id, if pending {ChannelAction::RejectTransfer} else {ChannelAction::CancelTransfer});
                        pending=false;
                    }
                    _ => {}
                }
            }
            Ok(ep) = discovery.recv() => {
                if ep.present == Some(true) {
                    if let Some(name) = ep.name.filter(|n| !n.trim().is_empty()) {
                        if peers.len()<64 && ep.id.parse::<std::net::SocketAddr>().is_ok_and(|a| !a.ip().is_loopback() && !a.ip().is_multicast() && !a.ip().is_unspecified()) {
                            peers.insert(ep.id.clone(), name.clone());
                            emit(json!({"event":"peer","id":ep.id,"name":name,"kind":ep.rtype}));
                        }
                    }
                } else { peers.remove(&ep.id); emit(json!({"event":"removed","id":ep.id})); }
            }
            Ok(msg) = events.recv() => {
                if msg.direction != ChannelDirection::LibToFront { continue; }
                if msg.rtype == Some(TransferType::Inbound) && matches!(msg.state,Some(State::WaitingForUserConsent)) {
                    if (!visible && test_port.is_none()) || (!active.is_empty() && active != msg.id)
                        || !msg.meta.as_ref().is_some_and(|m| m.files.as_ref().is_some_and(|f| !f.is_empty()) || m.text_description.is_some()) {
                        respond(&msg.id,ChannelAction::RejectTransfer);
                        continue;
                    }
                    active=msg.id.clone();
                    pending=true;
                }
                if active.is_empty() || active != msg.id {continue}
                status(&msg);
                if matches!(msg.state,Some(State::Finished|State::Rejected|State::Cancelled|State::Disconnected)) {
                    active.clear(); pending=false; dirty=false;
                }
            }
            Ok(()) = progress.changed() => { dirty=true; }
            _ = timer.tick() => {
                if visible && Instant::now() >= deadline {
                    visible=false; engine.change_visibility(Visibility::Invisible);
                    emit(json!({"event":"visibility","on":false}));
                }
                if dirty && !active.is_empty() {
                    if let Some(m) = progress.borrow().get(&active) { status(m); }
                    dirty=false;
                }
            }
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(2),engine.stop()).await;
    std::process::exit(0)
}

