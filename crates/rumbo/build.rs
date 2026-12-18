//! Embeds the app icon in the Windows executable. GPUI loads the icon with
//! resource id 1 for the window and the taskbar.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/rumbo.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("../../assets/icon/rumbo.ico", "1");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
