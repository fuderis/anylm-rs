use anylm::{JsonSchema, Tool};
use serde_json::{Value, json};

fn sample() -> JsonSchema {
    JsonSchema::object("person")
        .required_property("name", JsonSchema::string("name"))
        .optional_property("nick", JsonSchema::string("nickname"))
        .required_property(
            "address",
            JsonSchema::object("address")
                .required_property("city", JsonSchema::string("city"))
                .optional_property("zip", JsonSchema::string("zip")),
        )
        .required_property("tags", JsonSchema::array("tags").items(JsonSchema::string("")))
}

fn required(v: &Value) -> Vec<String> {
    v["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn optional_properties_are_not_required_and_the_flag_does_not_leak() {
    let v = sample().to_json_schema().unwrap();

    assert_eq!(required(&v), ["address", "name", "tags"]);
    assert_eq!(required(&v["properties"]["address"]), ["city"]);
    assert!(!v.to_string().contains("\"optional\""));
}

#[test]
fn optional_flag_inside_array_items_does_not_leak() {
    let schema = JsonSchema::object("")
        .required_property("list", JsonSchema::array("").items(JsonSchema::string("").clone()));
    let mut item = JsonSchema::string("");
    item.optional = Some(true);
    let schema = schema.required_property("list2", JsonSchema::array("").items(item));

    assert!(!schema.to_json_schema().unwrap().to_string().contains("optional"));
}

#[test]
fn explicit_flag_wins_over_the_flag_that_came_with_the_schema() {
    let mut s = JsonSchema::string("");
    s.optional = Some(true);

    let v = JsonSchema::object("")
        .required_property("a", s)
        .to_json_schema()
        .unwrap();
    assert_eq!(required(&v), ["a"]);
}

#[test]
fn variants_become_enum() {
    let v = JsonSchema::string("kind").variant("a").to_json_schema().unwrap();
    assert_eq!(v["enum"], json!(["a"]));
    assert!(v.get("variants").is_none());
}

#[test]
fn openai_compatible_format_forbids_extra_properties_on_every_level() {
    let v = sample().to_openai_format().unwrap();
    let schema = &v["json_schema"]["schema"];

    assert_eq!(v["type"], "json_schema");
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["address"]["additionalProperties"], false);
    // custom servers: optional stays optional
    assert_eq!(required(schema), ["address", "name", "tags"]);
}

#[test]
fn official_openai_strict_mode_makes_everything_required_and_optional_nullable() {
    let v = sample().to_openai_format_for(true).unwrap();
    let schema = &v["json_schema"]["schema"];

    assert_eq!(required(schema), ["address", "name", "nick", "tags"]);
    assert_eq!(schema["properties"]["nick"]["type"], json!(["string", "null"]));
    assert_eq!(schema["properties"]["name"]["type"], "string");
    assert_eq!(required(&schema["properties"]["address"]), ["city", "zip"]);
    assert_eq!(
        schema["properties"]["address"]["properties"]["zip"]["type"],
        json!(["string", "null"])
    );
}

#[test]
fn anthropic_format_forbids_extra_properties_recursively() {
    let v = sample().to_anthropic_format().unwrap();
    let schema = &v["format"]["schema"];

    assert_eq!(v["format"]["type"], "json_schema");
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["address"]["additionalProperties"], false);
}

#[test]
fn google_format_has_no_additional_properties() {
    let mut schema = sample();
    schema.additional_properties = Some(false);

    let v = schema.to_google_format().unwrap();
    assert_eq!(v["response_mime_type"], "application/json");
    assert!(!v["response_schema"].to_string().contains("additionalProperties"));
}

#[test]
fn tool_formats() {
    let tool = Tool::new("weather", "Weather by location")
        .required_property("location", JsonSchema::string("The location"))
        .optional_property("units", JsonSchema::string("Units"));

    let openai = tool.to_openai_format().unwrap();
    assert_eq!(openai["type"], "function");
    assert_eq!(openai["function"]["name"], "weather");
    assert_eq!(required(&openai["function"]["parameters"]), ["location"]);

    let anthropic = tool.to_anthropic_format().unwrap();
    assert!(anthropic.get("parameters").is_none());
    assert_eq!(anthropic["input_schema"]["type"], "object");

    let google = tool.to_google_format().unwrap();
    assert_eq!(google["function_declarations"][0]["name"], "weather");
}

#[test]
fn tool_arguments_parse_with_a_helpful_error() {
    use anylm::{Error, ToolCall, ToolCallFunction};

    #[derive(serde::Deserialize, Debug)]
    struct Args {
        #[allow(dead_code)]
        location: String,
    }

    let call = |args: &str| ToolCall {
        id: "1".into(),
        kind: "function".into(),
        func: ToolCallFunction {
            name: "weather".into(),
            json_str: args.into(),
        },
    };

    let ok: Args = call(r#"{"location":"London"}"#).parse_args().unwrap();
    assert_eq!(ok.location, "London");

    let err = call("{oops").parse_args::<Args>().unwrap_err();
    assert!(matches!(&err, Error::ToolArguments { tool, .. } if tool == "weather"));
    assert!(err.to_string().contains("weather"));

    // empty arguments are treated as `{}`
    let empty: serde_json::Map<String, Value> = call("").parse_args().unwrap();
    assert!(empty.is_empty());
}

#[cfg(feature = "derive")]
mod derive {
    use anylm::{IntoSchema, Schema};
    use serde_json::json;

    /// A skill
    #[derive(Schema)]
    #[allow(dead_code)]
    struct Skill {
        /// Skill name
        name: String,
        #[schema(min = 1, max = 30)]
        years: u32,
        #[schema(variants = ["low", "high"])]
        level: String,
        nick: Option<String>,
        tags: Vec<String>,
    }

    #[test]
    fn derive_builds_the_schema() {
        let v = Skill::schema().to_json_schema().unwrap();

        assert_eq!(v["description"], "A skill");
        assert_eq!(v["properties"]["name"]["description"], "Skill name");
        assert_eq!(v["properties"]["years"]["minimum"], 1.0);
        assert_eq!(v["properties"]["years"]["maximum"], 30.0);
        assert_eq!(v["properties"]["level"]["enum"].as_array().unwrap().len(), 2);
        assert_eq!(v["properties"]["tags"]["items"]["type"], "string");
        assert_eq!(v["required"], json!(["level", "name", "tags", "years"]));
    }
}
