use serde_json::{Value, json};
use std::{
    cell::RefCell,
    path::Path,
    sync::mpsc::{Sender, channel},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, VK_LBUTTON},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, PWSTR, w},
};

type Fallible<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const WAKE: u32 = WM_APP + 1;
pub const EXIT: u32 = WM_APP + 2;

pub enum Event {
    Command(Value),
    Worker(Value),
    Update(Value),
    PeriodicCheck,
    Installed(std::io::Result<std::path::PathBuf>),
}

#[derive(Clone)]
pub struct Channel {
    tx: Sender<Event>,
    window: usize,
}
impl Channel {
    pub fn new(hwnd: HWND, tx: Sender<Event>) -> Self {
        Self {
            tx,
            window: hwnd.0 as usize,
        }
    }
    pub fn send(&self, event: Event) {
        if self.tx.send(event).is_ok() {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.window as *mut _)),
                    WAKE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

thread_local! {
    static CONTROL:RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
}

fn control() -> Option<ICoreWebView2Controller> {
    CONTROL.with(|slot| slot.borrow().clone())
}

fn monitor(hwnd: HWND) -> MONITORINFO {
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut m);
    }
    m
}
fn edge(hwnd: HWND) -> i32 {
    unsafe {
        if IsZoomed(hwnd).as_bool() {
            0
        } else {
            ((GetDpiForWindow(hwnd) as i32 + 12) / 24).max(3)
        }
    }
}
fn resize(hwnd: HWND) {
    let Some(c) = control() else { return };
    unsafe {
        let hidden = IsIconic(hwnd).as_bool();
        if !hidden {
            let mut r = RECT::default();
            if GetClientRect(hwnd, &mut r).is_ok() {
                let d = edge(hwnd);
                let _ = c.SetBounds(RECT {
                    left: d,
                    top: d,
                    right: r.right - d,
                    bottom: r.bottom - d,
                });
            }
        }
        let _ = c.SetIsVisible(!hidden);
        if let Ok(web) = c.CoreWebView2() {
            send(
                &web,
                &json!({"type":"visibility","hidden":hidden,"maximized":IsZoomed(hwnd).as_bool()}),
            )
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCALCSIZE => return LRESULT(0),
            WM_GETMINMAXINFO if l.0 != 0 => {
                let info = &mut *(l.0 as *mut MINMAXINFO);
                let monitor = monitor(hwnd);
                let work = monitor.rcWork;
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                info.ptMaxSize = POINT {
                    x: work.right - work.left,
                    y: work.bottom - work.top,
                };
                info.ptMaxPosition = POINT {
                    x: work.left - monitor.rcMonitor.left,
                    y: work.top - monitor.rcMonitor.top,
                };
                info.ptMinTrackSize = POINT {
                    x: (770 * dpi / 96).min(info.ptMaxSize.x),
                    y: (510 * dpi / 96).min(info.ptMaxSize.y),
                };
                return LRESULT(0);
            }
            WM_NCHITTEST if !IsZoomed(hwnd).as_bool() => {
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                let x = (l.0 as i16) as i32 - rect.left;
                let y = ((l.0 >> 16) as i16) as i32 - rect.top;
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                let e = edge(hwnd);
                let corner = 4 * e;
                let hit = if x >= e && x < width - e && y >= e && y < height - e {
                    HTCLIENT
                } else if x < corner && y < corner {
                    HTTOPLEFT
                } else if x >= width - corner && y < corner {
                    HTTOPRIGHT
                } else if x < corner && y >= height - corner {
                    HTBOTTOMLEFT
                } else if x >= width - corner && y >= height - corner {
                    HTBOTTOMRIGHT
                } else if y < e {
                    HTTOP
                } else if y >= height - e {
                    HTBOTTOM
                } else if x < e {
                    HTLEFT
                } else {
                    HTRIGHT
                };
                return LRESULT(hit as isize);
            }
            WM_DPICHANGED if l.0 != 0 => {
                let r = *(l.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return LRESULT(0);
            }
            WM_MOVE => {
                if let Some(c) = control() {
                    let _ = c.NotifyParentWindowPositionChanged();
                }
            }
            WM_SIZE => resize(hwnd),
            WM_SETFOCUS => {
                if let Some(c) = control() {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_CLOSE => {
                let _ = PostMessageW(Some(hwnd), EXIT, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

pub fn close(hwnd: HWND) {
    let c = CONTROL.with(|slot| slot.borrow_mut().take());
    unsafe {
        if let Some(c) = c {
            let _ = c.Close();
        }
        let _ = DestroyWindow(hwnd);
    }
}

pub fn action(hwnd: HWND, what: &str) {
    unsafe {
        match what {
            "min" => {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            "max" => {
                let _ = ShowWindow(
                    hwnd,
                    if IsZoomed(hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            }
            "close" => {
                let _ = PostMessageW(Some(hwnd), EXIT, WPARAM(0), LPARAM(0));
            }
            "drag" if GetKeyState(VK_LBUTTON.0 as i32) < 0 => {
                let _ = ReleaseCapture();
                SendMessageW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as _)),
                    Some(LPARAM(0)),
                );
            }
            _ => {}
        }
    }
}

pub fn create() -> Fallible<HWND> {
    unsafe {
        let h = HINSTANCE(GetModuleHandleW(None)?.0);
        let class = w!("Ferro.Rust.Window.3");
        let wc = WNDCLASSW {
            lpszClassName: class,
            hInstance: h,
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(h), PCWSTR(1 as *const u16)).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        let r = monitor(HWND::default()).rcWork;
        let scale = (GetDpiForSystem() as f32 / 96.)
            .min((r.right - r.left - 38) as f32 / 1200.)
            .min((r.bottom - r.top - 38) as f32 / 750.);
        let width = (1200. * scale) as i32;
        let height = (750. * scale) as i32;
        let x = if cfg!(feature = "qa") {
            -4200
        } else {
            (r.left + r.right - width) / 2
        };
        let hwnd = CreateWindowExW(
            if cfg!(feature = "qa") {
                WS_EX_TOOLWINDOW
            } else {
                WINDOW_EX_STYLE::default()
            },
            class,
            w!("FERRO"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            (r.top + r.bottom - height) / 2,
            width,
            height,
            None,
            None,
            Some(h),
            None,
        )?;
        Ok(hwnd)
    }
}

pub fn send(web: &ICoreWebView2, m: &Value) {
    unsafe {
        let _ = web.PostWebMessageAsJson(&HSTRING::from(m.to_string()));
    }
}

fn files(args: &ICoreWebView2WebMessageReceivedEventArgs) -> windows::core::Result<Vec<String>> {
    let mut paths = vec![];
    unsafe {
        let items = args
            .cast::<ICoreWebView2WebMessageReceivedEventArgs2>()?
            .AdditionalObjects()?;
        let mut count = 0;
        items.Count(&mut count)?;
        for i in 0..count {
            if let Ok(item) = items.GetValueAtIndex(i)?.cast::<ICoreWebView2File>() {
                let mut p = PWSTR::null();
                item.Path(&mut p)?;
                paths.push(CoTaskMemPWSTR::from(p).to_string());
            }
        }
    }
    Ok(paths)
}

pub fn attach(hwnd: HWND, home: &Path, events: Channel) -> Fallible<(ICoreWebView2, bool)> {
    let (tx, rx) = channel();
    let profile = HSTRING::from(home.join("View").as_os_str());
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &profile, None, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, env| {
            let _ = tx.send(status.and_then(|_| env.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )?;
    let env = rx.recv()??;
    let (tx, rx) = channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2Controller(hwnd, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, c| {
            let _ = tx.send(status.and_then(|_| c.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )?;
    let ctrl = rx.recv()??;
    unsafe {
        if let Ok(c) = ctrl.cast::<ICoreWebView2Controller2>() {
            let _ = c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 5,
                G: 5,
                B: 6,
            });
        }
        if let Ok(c) = ctrl.cast::<ICoreWebView2Controller4>() {
            let _ = c.SetAllowExternalDrop(true);
        }
        let web = ctrl.CoreWebView2()?;
        let settings = web.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
            let _ = s.SetAreBrowserAcceleratorKeysEnabled(false);
        }
        if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
            let _ = s.SetIsPasswordAutosaveEnabled(false);
            let _ = s.SetIsGeneralAutofillEnabled(false);
        }
        let native_drag = settings
            .cast::<ICoreWebView2Settings9>()
            .and_then(|s| s.SetIsNonClientRegionSupportEnabled(true))
            .is_ok();
        let mut token = 0;
        let mut first = true;
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, e| {
                if let Some(e) = e {
                    if !first {
                        e.SetCancel(true)?;
                    }
                    first = false;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, e| {
                if let Some(e) = e {
                    e.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, e| {
                if let Some(e) = e {
                    e.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut raw = PWSTR::null();
                    args.WebMessageAsJson(&mut raw)?;
                    let message = CoTaskMemPWSTR::from(raw);
                    if let Ok(mut v) = serde_json::from_str::<Value>(&message.to_string()) {
                        if v["type"] == "drop" {
                            v["paths"] = json!(files(&args).unwrap_or_default());
                        }
                        events.send(Event::Command(v))
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        CONTROL.with(|slot| slot.replace(Some(ctrl)));
        resize(hwnd);
        web.NavigateToString(&HSTRING::from(include_str!(concat!(
            env!("OUT_DIR"),
            "/app.html"
        ))))?;
        let _ = ShowWindow(
            hwnd,
            if cfg!(feature = "qa") {
                SW_SHOWNOACTIVATE
            } else {
                SW_SHOW
            },
        );
        Ok((web, native_drag))
    }
}
