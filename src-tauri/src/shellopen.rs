//! Opens a file with the program the system associates with it, like a
//! double click: a `.jar` with Java, a `.bat` with the command interpreter.

use std::path::Path;

/// Whether `path` is a program the system can start on its own. Other files
/// go through [`open`].
pub fn is_program(path: &Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    if cfg!(windows) {
        matches!(ext.as_deref(), Some("exe" | "com"))
    } else {
        ext.is_none()
    }
}

/// Opens `path` with its associated program, passing `args`. Fails, without
/// asking the user to pick a program, when no program is associated.
#[cfg(windows)]
pub fn open(path: &Path, args: &[String], cwd: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Start-Process opens the file the way a double click does. A file type
    // with no program would make Windows ask for one, so the association is
    // checked first (shortcuts are always handled by the shell). The values
    // travel in environment variables, never in the script.
    let script = "$ErrorActionPreference = 'Stop'; \
        $ext = [IO.Path]::GetExtension($env:MW_OPEN_FILE); \
        if ($ext -ne '.lnk') { \
          Add-Type -Namespace Mw -Name Assoc -MemberDefinition '[DllImport(\"shlwapi.dll\", CharSet = CharSet.Unicode)] public static extern uint AssocQueryString(uint flags, uint str, string assoc, string extra, System.Text.StringBuilder outText, ref uint outLen);'; \
          $n = [uint32]1024; $sb = New-Object System.Text.StringBuilder 1024; \
          if ([Mw.Assoc]::AssocQueryString(0x400, 1, $ext, 'open', $sb, [ref]$n) -ne 0) { [Console]::Error.Write('code:1155'); exit 1 } \
        }; \
        $p = @{ FilePath = $env:MW_OPEN_FILE; WorkingDirectory = $env:MW_OPEN_DIR }; \
        if ($env:MW_OPEN_ARGS) { $p.ArgumentList = $env:MW_OPEN_ARGS }; \
        try { Start-Process @p } catch { \
          $e = $_.Exception; \
          while ($e -and -not ($e -is [ComponentModel.Win32Exception])) { $e = $e.InnerException }; \
          if ($e) { [Console]::Error.Write('code:' + $e.NativeErrorCode) } else { [Console]::Error.Write($_.Exception.Message) }; \
          exit 1 }";
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("MW_OPEN_FILE", path)
        .env("MW_OPEN_DIR", cwd)
        .env("MW_OPEN_ARGS", join_args(args))
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("Could not open {}: {err}", path.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    Err(match message.as_str() {
        // ERROR_NO_ASSOCIATION
        "code:1155" => {
            format!("No program opens .{ext} files on this PC. Install one (Java for .jar files) or pick an .exe instead.")
        }
        "code:2" | "code:3" => format!("{} was not found.", path.display()),
        _ => fail(path, &message),
    })
}

fn fail(path: &Path, message: &str) -> String {
    if message.is_empty() {
        format!("Could not open {}.", path.display())
    } else {
        format!("Could not open {}: {message}", path.display())
    }
}

#[cfg(not(windows))]
pub fn open(path: &Path, _args: &[String], cwd: &Path) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(path)
        .current_dir(cwd)
        .spawn()
        .map(drop)
        .map_err(|err| format!("Could not open {}: {err}", path.display()))
}

/// Joins arguments into one command line, quoting the ones with spaces.
#[cfg(windows)]
fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains([' ', '\t', '"']) {
                format!("\"{}\"", arg.replace('"', "\\\""))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn refuses_files_no_program_opens() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("launcher.mwnoassoc");
        std::fs::write(&file, "x").unwrap();
        let err = super::open(&file, &["--a b".to_owned()], dir.path()).unwrap_err();
        assert!(err.starts_with("No program opens .mwnoassoc"), "{err}");
    }
}
