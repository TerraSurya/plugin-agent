use serde_json::{json, Value};
use std::io::{self, BufRead};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("cli") => println!("starter"),
        Some("hook") => {
            let _: serde_json::Map<String, Value> = serde_json::from_reader(io::stdin())?;
            println!("{}", json!({"continue": true}));
        }
        Some("mcp") => {
            for line in io::stdin().lock().lines() {
                let request: Value = serde_json::from_str(&line?)?;
                let Some(id) = request.get("id") else {
                    continue;
                };
                let mut response = json!({"jsonrpc":"2.0","id":id});
                response["result"] = match request["method"].as_str() {
                    Some("initialize") => json!({
                        "protocolVersion":"2025-03-26",
                        "capabilities":{"tools":{}},
                        "serverInfo":{"name":"starter","version":"0.1.0"}
                    }),
                    Some("ping") => json!({}),
                    Some("tools/list") => json!({"tools":[]}),
                    _ => {
                        response["error"] = json!({"code":-32601,"message":"Method not found"});
                        println!("{response}");
                        continue;
                    }
                };
                println!("{response}");
            }
        }
        _ => return Err("expected cli, hook or mcp".into()),
    }
    Ok(())
}
