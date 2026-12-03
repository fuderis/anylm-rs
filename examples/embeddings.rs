use anylm::embeddings::Embeddings;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    // 1. Indexing: Save user music preferences into the vector database
    let doc_vector = Embeddings::openai()
        .base_url("https://routerai.ru/api")
        .read_key("ROUTERAI_API_KEY")?
        .model("perplexity/pplx-embed-v1-0.6b")
        .input("Loves classical piano music by Ludovico Einaudi.")
        .document() // storage optimization
        .send()
        .await?;

    println!(
        "Document vector generated (dims: {})",
        doc_vector.data[0].embedding.len()
    );

    // 2. Retrieval: Search context when user requests music playback
    let query_vector = Embeddings::openai()
        .base_url("https://routerai.ru/api")
        .read_key("ROUTERAI_API_KEY")?
        .model("perplexity/pplx-embed-v1-0.6b")
        .input("Play my lovely music!")
        .query() // search optimization
        .send()
        .await?;

    println!(
        "Query vector generated (dims: {})",
        query_vector.data[0].embedding.len()
    );

    Ok(())
}
