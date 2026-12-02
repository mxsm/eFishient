fn main() {
    let resource = "src/native/session_limit.rc";
    println!("cargo:rerun-if-changed={resource}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for(resource, ["efishient"], embed_resource::NONE)
            .manifest_required()
            .expect("compile the desktop session limit dialog");
    }
}
