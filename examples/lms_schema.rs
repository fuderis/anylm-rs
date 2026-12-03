use anylm::{Completions, Messages, api::Schema};

/// The person structure
#[allow(dead_code)]
#[derive(Debug, serde::Deserialize)]
struct Person {
    first_name: String,
    last_name: Option<String>,
    age: u8,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Sync + Send>> {
    // prepare messages:
    let mut messages = Messages::new().user("John Smith, 30 years old");

    // send request:
    let response = Completions::openai()
        .base_url("http://127.0.0.1:1234")
        .model("qwen/qwen2.5-vl-7b")
        .schema(
            Schema::object("The user structure")
                .required_property("first_name", Schema::string("The user first name"))
                .optional_property("last_name", Schema::string("The user last name"))
                .required_property("age", Schema::integer("The user age")),
        )
        .complete(&mut messages)
        .await?;

    // parse response as JSON:
    let person: Person = serde_json::from_str(&response.text)?;
    println!("{person:#?}");

    Ok(())
}
