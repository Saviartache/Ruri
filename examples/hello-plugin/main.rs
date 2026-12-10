fn main() -> std::io::Result<()> {
    ruri_plugin_sdk::run(hello_plugin::Hello::default())
}
