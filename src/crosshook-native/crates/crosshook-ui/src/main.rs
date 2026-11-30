//! `crosshook-ui`: CrossHook's native UI binary (preview; see the crate docs).

fn main() -> std::process::ExitCode {
    crosshook_ui::run(std::env::args_os())
}
