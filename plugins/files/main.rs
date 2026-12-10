#[path = "src/index.rs"]
mod index;
#[path = "src/path.rs"]
mod path;
#[path = "src/plugin.rs"]
mod plugin;
#[path = "src/policy.rs"]
mod policy;
#[path = "src/query.rs"]
mod query;
#[path = "src/scan.rs"]
mod scan;
#[path = "src/worker.rs"]
mod worker;

#[cfg(test)]
#[path = "tests/index/mod.rs"]
mod tests;

fn main() -> std::io::Result<()> {
    ruri_plugin_sdk::run(plugin::Files::default())
}
