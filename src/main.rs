#![windows_subsystem = "windows"]
mod scan;
use scan::*;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering::Relaxed, mpsc, Arc, Mutex},
    thread,
};
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, ResizeDirection, Theme, WindowBuilder},
};
use wry::{WebContext, WebViewBuilder};
fn drives() -> Value {
    let list:Vec<_>=Disks::new_with_refreshed_list().iter().filter(|d|d.total_space()>0).map(|d|json!({"root":d.mount_point().to_string_lossy(),"name":d.name().to_string_lossy(),"total":d.total_space(),"free":d.available_space()})).collect();
    json!({"event":"drives","list":list})
}
fn ram(s: &mut System) -> Value {
    s.refresh_memory();
    s.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    let mut v: Vec<_> = s
        .processes()
        .values()
        .filter(|p| p.memory() > 0)
        .map(|p| (p.memory(), p.name().to_string_lossy(), p.pid().as_u32()))
        .collect();
    v.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    json!({"event":"ram","total":s.total_memory(),"used":s.used_memory(),"processes":v})
}
fn main() {
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(thread::available_parallelism().map_or(4, |v| v.get().clamp(2, 8)))
        .build_global();
    let events = EventLoopBuilder::<Value>::with_user_event().build();
    let image = ico::IconDir::read(std::io::Cursor::new(include_bytes!("../ghost.ico")))
        .unwrap()
        .entries()[0]
        .decode()
        .unwrap();
    let window = WindowBuilder::new()
        .with_title("Ghost")
        .with_decorations(false)
        .with_theme(Some(Theme::Dark))
        .with_window_icon(Icon::from_rgba(image.rgba_data().to_vec(), 128, 128).ok())
        .with_inner_size(LogicalSize::new(1180., 790.))
        .with_min_inner_size(LogicalSize::new(900., 610.))
        .build(&events)
        .unwrap();
    let (tx, rx) = mpsc::channel::<Value>();
    let state = Arc::new(Mutex::new(Arc::new(Progress::default())));
    let progress = state.clone();
    let out = events.create_proxy();
    let latest = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let current = latest.clone();
    thread::spawn(move || {
        let emit = |v| {
            let _ = out.send_event(v);
        };
        let mut index = Index::default();
        for q in rx {
            match q["cmd"].as_str().unwrap_or("") {
                "pick" => {
                    let path = rfd::FileDialog::new()
                        .set_title("Select a folder to scan")
                        .pick_folder();
                    emit(
                        json!({"event":"pick","path":path.map(|p|p.to_string_lossy().to_string())}),
                    )
                }
                "scan" | "hash" => {
                    let p = progress.lock().unwrap().clone();

                    let hashing = q["cmd"] == "hash";
                    if hashing {
                        if index.rows.is_empty() {
                            continue;
                        }
                        index.duplicate_scan(&p)
                    } else {
                        let path = PathBuf::from(q["path"].as_str().unwrap_or(""));
                        index = Index::default();
                        match Index::scan(path, &p) {
                            Ok(v) => index = v,
                            Err(e) => {
                                emit(json!({"event":"error","message":e.to_string()}));
                                continue;
                            }
                        }
                    }
                    if p.mode.load(Relaxed) == 2 {
                        if !hashing {
                            index = Index::default()
                        }
                        emit(json!({"event":"cancel"}));
                        continue;
                    }
                    let mut s = index.summary();
                    s["skipped"] = json!(p.skipped.load(Relaxed));
                    s["hashRun"] = json!(hashing);
                    emit(s)
                }
                "query"
                    if !index.rows.is_empty()
                        && q["seq"].as_u64() == Some(current.load(Relaxed)) =>
                {
                    emit(index.query(&q))
                }
                "open" | "detail" => {
                    let Some(id) = q["id"].as_u64().filter(|&i| i < index.rows.len() as u64) else {
                        continue;
                    };
                    let path = index.path(id as u32);
                    if q["cmd"] == "open" {
                        if !path.exists()
                            || std::process::Command::new(
                                PathBuf::from(std::env::var_os("WINDIR").unwrap())
                                    .join("explorer.exe"),
                            )
                            .arg("/select,")
                            .arg(dunce::simplified(&path))
                            .spawn()
                            .is_err()
                        {
                            emit(
                                json!({"event":"notice","message":"Unable to reveal this item. Check that it still exists."}),
                            )
                        }
                    } else {
                        let mut row = index.row(id as u32);
                        if let Ok(m) = std::fs::symlink_metadata(path) {
                            for (k, d) in [("created", m.created()), ("accessed", m.accessed())] {
                                if let Ok(t) = d {
                                    row[k] = json!(chrono::DateTime::<chrono::Local>::from(t)
                                        .format("%Y-%m-%d %H:%M:%S")
                                        .to_string())
                                }
                            }
                        }
                        emit(json!({"event":"detail","row":row}))
                    }
                }
                _ => {}
            }
        }
    });
    let proxy = events.create_proxy();
    let (mt, mr) = mpsc::channel::<bool>();
    thread::spawn(move || {
        let mut s = System::new();
        for refresh in mr {
            if refresh {
                let _ = proxy.send_event(drives());
            }
            let _ = proxy.send_event(ram(&mut s));
        }
    });
    let ui = events.create_proxy();
    let mut context = WebContext::new(Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
            .join("Kraden Labs/Ghost/WebView"),
    ));
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color((22, 22, 26, 255))
        .with_html(include_str!("index.html").replace(
            "/* theme */",
            concat!(include_str!("font.css"), include_str!("theme.css")),
        ))
        .with_navigation_handler({
            let initial = std::sync::atomic::AtomicBool::new(true);
            move |_| initial.swap(false, Relaxed)
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Ok(q) = serde_json::from_str::<Value>(req.body()) {
                let p = state.lock().unwrap().clone();
                match q["cmd"].as_str().unwrap_or("") {
                    "window-drag" | "window-resize" | "window-minimize" | "window-maximize"
                    | "window-close" => {
                        let _ = ui.send_event(q);
                    }
                    "refresh" | "ram" => {
                        let _ = mt.send(q["cmd"] == "refresh");
                    }
                    "pause" => p.mode.store(1, Relaxed),
                    "resume" => p.mode.store(0, Relaxed),
                    "stop" => p.mode.store(2, Relaxed),
                    "poll" => {
                        let _ = ui.send_event(p.status());
                    }
                    _ => {
                        if let Some(seq) = q["seq"].as_u64() {
                            latest.store(seq, Relaxed)
                        }
                        if q["cmd"] == "scan" || q["cmd"] == "hash" {
                            *state.lock().unwrap() = Arc::new(Progress::default());
                        }
                        let _ = tx.send(q);
                    }
                }
            }
        })
        .build(&window)
        .unwrap();
    events.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
        match e {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            Event::UserEvent(v) => match v["cmd"].as_str().unwrap_or("") {
                "window-drag" => {
                    let _ = window.drag_window();
                }
                "window-resize" => {
                    let direction = match v["direction"].as_str().unwrap_or("") {
                        "n" => Some(ResizeDirection::North),
                        "s" => Some(ResizeDirection::South),
                        "e" => Some(ResizeDirection::East),
                        "w" => Some(ResizeDirection::West),
                        "ne" => Some(ResizeDirection::NorthEast),
                        "nw" => Some(ResizeDirection::NorthWest),
                        "se" => Some(ResizeDirection::SouthEast),
                        "sw" => Some(ResizeDirection::SouthWest),
                        _ => None,
                    };
                    if let Some(direction) = direction {
                        let _ = window.drag_resize_window(direction);
                    }
                }
                "window-minimize" => window.set_minimized(true),
                "window-maximize" => window.set_maximized(!window.is_maximized()),
                "window-close" => *flow = ControlFlow::Exit,
                _ => {
                    let _ = web.evaluate_script(&format!("window.receive({v})"));
                }
            },
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let _ =
                    web.evaluate_script(&format!("window.setMaximized({})", window.is_maximized()));
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests;
