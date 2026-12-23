use std::process::Command;

pub struct RunResult {
    pub code: i32,
    pub output: String,
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn finish(cmd: &mut Command) -> Result<RunResult, String> {
    let out = hidden(cmd).output().map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(RunResult {
        code: out.status.code().unwrap_or(-1),
        output: text.trim().to_string(),
    })
}

pub fn run(file: &str, args: &[&str]) -> Result<RunResult, String> {
    finish(Command::new(file).args(args))
}

/// Runs a program with the user's own rights only: administrator membership is switched off in
/// its token, which also works when UAC is off. Returns its exit code.
#[cfg(windows)]
pub fn run_without_admin(exe: &std::path::Path, args: &str, limit: std::time::Duration) -> Result<u32, String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    type Handle = *mut c_void;

    #[repr(C)]
    struct Label {
        sid: *mut c_void,
        attributes: u32,
    }
    #[repr(C)]
    struct Startup {
        size: u32,
        names: [*mut u16; 3],
        numbers: [u32; 8],
        show_window: u16,
        reserved_size: u16,
        reserved: *mut u8,
        std_handles: [Handle; 3],
    }
    #[repr(C)]
    struct Info {
        process: Handle,
        thread: Handle,
        process_id: u32,
        thread_id: u32,
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn SaferCreateLevel(scope: u32, level: u32, flags: u32, out: *mut Handle, reserved: *mut c_void) -> i32;
        fn SaferComputeTokenFromLevel(level: Handle, from: Handle, out: *mut Handle, flags: u32, reserved: *mut c_void) -> i32;
        fn SaferCloseLevel(level: Handle) -> i32;
        fn ConvertStringSidToSidW(text: *const u16, sid: *mut *mut c_void) -> i32;
        fn GetLengthSid(sid: *mut c_void) -> u32;
        fn SetTokenInformation(token: Handle, class: u32, info: *const c_void, len: u32) -> i32;
        fn CreateProcessAsUserW(token: Handle, app: *const u16, line: *mut u16, pa: *const c_void, ta: *const c_void, inherit: i32, flags: u32, env: *const c_void, dir: *const u16, si: *const Startup, pi: *mut Info) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn GetExitCodeProcess(h: Handle, code: *mut u32) -> i32;
        fn TerminateProcess(h: Handle, code: u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn LocalFree(p: *mut c_void) -> *mut c_void;
    }
    const SCOPE_USER: u32 = 2;
    const NORMAL_USER: u32 = 0x20000;
    const TOKEN_INTEGRITY_LEVEL: u32 = 25;
    const INTEGRITY: u32 = 0x20;

    let failed = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let app = wide(exe.as_os_str());
    let mut line = wide(format!("\"{}\" {args}", exe.display()).as_ref());
    let dir = exe.parent().map(|d| wide(d.as_os_str()));
    unsafe {
        let (mut level, mut token) = (null_mut(), null_mut());
        if SaferCreateLevel(SCOPE_USER, NORMAL_USER, 1, &mut level, null_mut()) == 0 {
            return Err(failed("couldn't drop admin rights"));
        }
        let ok = SaferComputeTokenFromLevel(level, null_mut(), &mut token, 0, null_mut());
        let error = failed("couldn't drop admin rights");
        SaferCloseLevel(level);
        if ok == 0 {
            return Err(error);
        }
        // Medium integrity, the level of any normal program.
        let mut sid = null_mut();
        if ConvertStringSidToSidW(wide("S-1-16-8192".as_ref()).as_ptr(), &mut sid) != 0 {
            let label = Label { sid, attributes: INTEGRITY };
            let size = std::mem::size_of::<Label>() as u32 + GetLengthSid(sid);
            SetTokenInformation(token, TOKEN_INTEGRITY_LEVEL, &label as *const Label as *const c_void, size);
            LocalFree(sid);
        }
        let mut si: Startup = std::mem::zeroed();
        si.size = std::mem::size_of::<Startup>() as u32;
        let mut pi: Info = std::mem::zeroed();
        let started = CreateProcessAsUserW(token, app.as_ptr(), line.as_mut_ptr(), null(), null(), 0, 0x0800_0000, null(), dir.as_ref().map_or(null(), |d| d.as_ptr()), &si, &mut pi);
        let error = failed("couldn't start the installer");
        CloseHandle(token);
        if started == 0 {
            return Err(error);
        }
        let done = WaitForSingleObject(pi.process, limit.as_millis() as u32) == 0;
        let mut code = 0;
        if done {
            GetExitCodeProcess(pi.process, &mut code);
        } else {
            TerminateProcess(pi.process, 1);
        }
        CloseHandle(pi.thread);
        CloseHandle(pi.process);
        if done {
            Ok(code)
        } else {
            Err("timed out: the installer didn't finish".into())
        }
    }
}

#[cfg(not(windows))]
pub fn run_without_admin(_: &std::path::Path, _: &str, _: std::time::Duration) -> Result<u32, String> {
    Err("Windows only".into())
}

pub fn cmd(command: &str) -> Result<RunResult, String> {
    let mut c = Command::new("cmd.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.raw_arg(format!("/d /c {command}"));
    }
    #[cfg(not(windows))]
    c.args(["/d", "/c", command]);
    finish(&mut c)
}

pub fn powershell(script: &str) -> Result<RunResult, String> {
    let wrapped =
        format!("$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; {script}");
    let utf16: Vec<u8> = wrapped
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    run(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &base64(&utf16),
        ],
    )
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

pub fn last_line(s: &str) -> &str {
    s.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn runs_without_admin_and_returns_the_exit_code() {
        let cmd = std::path::PathBuf::from(std::env::var_os("ComSpec").unwrap());
        let limit = std::time::Duration::from_secs(20);
        assert_eq!(super::run_without_admin(&cmd, "/d /c exit 7", limit), Ok(7));
    }

    #[test]
    fn base64_matches() {
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::base64(b"M"), "TQ==");
    }
}
