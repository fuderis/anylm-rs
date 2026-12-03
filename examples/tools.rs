use anylm::{Chunk, Completions, Messages, Tool, api::Schema};

/// The weather tool data
#[allow(dead_code)]
#[derive(Debug, serde::Deserialize)]
struct LocationData {
    location: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    // create dialog:
    let mut messages = Messages::new()
        .system("You are a helpful assistant.")
        .user("What's the weather like in London?");

    // configure the model once, reuse it for every request:
    let lm = Completions::openai()
        .base_url("https://routerai.ru/api")
        .read_key("ROUTERAI_API_KEY")?
        .model("qwen/qwen3-coder-plus")
        .tool(
            Tool::new("weather", "Search weather by location")
                .required_property("location", Schema::string("The location")),
        );

    // 1. the model decides to call the tool:
    let mut response = lm.send(&mut messages).await?;
    let mut tool_calls = vec![];

    while let Some(chunk) = response.next().await {
        match chunk? {
            Chunk::Text(text) => eprint!("{text}"),
            Chunk::Tool(call) => tool_calls.push(call),
        }
    }

    // 2. run the tools & put the results into the dialog:
    for call in &tool_calls {
        if call.func.name == "weather" {
            let results = get_weather(&call.parse_args()?);
            println!("{results}");

            messages.add_tool(call.id.clone(), results);
        }
    }

    // 3. the model answers using the tool results:
    if !tool_calls.is_empty() {
        let mut response = lm.send(&mut messages).await?;

        while let Some(chunk) = response.next().await {
            if let Chunk::Text(text) = chunk? {
                eprint!("{text}");
            }
        }
        println!();
    }

    Ok(())
}

fn get_weather(_loc: &LocationData) -> String {
    "74°F, Cloudy\n• Precipitation: 0%\n• Humidity: 64%\n• Wind: 3.11 mph".to_string()
}
