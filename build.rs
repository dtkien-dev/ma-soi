//! Gắn icon vào file .exe.

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    // `cargo check` cho Windows từ máy khác không có rc.exe; bản phát hành luôn build trên Windows.
    if windows && cfg!(windows) {
        winresource::WindowsResource::new()
            .set_icon("icons/icon.ico")
            .compile()
            .expect("không gắn được icon");
    }
}
