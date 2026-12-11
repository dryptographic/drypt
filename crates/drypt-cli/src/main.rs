//! The `drypt` binary: a thin wrapper around the library's [`drypt_cli::run`].
//!
//! The command itself lives in `lib.rs` so its serving surface is testable.

fn main() -> std::process::ExitCode {
    drypt_cli::run()
}
