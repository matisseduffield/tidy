//! See `linux/root.rs`. Windows has no use for it.

fn main() {
    #[cfg(target_os = "linux")]
    std::process::exit(renew::root::main());
}
