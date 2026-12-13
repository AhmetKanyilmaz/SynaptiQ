//! Admission control for the isolated CUDA 12.8 worker. No driver DLL is
//! linked into the host. The worker also checks the actual GGML CUDA device.

#[derive(Debug, Clone)]
pub(super) struct Device {
    pub uuid: String,
    pub capability: String,
    pub driver: String,
    pub free: u64,
}

fn parse(line: &str) -> Result<Device, &'static str> {
    let mut fields = line.split(',').map(str::trim);
    let uuid = fields.next().ok_or("gpuMissing")?;
    let capability = fields.next().ok_or("gpuUnsupported")?;
    let driver = fields.next().ok_or("driver")?;
    let free = fields
        .next()
        .and_then(|v| v.parse::<u64>().ok())
        .ok_or("vram")?;
    if !uuid.starts_with("GPU-")
        || uuid.len() != 40
        || !uuid[4..]
            .bytes()
            .all(|c| c.is_ascii_hexdigit() || c == b'-')
    {
        return Err("gpuMissing");
    }
    let version = |s: &str| {
        s.split_once('.').and_then(|(major, minor)| {
            Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?))
        })
    };
    if version(driver) < Some((572, 61)) {
        return Err("driver");
    }
    // Native cubins only. A newer major cannot run an older major's
    // binary. This GGML revision rewrites 120 to architecture-specific 120a.
    if !matches!(version(capability), Some((7, 5) | (8..=10, _) | (12, 0))) {
        return Err("gpuUnsupported");
    }
    Ok(Device {
        uuid: uuid.into(),
        capability: capability.into(),
        driver: driver.into(),
        free: free.saturating_mul(1 << 20),
    })
}

pub(super) fn fits(
    free: u64,
    bytes: u64,
    context: usize,
    layers: Option<u32>,
    initialized: bool,
) -> bool {
    // Partial placement is model dependent. Let the isolated loader try it
    // when there is room for the context, scratch space and at least one layer.
    let weights = if layers.is_some() {
        bytes.min(256 << 20)
    } else {
        bytes
    };
    // GGML reports free memory *after* driver/context initialization. Only
    // reserve startup space in the parent's preflight, before that allocation.
    let scratch_mib: u64 = if initialized { 192 } else { 384 };
    let reserve = (scratch_mib << 20).saturating_add((context as u64).saturating_mul(144 << 10));
    layers != Some(0) && free >= reserve.saturating_add(weights)
}

fn check_payload(path: &std::path::Path) -> Result<(), &'static str> {
    use std::fs;
    let parent =
        fs::canonicalize(path.parent().ok_or("workerMissing")?).map_err(|_| "workerMissing")?;
    let trusted = |name: &str| {
        let file = parent.join(name);
        file.is_file() && fs::canonicalize(&file).is_ok_and(|resolved| resolved == file)
    };
    super::validate_local_path(&parent).map_err(|_| "workerMissing")?;
    if path.file_name().is_none_or(|n| n != "rust-rag-cuda.exe") || !trusted("rust-rag-cuda.exe") {
        return Err("workerMissing");
    }
    if !["cudart64_12.dll", "cublas64_12.dll", "cublasLt64_12.dll"]
        .into_iter()
        .all(trusted)
        || parent.join("nvcuda.dll").exists()
    {
        return Err("runtime");
    }
    Ok(())
}

fn choose_device(output: &str) -> Result<Device, &'static str> {
    let mut reason = "gpuMissing";
    output
        .lines()
        .filter_map(|line| match parse(line) {
            Ok(d) => Some(d),
            Err(e) => {
                reason = e;
                None
            }
        })
        .max_by_key(|d| d.free)
        .ok_or(reason)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn probe(path: &std::path::Path, work: &super::Work) -> Result<Device, &'static str> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    check_payload(path)?;
    let root = std::env::var_os("SystemRoot").ok_or("driver")?;
    let system = std::path::PathBuf::from(root).join("System32");
    if !system.is_absolute() || !system.join("nvcuda.dll").is_file() {
        return Err("driver");
    }
    let mut child = Command::new(system.join("nvidia-smi.exe"))
        .current_dir(&system)
        .args([
            "--query-gpu=uuid,compute_cap,driver_version,memory.free",
            "--format=csv,noheader,nounits",
        ])
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "gpuMissing")?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(5) && work.check_cancel().is_ok() => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("driver");
            }
        }
    }
    let result = child.wait_with_output().map_err(|_| "driver")?;
    if !result.status.success() {
        return Err("driver");
    }
    choose_device(&String::from_utf8_lossy(&result.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_missing_runtime_and_local_driver_before_spawn() {
        let dir = std::env::temp_dir().join(format!("rust-rag-cuda-check-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let worker = dir.join("rust-rag-cuda.exe");
        assert_eq!(check_payload(&worker), Err("workerMissing"));
        std::fs::write(&worker, []).unwrap();
        for dll in ["cudart64_12.dll", "cublas64_12.dll", "cublasLt64_12.dll"] {
            assert_eq!(check_payload(&worker), Err("runtime"));
            std::fs::write(dir.join(dll), []).unwrap();
        }
        assert_eq!(check_payload(&worker), Ok(()));
        std::fs::write(dir.join("nvcuda.dll"), []).unwrap();
        assert_eq!(check_payload(&worker), Err("runtime"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn choose_only_compatible_devices_by_free_memory() {
        assert_eq!(choose_device("").unwrap_err(), "gpuMissing");
        let gpu = "GPU-11111111-2222-3333-4444-555555555555";
        let listing =
            format!("{gpu}, 7.0, 572.61, 8100\n{gpu}, 7.5, 572.61, 1000\n{gpu}, 8.9, 572.61, 4000");
        assert_eq!(choose_device(&listing).unwrap().capability, "8.9");
    }
    #[test]
    fn driver_capability_and_vram_gates() {
        let gpu = "GPU-11111111-2222-3333-4444-555555555555";
        let d = parse(&format!("{gpu}, 7.5, 572.61, 3905")).unwrap();
        assert_eq!(
            (&d.uuid[..], &d.capability[..], &d.driver[..]),
            (gpu, "7.5", "572.61")
        );
        assert!(fits(d.free, 2497280256, 4096, None, false));
        assert!(!fits(3296 << 20, 2497280256, 4096, None, false));
        assert!(fits(3296 << 20, 2497280256, 4096, None, true));
        assert!(!fits(1 << 30, 2497280256, 4096, None, true));
        assert!(!fits(d.free, 2497280256, 4096, Some(0), false));
        assert_eq!(
            parse(&format!("{gpu}, 7.0, 572.61, 3905")).unwrap_err(),
            "gpuUnsupported"
        );
        assert!(parse(&format!("{gpu}, 8.6, 572.61, 3905")).is_ok());
        assert!(parse(&format!("{gpu}, 12.0, 572.61, 3905")).is_ok());
        for arch in ["11.0", "12.1", "13.0", "N/A"] {
            assert_eq!(
                parse(&format!("{gpu}, {arch}, 572.61, 3905")).unwrap_err(),
                "gpuUnsupported"
            );
        }
        assert_eq!(
            parse(&format!("{gpu}, 7.5, 560.10, 3905")).unwrap_err(),
            "driver"
        );
        assert!(parse("").is_err());
    }
}
