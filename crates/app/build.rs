//! Builds Shile's icon and name into `shile.exe` (`assets/shile.rc`), so Explorer, the taskbar and
//! Alt+Tab show them. GPUI loads the program's icon number 1 for every window it opens.

// A build script reports failure by stopping: the program mustn't be built without its icon.
#[allow(clippy::expect_used)]
fn main() {
    println!("cargo:rerun-if-changed=assets/shile.rc");
    println!("cargo:rerun-if-changed=assets/shile.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let part =
            |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).expect("version");
        let (major, minor, patch) = (part("MAJOR"), part("MINOR"), part("PATCH"));
        let macros = [
            format!("VERSION_NUMBERS={major},{minor},{patch},0"),
            format!("VERSION_TEXT=\"{major}.{minor}.{patch}\""),
        ];
        embed_resource::compile("assets/shile.rc", &macros)
            .manifest_optional()
            .expect("Shile's icon and name couldn't be built into the program");
    }
}
