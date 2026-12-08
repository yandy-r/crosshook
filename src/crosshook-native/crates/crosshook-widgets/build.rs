#[path = "../../gpui-compat.rs"]
mod gpui_compat;

fn main() {
    gpui_compat::read_lockfile(env!("CARGO_MANIFEST_DIR"));
}
