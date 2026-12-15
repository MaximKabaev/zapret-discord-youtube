//! OS layer. Real implementations on Windows; inert stubs elsewhere so the core builds and
//! its pure logic can be unit-tested on Linux.
use crate::model::ServiceState;
use std::path::Path;
use std::process::{Child, Command, Output};

pub const SERVICE_NAME: &str = "zapret";
pub const STRATEGY_REG_VALUE: &str = "zapret-discord-youtube";

/// Run a console program without flashing a window; capture output.
pub fn run_hidden(program: &str, args: &[&str]) -> std::io::Result<Output> {
    let mut c = Command::new(program);
    c.args(args);
    hide(&mut c);
    c.output()
}

pub fn output_text(o: &Output) -> String {
    let mut s = crate::util::decode(&o.stdout);
    s.push_str(&crate::util::decode(&o.stderr));
    s
}

#[cfg(windows)]
pub fn hide(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
pub fn hide(_c: &mut Command) {}

/// Start winws2.exe with a raw argument string (exactly as it would appear in the service binPath).
pub fn spawn_winws(bin_dir: &Path, args: &str) -> std::io::Result<Child> {
    let mut c = Command::new(bin_dir.join("winws2.exe"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.raw_arg(args);
    }
    #[cfg(not(windows))]
    {
        c.args(crate::strategy::tokenize(args));
    }
    c.current_dir(bin_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    hide(&mut c);
    c.spawn()
}

pub fn process_running(names: &[&str]) -> bool {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        let n = p.name().to_string_lossy().to_ascii_lowercase();
        names.iter().any(|x| n == x.to_ascii_lowercase())
    })
}

pub fn kill_processes(names: &[&str]) {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    for p in sys.processes().values() {
        let n = p.name().to_string_lossy().to_ascii_lowercase();
        if names.iter().any(|x| n == x.to_ascii_lowercase()) {
            p.kill();
        }
    }
}

pub fn winws_running() -> bool {
    process_running(&["winws2.exe", "winws.exe"])
}

pub fn kill_winws() {
    kill_processes(&["winws2.exe", "winws.exe"]);
}

/// service.bat :tcp_enable
pub fn enable_tcp_timestamps() {
    let _ = run_hidden("netsh", &["interface", "tcp", "set", "global", "timestamps=enabled"]);
}

// ======================= Windows =======================
#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::Services::*;
    use winreg::enums::*;
    use winreg::RegKey;

    fn w(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    struct H(SC_HANDLE);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CloseServiceHandle(self.0) };
            }
        }
    }

    fn scm(access: u32) -> Result<H, String> {
        let h = unsafe { OpenSCManagerW(null(), null(), access) };
        if h.is_null() {
            Err(format!("Can't open Service Control Manager (error {})", unsafe { GetLastError() }))
        } else {
            Ok(H(h))
        }
    }

    fn open(name: &str, access: u32) -> Result<Option<H>, String> {
        let m = scm(SC_MANAGER_CONNECT)?;
        let n = w(name);
        let h = unsafe { OpenServiceW(m.0, n.as_ptr(), access) };
        if h.is_null() {
            let e = unsafe { GetLastError() };
            if e == ERROR_SERVICE_DOES_NOT_EXIST {
                Ok(None)
            } else {
                Err(format!("Can't open service {name} (error {e})"))
            }
        } else {
            Ok(Some(H(h)))
        }
    }

    pub fn service_state(name: &str) -> ServiceState {
        let Ok(Some(h)) = open(name, SERVICE_QUERY_STATUS) else {
            return ServiceState::NotInstalled;
        };
        let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { QueryServiceStatus(h.0, &mut st) } == 0 {
            return ServiceState::NotInstalled;
        }
        match st.dwCurrentState {
            SERVICE_RUNNING => ServiceState::Running,
            SERVICE_START_PENDING | SERVICE_CONTINUE_PENDING => ServiceState::StartPending,
            SERVICE_STOP_PENDING | SERVICE_PAUSE_PENDING => ServiceState::StopPending,
            _ => ServiceState::Stopped,
        }
    }

    pub fn stop_service(name: &str, wait_ms: u64) -> Result<(), String> {
        let Some(h) = open(name, SERVICE_STOP | SERVICE_QUERY_STATUS)? else { return Ok(()) };
        let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        unsafe { ControlService(h.0, SERVICE_CONTROL_STOP, &mut st) };
        let t = std::time::Instant::now();
        while t.elapsed().as_millis() < wait_ms as u128 {
            if unsafe { QueryServiceStatus(h.0, &mut st) } == 0 || st.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Err(format!("{name} did not stop in time"))
    }

    pub fn start_service(name: &str) -> Result<(), String> {
        let Some(h) = open(name, SERVICE_START)? else { return Err(format!("{name} is not installed")) };
        if unsafe { StartServiceW(h.0, 0, null()) } == 0 {
            let e = unsafe { GetLastError() };
            if e != ERROR_SERVICE_ALREADY_RUNNING {
                return Err(format!("Can't start {name} (error {e})"));
            }
        }
        Ok(())
    }

    pub fn delete_service(name: &str) -> Result<(), String> {
        let Some(h) = open(name, 0x0001_0000 /* DELETE */ | SERVICE_STOP)? else { return Ok(()) };
        if unsafe { DeleteService(h.0) } == 0 {
            let e = unsafe { GetLastError() };
            if e != ERROR_SERVICE_MARKED_FOR_DELETE {
                return Err(format!("Can't delete {name} (error {e})"));
            }
        }
        Ok(())
    }

    /// Equivalent of: sc create zapret binPath= "<bin_path>" DisplayName= "zapret" start= auto
    pub fn create_service(name: &str, bin_path: &str, description: &str) -> Result<(), String> {
        let m = scm(SC_MANAGER_CREATE_SERVICE)?;
        let (n, bp) = (w(name), w(bin_path));
        let h = unsafe {
            CreateServiceW(
                m.0,
                n.as_ptr(),
                n.as_ptr(),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                bp.as_ptr(),
                null(),
                std::ptr::null_mut(),
                null(),
                null(),
                null(),
            )
        };
        if h.is_null() {
            return Err(format!("Can't create service (error {})", unsafe { GetLastError() }));
        }
        let h = H(h);
        let mut d = w(description);
        let mut info = SERVICE_DESCRIPTIONW { lpDescription: d.as_mut_ptr() };
        unsafe { ChangeServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, &mut info as *mut _ as *const _) };
        Ok(())
    }

    fn service_key(name: &str) -> Option<RegKey> {
        RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(format!(r"System\CurrentControlSet\Services\{name}"), KEY_READ | KEY_WRITE)
            .or_else(|_| RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!(r"System\CurrentControlSet\Services\{name}")))
            .ok()
    }

    pub fn service_image_path(name: &str) -> Option<String> {
        service_key(name)?.get_value::<String, _>("ImagePath").ok()
    }

    pub fn installed_strategy() -> Option<String> {
        service_key(SERVICE_NAME)?.get_value::<String, _>(STRATEGY_REG_VALUE).ok()
    }

    pub fn set_installed_strategy(id: &str) -> Result<(), String> {
        let k = service_key(SERVICE_NAME).ok_or("service key missing")?;
        k.set_value(STRATEGY_REG_VALUE, &id.to_string()).map_err(|e| e.to_string())
    }

    pub fn is_admin() -> bool {
        unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
    }

    /// Names of all win32 services (any state), for diagnostics.
    pub fn list_services(active_only: bool) -> Vec<(String, String)> {
        let Ok(m) = scm(SC_MANAGER_ENUMERATE_SERVICE) else { return vec![] };
        let state = if active_only { SERVICE_ACTIVE } else { SERVICE_STATE_ALL };
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut resume = 0u32;
        unsafe {
            EnumServicesStatusExW(m.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32 | SERVICE_DRIVER, state, std::ptr::null_mut(), 0, &mut needed, &mut count, &mut resume, null())
        };
        let mut buf = vec![0u8; needed as usize + 4096];
        resume = 0;
        let ok = unsafe {
            EnumServicesStatusExW(m.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32 | SERVICE_DRIVER, state, buf.as_mut_ptr(), buf.len() as u32, &mut needed, &mut count, &mut resume, null())
        };
        if ok == 0 {
            return vec![];
        }
        let items = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
        (0..count as usize)
            .map(|i| unsafe {
                let it = &*items.add(i);
                (pw(it.lpServiceName), pw(it.lpDisplayName))
            })
            .collect()
    }

    unsafe fn pw(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

// ======================= other OS (stubs) =======================
#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn service_state(_: &str) -> ServiceState {
        ServiceState::NotInstalled
    }
    pub fn stop_service(_: &str, _: u64) -> Result<(), String> {
        Ok(())
    }
    pub fn start_service(_: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn delete_service(_: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn create_service(_: &str, _: &str, _: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn service_image_path(_: &str) -> Option<String> {
        None
    }
    pub fn installed_strategy() -> Option<String> {
        None
    }
    pub fn set_installed_strategy(_: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn is_admin() -> bool {
        false
    }
    pub fn list_services(_: bool) -> Vec<(String, String)> {
        vec![]
    }
}

pub use imp::*;
