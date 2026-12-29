//! Keep process and filesystem operations off the WebView message loop.
//! Each worker receives its task only once it belongs to a kill-on-close job.
use crate::engine::{self, FAILED, INVALID, MISSING, Task, WRITE_ERROR};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf, absolute},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, HANDLE},
        Storage::FileSystem::MoveFileW,
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject,
            },
            Threading::CREATE_NO_WINDOW,
        },
    },
    core::{GUID, HRESULT, HSTRING, PCWSTR},
};

const ACTIVE: u8 = 0;
const CANCELLED: u8 = 1;
const FINISHING: u8 = 2;
const FOLDER: &str = "Папка недоступна. Виберіть іншу папку збереження.";

pub struct Running {
    job: OwnedHandle,
    state: Arc<AtomicU8>,
}

impl Running {
    fn new() -> windows::core::Result<Self> {
        // The handle is non-inheritable. Closing it stops any remaining
        // descendants, including FFmpeg and specialist converters.
        unsafe {
            let raw = CreateJobObjectW(None, PCWSTR::null())?;
            let job = OwnedHandle::from_raw_handle(raw.0);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of_val(&info) as u32,
            )?;
            Ok(Self {
                job,
                state: Arc::new(AtomicU8::new(ACTIVE)),
            })
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.job.as_raw_handle())
    }

    pub fn cancel(&self) {
        if self
            .state
            .compare_exchange(ACTIVE, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            // Do not wait or join here. The monitor reaps the worker and
            // removes any incomplete file before sending the final event.
            unsafe {
                let _ = TerminateJobObject(self.handle(), 1);
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn output_stem(src: &Path) -> String {
    let name = src.file_name().unwrap_or_default().to_string_lossy();
    let ext = engine::extension(src);
    let stem = if ext.is_empty() {
        name.as_ref()
    } else {
        name.get(..name.len().saturating_sub(ext.len() + 1))
            .unwrap_or_default()
    };
    if stem.trim().is_empty() {
        "Файл".into()
    } else {
        stem.into()
    }
}

fn publish(task: &Task) -> Result<(PathBuf, u64), String> {
    let metadata = fs::symlink_metadata(&task.dst).map_err(|_| FAILED)?;
    if !metadata.is_file() {
        return Err(FAILED.into());
    }
    let dir = task.dst.parent().ok_or(FOLDER)?;
    let stem = output_stem(&task.src);
    let from = HSTRING::from(task.dst.as_path());
    for index in 0..10_000 {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!(" ({index})")
        };
        let path = dir.join(format!("{stem}{suffix}.{}", task.target));
        // MoveFileW never replaces an existing destination. A preflight
        // exists() check alone could race another conversion in this folder.
        match unsafe { MoveFileW(&from, &HSTRING::from(path.as_path())) } {
            Ok(()) => return Ok((path, metadata.len())),
            Err(e)
                if e.code() == HRESULT::from_win32(ERROR_ALREADY_EXISTS.0)
                    || e.code() == HRESULT::from_win32(ERROR_FILE_EXISTS.0)
                    || path.is_dir() =>
            {
                continue;
            }
            Err(_) => return Err(WRITE_ERROR.into()),
        }
    }
    Err(WRITE_ERROR.into())
}

fn cleanup(path: &Path) {
    // A terminated subprocess may briefly retain a file handle.
    for attempt in 0..8 {
        match fs::remove_file(path) {
            Ok(()) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(_) if attempt < 7 => thread::sleep(Duration::from_millis(90)),
            Err(_) => break,
        }
    }
}

fn communicate(child: &mut Child, task: &Task, progress: impl Fn(u64)) -> Result<String, String> {
    let mut stdin = child.stdin.take().ok_or(FAILED)?;
    let stdout = child.stdout.take().ok_or(FAILED)?;
    let data = serde_json::to_vec(task).map_err(|_| INVALID)?;
    stdin.write_all(&data).map_err(|_| FAILED)?;
    drop(stdin);

    let mut note = None;
    let mut error = None;
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|_| FAILED)?;
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(value) = event["progress"].as_u64() {
            progress(value.min(100));
        }
        if let Some(message) = event["error"].as_str() {
            error = Some(message.to_owned());
        }
        if event["done"] == true {
            note = Some(event["note"].as_str().unwrap_or_default().to_owned());
        }
    }
    if let Some(message) = error {
        return Err(message);
    }
    note.ok_or_else(|| FAILED.into())
}

