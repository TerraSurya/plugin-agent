#[path = "../../spec/registry.rs"]
mod registry;

fn main() {
    let mut targets = String::from("declare_targets! {\n");
    for profile in registry::profiles() {
        let target = &profile["target"];
        if !target.is_null() {
            targets.push_str(&format!(
                "({}, {:?}, {:?}),\n",
                target["variant"].as_str().unwrap(),
                target["id"].as_str().unwrap(),
                profile["label"].as_str().unwrap(),
            ));
        }
    }
    registry::emit("targets.rs", targets + "}\n");
}
