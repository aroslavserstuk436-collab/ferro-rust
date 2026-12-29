//! Non-interactive access to an already signed-in GitHub account.
//! Only the path of the installed helper is remembered. A private token is
//! transient and may only be used for api.github.com by the transport module.
use crate::transport;
use serde_json::Value;
use std::{
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn helper_paths(home: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for key in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(dir) = env::var_os(key) {
            roots.push(PathBuf::from(dir))
        }
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs"))
    }
    let mut candidates: Vec<PathBuf> = vec![];
    for root in &roots {
        for sub in [
            "GitHub CLI/gh.exe",
            "Git/mingw64/bin/git-credential-manager.exe",
            "Git/ucrt64/bin/git-credential-manager.exe",
            "Git Credential Manager/git-credential-manager.exe",
        ] {
            candidates.push(root.join(sub));
        }
    }
    // A desktop launch can have a different PATH than the terminal that first ran FERRO.
    if let Ok(p) = fs::read_to_string(home.join("github-helper.txt")) {
        candidates.push(p.into())
    }
    if let Some(path) = env::var_os("PATH") {
        for bin in env::split_paths(&path).filter(|d| d.is_absolute()) {
            candidates.push(bin.join("gh.exe"));
            candidates.push(bin.join("git-credential-manager.exe"));
            if bin.join("git.exe").is_file()
                && let Some(parent) = bin.parent()
            {
                for sub in [
                    "mingw64/bin/git-credential-manager.exe",
                    "ucrt64/bin/git-credential-manager.exe",
                ] {
                    candidates.push(parent.join(sub));
                }
            }
        }
    }
    let mut result = vec![];
    for file in candidates {
        let Ok(file) = std::path::absolute(file) else {
            continue;
        };
        if !matches!(
            file.file_name().and_then(|n| n.to_str()),
            Some("gh.exe" | "git-credential-manager.exe")
        ) || !roots.iter().any(|dir| file.starts_with(dir))
            || !file.is_file()
            || result.contains(&file)
        {
            continue;
        }
        result.push(file);
    }
    result
}

fn session(exe: &Path, home: &Path) -> Option<String> {
    let gh = exe.file_name()? == "gh.exe";
    let mut cmd = Command::new(exe);
    if gh {
        cmd.args(["auth", "token", "--hostname", "github.com"]);
    } else {
        cmd.args(["--no-ui", "get"]);
    }
    let mut process = cmd
        .current_dir(home)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GCM_TRACE")
        .env_remove("GH_DEBUG")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = process.stdin.take()
        && !gh
    {
        let _ = stdin.write_all(b"protocol=https\nhost=github.com\n\n");
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while process.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = process.kill();
            let _ = process.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(60));
    }
    let out = process.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    let response = String::from_utf8(out.stdout).ok()?;
    let token = if gh {
        response.trim()
    } else {
        response.lines().find_map(|s| s.strip_prefix("password="))?
    };
    if token.is_empty() || token.len() > 4096 {
        return None;
    }
    Some(token.to_owned())
}

pub fn latest(home: &Path) -> Result<(Value, Option<String>), &'static str> {
    match transport::latest(None) {
        Ok(data) => return Ok((data, None)),
        Err("auth") => {}
        Err(e) => return Err(e),
    }
    for exe in helper_paths(home) {
        if let Some(token) = session(&exe, home) {
            match transport::latest(Some(&token)) {
                Ok(data) => {
                    let _ = fs::write(
                        home.join("github-helper.txt"),
                        exe.to_string_lossy().as_bytes(),
                    );
                    return Ok((data, Some(token)));
                }
                Err("auth") => {}
                Err(e) => return Err(e),
            }
        }
    }
    Err("auth")
}
