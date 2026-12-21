//! Puts the program's icon into the Windows executable, so that Explorer, the taskbar and
//! shortcuts show it.

fn main() {
    println!("cargo:rerun-if-changed=assets/paneltrail.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/paneltrail.ico");
        resource
            .compile()
            .expect("the icon could not be put into the program");
    }
}
