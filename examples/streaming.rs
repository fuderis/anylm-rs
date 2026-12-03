use anylm::{Chunk, Completions, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // prepare messages
    let mut messages = Messages::new().user("Hello, how are you doing?");

    // send request & collect the whole response
    let mut stream = Completions::openai()
        .base_url("https://routerai.ru/api")
        .read_key("ROUTERAI_API_KEY")?
        .model("qwen/qwen3-coder-next")
        .send(&mut messages)
        .await?;

    while let Some(chunk) = stream.next().await {
        match chunk? {
            Chunk::Text(text) => print!("{text}"),
            _ => {}
        }
    }
    println!();

    Ok(())
}
