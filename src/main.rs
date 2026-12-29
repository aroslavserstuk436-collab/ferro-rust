#![windows_subsystem = "windows"]
mod archives;
mod binary;
mod bundle;
mod engine;
mod github;
mod media;
mod pictures;
mod subtitles;
mod transport;
mod update;
mod window;

mod app;
mod jobs;
mod shell;
use std::sync::mpsc;
use windows::{
    Win32::{System::Com::*, UI::WindowsAndMessaging::*},
    core::{HSTRING, w},
};

fn ui() -> Result<(), Box<dyn std::error::Error>> {
    let home = bundle::home()?;
    if update::handoff(&home) {
        return Ok(());
    }
    let hwnd = window::create()?;
    let (tx, rx) = mpsc::channel();
    let events = window::Channel::new(hwnd, tx);
    let root = home.clone();
    let ready = events.clone();
    std::thread::spawn(move || ready.send(window::Event::Installed(bundle::install(&root))));
    let (web, drag) = window::attach(hwnd, &home, events.clone())?;
    let mut app = app::App::new(hwnd, web, events, home, drag);
    unsafe {
        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, None, 0, 0).0;
            if result == 0 {
                break;
            }
            if result < 0 {
                return Err(windows::core::Error::from_win32().into());
            }
            match msg.message {
                window::WAKE if msg.hwnd == hwnd => {
                    while let Ok(event) = rx.try_recv() {
                        app.receive(event)
                    }
                }
                window::EXIT if msg.hwnd == hwnd => app.exit(),
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    Ok(())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let result = ui();
    unsafe {
        CoUninitialize();
    }
    result
}

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--worker")
    {
        engine::worker();
        return;
    }
    if let Err(error) = run() {
        let msg = format!(
            "Не вдалося запустити FERRO. Перевірте Microsoft Edge WebView2 та доступ до локальної папки.\n\n{error}"
        );
        if cfg!(feature = "qa") {
            if let Ok(dir) = bundle::home() {
                let _ = std::fs::write(dir.join("error.txt"), msg);
            }
        } else {
            unsafe {
                MessageBoxW(None, &HSTRING::from(msg), w!("FERRO"), MB_OK);
            }
        }
    }
}
