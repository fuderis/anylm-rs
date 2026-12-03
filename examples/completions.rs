use anylm::{Completions, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // prepare messages
    let mut messages = Messages::new().user("Hello, how are you doing?");

    // send request & collect the whole response
    let response = Completions::openai()
        .base_url("https://routerai.ru/api")
        .read_key("ROUTERAI_API_KEY")?
        .model("qwen/qwen3-coder-next")
        .complete(&mut messages)
        .await?;

    println!("{}", response.text);
    println!("finish reason: {:?}", response.finish_reason);

    Ok(())
}
