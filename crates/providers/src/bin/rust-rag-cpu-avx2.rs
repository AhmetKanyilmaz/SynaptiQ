fn main() -> std::process::ExitCode {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--stdio-v1")
        && rust_rag_providers::native::run_windows_cpu_worker().is_ok()
    {
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::FAILURE
}
