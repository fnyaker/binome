// Recompile quand l'interface web est reconstruite, pour que le binaire
// embarque toujours la dernière version de `web/dist`.
fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
}
