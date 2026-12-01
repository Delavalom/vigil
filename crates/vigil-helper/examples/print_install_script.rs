//! Prints the install and uninstall scripts for review:
//! `cargo run -p vigil-helper --example print_install_script -- <helper-binary>`
fn main() {
    let bin = std::env::args().nth(1).unwrap_or_else(|| "/path/to/vigil-helper".into());
    let uid = unsafe { libc::getuid() };
    println!("# install\n{}", vigil_helper::install_script(std::path::Path::new(&bin), uid));
    println!("# uninstall\n{}", vigil_helper::uninstall_script());
}