fn monitor(mut child: Child, task: Task, id: String, state: Arc<AtomicU8>, notify: impl Fn(Value)) {
    let result = communicate(&mut child, &task, |value| {
        if state.load(Ordering::Acquire) == ACTIVE {
            notify(json!({"type":"progress","id":id,"value":value}));
        }
    });
    if result.is_err() {
        let _ = child.kill();
    }
    let success = child.wait().is_ok_and(|status| status.success());

    // Claim the final result exactly once. Cancellation wins until publication
    // starts. After that, a successful rename is always reported to the user.
    if state
        .compare_exchange(ACTIVE, FINISHING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        cleanup(&task.dst);
        notify(json!({"type":"result","id":id,"cancelled":true}));
        return;
    }
    let result = result.and_then(|note| {
        if !success {
            return Err(FAILED.to_string());
        }
        let (path, size) = publish(&task)?;
        Ok(json!({"type":"result","id":id,"path":path,"size":size,"note":note}))
    });
    match result {
        Ok(event) => notify(event),
        Err(error) => {
            cleanup(&task.dst);
            notify(json!({"type":"result","id":id,"error":error}));
        }
    }
}

pub fn launch(
    runtime: &Path,
    src: &Path,
    folder: &str,
    id: &str,
    target: &str,
    options: Value,
    notify: impl Fn(Value) + Send + 'static,
) -> Result<Running, String> {
    let src = absolute(src).map_err(|_| MISSING)?;
    if !src.is_file() {
        return Err(MISSING.into());
    }
    if !engine::allowed(&engine::extension(&src), target) {
        return Err(INVALID.into());
    }
    let dir = if folder.is_empty() {
        src.parent().ok_or(FOLDER)?.to_owned()
    } else {
        absolute(folder).map_err(|_| FOLDER)?
    };
    if !dir.is_dir() {
        return Err(FOLDER.into());
    }
    let guid = GUID::new().map_err(|_| WRITE_ERROR)?.to_u128();
    let dst = dir.join(format!(".ferro-{guid:032x}.{target}"));
    if dst.try_exists().unwrap_or(true) {
        return Err(WRITE_ERROR.into());
    }
    let task = Task {
        src,
        dst,
        target: target.into(),
        options,
    };
    let id = id.to_owned();
    let run = Running::new().map_err(|_| FAILED)?;
    let mut child = Command::new(std::env::current_exe().map_err(|_| FAILED)?)
        .arg("--worker")
        .current_dir(runtime)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAILED)?;
    // The worker is blocked reading its task until assignment succeeds.
    if unsafe { AssignProcessToJobObject(run.handle(), HANDLE(child.as_raw_handle())) }.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(FAILED.into());
    }
    let state = run.state.clone();
    thread::Builder::new()
        .name("ferro-worker".into())
        .spawn(move || monitor(child, task, id, state, notify))
        .map_err(|_| FAILED)?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filenames() {
        assert_eq!(output_stem(Path::new("Мої дані.2.TAR.GZ")), "Мої дані.2");
        assert_eq!(output_stem(Path::new("a.b.unknown")), "a.b");
        assert_eq!(output_stem(Path::new("LICENSE")), "LICENSE");
        assert_eq!(output_stem(Path::new(".zip")), "Файл");
    }

    #[test]
    fn never_replaces_existing_files() {
        let dir =
            std::env::temp_dir().join(format!("ferro-{:032x}", GUID::new().unwrap().to_u128()));
        fs::create_dir(&dir).unwrap();
        let first = dir.join("Архів.zip");
        let second = dir.join("Архів (1).zip");
        let task = Task {
            src: dir.join("Архів.tar.gz"),
            dst: dir.join(".ferro-test.zip"),
            target: "zip".into(),
            options: json!({}),
        };
        fs::write(&first, b"one").unwrap();
        fs::write(&second, b"two").unwrap();
        fs::write(&task.dst, b"three").unwrap();
        let (result, size) = publish(&task).unwrap();
        assert_eq!(size, 5);
        assert_eq!(result, dir.join("Архів (2).zip"));
        assert_eq!(fs::read(&first).unwrap(), b"one");
        assert_eq!(fs::read(&second).unwrap(), b"two");
        assert_eq!(fs::read(&result).unwrap(), b"three");
        assert!(!task.dst.exists());
        for file in [first, second, result] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
