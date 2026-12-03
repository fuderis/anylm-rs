use anylm::{Chunk, Completions, Content, Messages};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    // prepare messages (a missing file is an error, not a panic):
    let mut messages = Messages::new().user(vec![
        Content::image_file("test-image.png", None)?,
        "What's on the picture?".into(),
    ]);

    // send request:
    let mut response = Completions::openai()
        .base_url("http://127.0.0.1:1234")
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

    Ok(())
}
