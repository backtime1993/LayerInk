fn main() {
    println!("cargo:rerun-if-changed=assets/mark.ico");
    embed_resource::compile("assets/mark.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
