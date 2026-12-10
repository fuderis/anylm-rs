use super::{IntoSchema, JsonSchema};
use crate::prelude::*;

/// The tool call function
#[derive(From, Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct ToolCallFunction {
    pub name: String,
    #[serde(rename = "arguments")]
    pub json_str: String,
}

impl ToolCallFunction {
    /// Parses the function arguments
    pub fn parse_args<T: serde::de::DeserializeOwned>(&self) -> Result<T, Error> {
        // a tool without arguments may arrive as an empty string
        let src = match self.json_str.trim() {
            "" => "{}",
            s => s,
        };

        serde_json::from_str(src).map_err(|source| Error::ToolArguments {
            tool: self.name.clone(),
            source: Box::new(source),
        })
    }
}

fn default_tool_kind() -> String {
    "function".to_string()
}

/// The tool call
#[derive(From, Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "default_tool_kind")]
    pub kind: String,
    #[serde(rename = "function")]
    pub func: ToolCallFunction,
}

impl ToolCall {
    /// Returns the arguments as a JSON object (`{}` if they are empty or not an object).
    pub fn arguments_value(&self) -> JsonValue {
        match json::from_str::<JsonValue>(self.func.json_str.trim()) {
            Ok(v) if v.is_object() => v,
            _ => json!({}),
        }
    }

    /// Parses the function arguments
    pub fn parse_args<T: serde::de::DeserializeOwned>(&self) -> Result<T, Error> {
        self.func.parse_args()
    }
}

/// The tool call structure
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<JsonSchema>,
    #[serde(skip_serializing_if = "HashMap::is_empty", default)]
    pub properties: HashMap<String, JsonSchema>,
}

impl Tool {
    /// Creates a new tool.
    pub fn new(name: impl Into<String>, descr: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: match descr.into() {
                s if !s.is_empty() => Some(s),
                _ => None,
            },
            parameters: None,
            properties: HashMap::new(),
        }
    }

    /// Binds parameters schema.
    pub fn schema(mut self, schema: JsonSchema) -> Self {
        self.parameters = Some(schema);
        self
    }

    /// Binds parameters schema from `IntoSchema`.
    pub fn with_schema<T: IntoSchema>(mut self) -> Self {
        self.parameters = Some(T::schema());
        self
    }

    /// Creates a new tool typed from `IntoSchema`.
    pub fn typed<T: IntoSchema>(name: impl Into<String>, descr: impl Into<String>) -> Self {
        Self::new(name, descr).with_schema::<T>()
    }

    /// Adds an argument
    pub fn property(
        mut self,
        name: impl Into<String>,
        mut schema: JsonSchema,
        required: bool,
    ) -> Self {
        schema.optional = Some(!required);
        self.properties.insert(name.into(), schema);
        self
    }

    /// Adds a required argument
    pub fn required_property(self, name: impl Into<String>, schema: JsonSchema) -> Self {
        self.property(name, schema, true)
    }

    /// Adds an optional argument
    pub fn optional_property(self, name: impl Into<String>, schema: JsonSchema) -> Self {
        self.property(name, schema, false)
    }
}

impl Tool {
    /// Converts into `OpenAI` format: {"type": "function", "function": {...}}
    pub fn to_openai_format(&self) -> Result<JsonValue, Error> {
        let tool_json = self.to_json_tool()?;

        Ok(json!({
            "type": "function",
            "function": tool_json
        }))
    }

    /// Converts into `Anthropic` format: replace "parameters" to "input_schema"
    pub fn to_anthropic_format(&self) -> Result<JsonValue, Error> {
        let mut tool_json = self.to_json_tool()?;

        if let Some(obj) = tool_json.as_object_mut() {
            if let Some(params) = obj.remove("parameters") {
                obj.insert("input_schema".to_string(), params);
            }
        }

        Ok(tool_json)
    }

    /// Converts into `Google` format: {"function_declarations": [...]}
    pub fn to_google_format(&self) -> Result<JsonValue, Error> {
        let tool_json = self.to_json_tool()?;

        Ok(json!({
            "function_declarations": [ tool_json ]
        }))
    }
}

impl Tool {
    /// Converts into valid JSON-format
    pub fn to_json_tool(&self) -> Result<JsonValue, Error> {
        // init parameters field (or create new):
        let mut parameters_schema = match &self.parameters {
            Some(custom_schema) => custom_schema.clone(),
            None => JsonSchema::object(""),
        };

        // push properties into parameters:
        for (name, schema) in &self.properties {
            let is_required = !schema.optional.unwrap_or(true);
            parameters_schema = parameters_schema.property(name, schema.clone(), is_required);
        }

        // serializing raw structure:
        let mut v = serde_json::to_value(self)?;

        // converting into correct API format:
        if let Some(obj) = v.as_object_mut() {
            obj.remove("properties");

            let mut params_json = serde_json::to_value(parameters_schema)?;
            JsonSchema::sanitize_json_schema(&mut params_json);

            obj.insert("parameters".to_string(), params_json);
        }

        JsonSchema::sanitize_json_schema(&mut v);
        Ok(v)
    }
}
