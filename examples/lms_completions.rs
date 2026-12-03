use anylm::{Chunk, Completions, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    // prepare messages:
    let mut messages = Messages::new().user("Hello, how are you doing?");

    // send request:
    let mut response = Completions::openai()
        .base_url("http://localhost:1234")
        .model("qwen/qwen3-vl-4b")
        .send(&mut messages)
        .await?;

    // read response stream:
    while let Some(chunk) = response.next().await {
        if let Chunk::Text(text) = chunk? {
            eprint!("{text}");
        }
    }
    println!();

    // usage and finish reason are known when the stream is over:
    if let Some(usage) = response.usage() {
        println!("[tokens: {}, finish: {:?}]", usage.total_tokens, response.finish_reason());
    }

    // the answer is already in the dialog:
    println!("messages in context: {}", messages.len());

    Ok(())
}
