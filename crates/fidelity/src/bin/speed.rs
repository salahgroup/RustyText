//! `speed`: time, processor and memory of conversions, RustyText against LibreOffice.

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    return rt_fidelity::speed::main();
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("speed: the measures read /proc and need Linux");
        std::process::ExitCode::from(2)
    }
}
