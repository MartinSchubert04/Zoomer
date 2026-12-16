// Embebe el icono y el manifest (DPI por monitor) en el .exe.
fn main() {
    println!("cargo:rerun-if-changed=zoomer.rc");
    println!("cargo:rerun-if-changed=zoomer.manifest");
    println!("cargo:rerun-if-changed=assets/zoomer.ico");
    embed_resource::compile("zoomer.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
