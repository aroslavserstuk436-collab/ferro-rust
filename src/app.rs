use crate::{
    engine::{self, CATALOG},
    jobs, shell,
    window::{self, Channel, Event},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::{HSTRING, w},
};

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn font_type(path: &Path) -> Option<&'static str> {
    let mut header = [0; 8];
    fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    Some(if &header[4..] == b"OTTO" {
        "otf"
    } else {
        "ttf"
    })
}

pub struct App {
    hwnd: HWND,
    web: ICoreWebView2,
    events: Channel,
    home: PathBuf,
    native_drag: bool,
    config: Value,
    folder: String,
    created: HashMap<String, String>,
    files: HashMap<String, PathBuf>,
    next_id: usize,
    ready: bool,
    runtime: Option<std::io::Result<PathBuf>>,
    pending: Option<Value>,
    running: Option<jobs::Running>,
    closing: bool,
    updater: crate::update::Updater,
}

impl App {
    pub fn new(
        hwnd: HWND,
        web: ICoreWebView2,
        events: Channel,
        home: PathBuf,
        native_drag: bool,
    ) -> Self {
        let mut config: Value = fs::read(home.join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_slice::<Value>(&s).ok())
            .filter(Value::is_object)
            .unwrap_or(json!({}));
        let created = serde_json::from_value(config["_outputs"].take()).unwrap_or_default();
        let folder = field(&config, "folder").to_owned();
        if !config["historyRows"].is_array() {
            config["historyRows"] = json!([])
        }
        Self {
            hwnd,
            web,
            events,
            home,
            native_drag,
            config,
            folder,
            created,
            files: HashMap::new(),
            next_id: 0,
            ready: false,
            runtime: None,
            pending: None,
            running: None,
            closing: false,
            updater: Default::default(),
        }
    }
    fn automatic(&self) -> bool {
        self.config["autoUpdates"] != false
    }
    fn uk(&self) -> bool {
        self.config["lang"] == "uk"
    }
    fn t<'a>(&self, en: &'a str, uk: &'a str) -> &'a str {
        if self.uk() { uk } else { en }
    }
    fn send(&self, msg: Value) {
        window::send(&self.web, &msg)
    }
    fn warn(&self, msg: &str) {
        self.send(json!({"type":"warn","text":msg}))
    }
    fn save(&mut self, mut config: Value) -> std::io::Result<()> {
        if !config.is_object() {
            return Ok(());
        }
        config["folder"] = json!(self.folder);
        let mut trusted = HashMap::new();
        if let Some(rows) = config["historyRows"].as_array_mut() {
            rows.truncate(100);
            for row in rows {
                let path = field(row, "path");
                if let Some(stamp) = self.created.get(path) {
                    trusted.insert(path.to_string(), stamp.clone());
                }
            }
        }
        let previously_auto = self.automatic();
        self.config = config.clone();
        if previously_auto != self.automatic() {
            if self.automatic() {
                self.updater.start(&self.home, self.events.clone(), false);
            } else if self.updater.disable() {
                self.send(json!({"type":"update","state":"disabled","manual":false}));
            }
        }
        config["_outputs"] = json!(trusted);
        let temp = self
            .home
            .join(format!("settings-{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec(&config)?)?;
        fs::rename(temp, self.home.join("settings.json"))
    }
    fn add(&mut self, paths: Vec<PathBuf>, from: &str, to: &str) {
        let mut rows = vec![];
        let total = paths.len();
        for path in paths {
            let Ok(path) = std::path::absolute(path) else {
                continue;
            };
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let ext = engine::extension(&path);
            let outline = if matches!(ext.as_str(), "woff" | "woff2") {
                font_type(&path).unwrap_or_default()
            } else {
                ""
            };
            self.next_id += 1;
            let id = self.next_id.to_string();
            let target = if from == ext && engine::allowed(&ext, to) {
                to
            } else {
                ""
            };
            rows.push(json!({"id":id,"path":path.to_string_lossy(),"name":path.file_name().unwrap_or_default().to_string_lossy(),"ext":ext,
                "size":meta.len(),"outline":outline,"target":target}));
            self.files.insert(id, path);
        }
        if !rows.is_empty() {
            self.send(json!({"type":"add","rows":rows}))
        }
        if total != rows.len() {
            self.warn(self.t(
                "Folders or inaccessible files were skipped.",
                "Папки та недоступні файли пропущено.",
            ))
        }
    }
    fn view(&self, path: &str, open: bool) {
        let p = Path::new(path);
        let Some(stamp) = self.created.get(path) else {
            self.warn(self.t(
                "This file is missing from the saved history.",
                "Цього файлу немає у збереженій історії.",
            ));
            return;
        };
        if !p.is_file() {
            self.warn(self.t(
                "The file was moved or deleted.",
                "Файл переміщено або видалено.",
            ));
            return;
        }
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if open {
            let allowed = matches!(ext.as_str(), "zip" | "b64" | "hex")
                || CATALOG["routes"]
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|v| v.as_array().unwrap().iter().any(|x| x == &ext));
            if !allowed || ext == "bin" || shell::stamp(p).as_ref() != Some(stamp) {
                self.warn(self.t(
                    "Use Show in folder for changed or unrecognized files.",
                    "Для змінених або невідомих файлів виберіть «Показати в папці».",
                ));
                return;
            }
        }
        if !shell::view(self.hwnd, p, open) {
            self.warn(self.t(
                "Windows could not open this file.",
                "Windows не вдалося відкрити файл.",
            ))
        }
    }
    fn busy(&self) -> bool {
        self.running.is_some() || self.pending.is_some()
    }
    fn cancel(&mut self) {
        if let Some(task) = self.pending.take() {
            self.send(json!({"type":"result","id":task["id"],"cancelled":true}));
        }
        if let Some(job) = &self.running {
            job.cancel()
        }
    }
    pub fn exit(&mut self) {
        if self.closing {
            return;
        }
        if self.busy() {
            let text = self.t(
                "Cancel conversion and exit? Completed files will be kept.",
                "Зупинити перетворення та вийти? Готові файли залишаться на диску.",
            );
            let result = unsafe {
                MessageBoxW(
                    Some(self.hwnd),
                    &HSTRING::from(text),
                    w!("FERRO"),
                    MB_YESNO | MB_DEFBUTTON2,
                )
            };
            if result != IDYES {
                return;
            }
            self.cancel();
        }
        self.closing = true;
        if self.running.is_none() {
            window::close(self.hwnd)
        }
    }
    fn begin(&mut self, m: Value) {
        if self.busy() {
            return;
        }
        let Some(runtime) = &self.runtime else {
            self.pending = Some(m);
            return;
        };
        let id = field(&m, "id");
        let tx = self.events.clone();
        let result = match (runtime, self.files.get(id)) {
            (Ok(rt), Some(src)) => jobs::launch(
                rt,
                src,
                &self.folder,
                id,
                field(&m, "target"),
                m["options"].clone(),
                move |msg| tx.send(Event::Worker(msg)),
            ),
            (Err(e), _) => Err(format!(
                "{} · {e}",
                self.t(
                    "Cannot load conversion tools",
                    "Не вдалося завантажити компоненти"
                )
            )),
            _ => Err(engine::MISSING.to_string()),
        };
        match result {
            Ok(r) => self.running = Some(r),
            Err(error) => self.send(json!({"type":"result","id":id,"error":error})),
        }
    }
    pub fn receive(&mut self, event: Event) {
        match event {
            Event::Worker(msg) => {
                if msg["type"] == "result" {
                    self.running = None;
                    if self.closing {
                        window::close(self.hwnd);
                        return;
                    }
                    if let Some(path) = msg["path"].as_str() {
                        if let Some(stamp) = shell::stamp(Path::new(path)) {
                            self.created.insert(path.into(), stamp);
                        }
                    }
                }
                self.send(msg)
            }
            Event::Update(msg) => {
                if self.updater.process(&msg) {
                    self.send(msg)
                }
            }
            Event::PeriodicCheck => {
                if self.automatic() && !self.closing {
                    self.updater.start(&self.home, self.events.clone(), false)
                }
            }
            Event::Installed(rt) => {
                if let Err(e) = &rt {
                    self.warn(&format!(
                        "{} · {e}",
                        self.t(
                            "Cannot load conversion tools",
                            "Не вдалося завантажити компоненти"
                        )
                    ))
                }
                self.runtime = Some(rt);
                if let Some(m) = self.pending.take() {
                    self.begin(m)
                }
            }
            Event::Command(m) if !self.closing => self.command(m),
            _ => {}
        }
    }
    fn command(&mut self, m: Value) {
        let action = field(&m, "type");
        let from = field(&m, "from");
        match action {
            "ready" if !self.ready => {
                self.ready = true;
                #[cfg(feature = "qa")]
                {
                    self.folder = self.home.to_string_lossy().into_owned();
                }
                self.send(json!({"type":"init","catalog":&*CATALOG,"config":self.config,"folder":self.folder,"nativeDrag":self.native_drag,"version":crate::update::CURRENT}));
                if crate::update::just_updated(&self.home) {
                    self.send(json!({"type":"update","state":"installed","manual":false,"version":crate::update::CURRENT}));
                }
                self.updater.schedule(self.events.clone());
                if self.automatic() {
                    self.updater.start(&self.home, self.events.clone(), false)
                }
                let paths = std::env::args_os().skip(1).map(PathBuf::from).collect();
                self.add(paths, "", "")
            }
            "checkUpdate" => self.updater.start(&self.home, self.events.clone(), true),
            "window" => window::action(self.hwnd, field(&m, "action")),
            "pick" | "folder" if action == "pick" || !self.busy() => {
                match shell::pick(self.hwnd, action == "folder", from, self.uk()) {
                    Ok(paths) if !paths.is_empty() && action == "folder" => {
                        self.folder = paths[0].to_string_lossy().into_owned();
                        self.send(json!({"type":"folder","folder":self.folder}));
                    }
                    Ok(paths) => self.add(paths, from, field(&m, "to")),
                    Err(e) => self.warn(&e.to_string()),
                }
            }
            "resetFolder" if !self.busy() => {
                self.folder.clear();
                self.send(json!({"type":"folder","folder":""}))
            }
            "drop" => self.add(
                serde_json::from_value(m["paths"].clone()).unwrap_or_default(),
                "",
                "",
            ),
            "forget" => {
                if let Some(id) = m["id"].as_str() {
                    self.files.remove(id);
                } else if !self.busy() {
                    self.files.clear();
                }
            }
            "open" | "show" => self.view(field(&m, "path"), action == "open"),
            "save" => {
                if self.save(m["config"].clone()).is_err() {
                    self.warn(self.t(
                        "Could not save settings.",
                        "Не вдалося зберегти налаштування.",
                    ))
                }
            }
            "convert" => self.begin(m),
            "stop" => self.cancel(),
            #[cfg(feature = "qa")]
            "capture" => {
                use webview2_com::{
                    CapturePreviewCompletedHandler,
                    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                };
                use windows::Win32::{
                    System::Com::{STGM_CREATE, STGM_SHARE_EXCLUSIVE, STGM_WRITE},
                    UI::Shell::SHCreateStreamOnFileW,
                };
                unsafe {
                    let name = HSTRING::from(self.home.join("preview.png").as_path());
                    if let Ok(stream) = SHCreateStreamOnFileW(
                        &name,
                        (STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE).0,
                    ) {
                        let dest = stream.clone();
                        let callback =
                            CapturePreviewCompletedHandler::create(Box::new(move |status| {
                                drop(dest);
                                status
                            }));
                        let _ = self.web.CapturePreview(
                            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                            &stream,
                            &callback,
                        );
                    }
                }
            }
            #[cfg(feature = "qa")]
            "qa" => {
                let _ = fs::write(
                    self.home.join("report.json"),
                    serde_json::to_vec_pretty(&m).unwrap(),
                );
                window::close(self.hwnd)
            }
            _ => {}
        }
    }
}
