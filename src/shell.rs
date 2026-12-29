use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr,
};
use webview2_com::CoTaskMemPWSTR;
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::*,
        UI::{
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

pub fn pick(hwnd: HWND, folder: bool, ext: &str, uk: bool) -> Result<Vec<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let flags = if folder {
            FOS_PICKFOLDERS | FOS_PATHMUSTEXIST
        } else {
            FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST
        };
        dialog.SetOptions(flags | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT)?;
        let title = match (folder, uk) {
            (true, true) => w!("Папка для готових файлів"),
            (true, false) => w!("Choose an output folder"),
            (false, true) => w!("Виберіть файли для конвертації"),
            (false, false) => w!("Choose files to convert"),
        };
        dialog.SetTitle(title)?;
        let name = HSTRING::from(ext.to_ascii_uppercase());
        let mask = HSTRING::from(format!("*.{ext}"));
        if !folder && crate::engine::CATALOG["routes"].get(ext).is_some() {
            dialog.SetFileTypes(&[
                COMDLG_FILTERSPEC {
                    pszName: PCWSTR(name.as_ptr()),
                    pszSpec: PCWSTR(mask.as_ptr()),
                },
                COMDLG_FILTERSPEC {
                    pszName: if uk {
                        w!("Усі файли")
                    } else {
                        w!("All files")
                    },
                    pszSpec: w!("*.*"),
                },
            ])?;
        }
        if let Err(e) = dialog.Show(Some(hwnd)) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(vec![]);
            }
            return Err(e);
        }
        let files = dialog.GetResults()?;
        let mut paths = Vec::new();
        for i in 0..files.GetCount()? {
            let p = files.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            paths.push(PathBuf::from(CoTaskMemPWSTR::from(p).to_string()));
        }
        Ok(paths)
    }
}

pub fn stamp(path: &Path) -> Option<String> {
    let m = fs::symlink_metadata(path).ok()?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 {
        return None;
    }
    Some(format!("{}-{}", m.file_size(), m.last_write_time()))
}

pub fn view(hwnd: HWND, path: &Path, open: bool) -> bool {
    let file = HSTRING::from(path);
    unsafe {
        if open {
            return (ShellExecuteW(
                Some(hwnd),
                w!("open"),
                &file,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
            .0 as isize)
                > 32;
        }
        let mut pidl = ptr::null_mut();
        if SHParseDisplayName(&file, None, &mut pidl, 0, None).is_err() {
            return false;
        }
        let res = SHOpenFolderAndSelectItems(pidl, None, 0);
        CoTaskMemFree(Some(pidl.cast()));
        res.is_ok()
    }
}
