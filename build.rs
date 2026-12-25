fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set("FileDescription", "帧羽 · 截图与标注")
        .set("ProductName", "帧羽 PlumeSnip")
        .compile()
        .expect("Windows SDK resource compiler");
}
