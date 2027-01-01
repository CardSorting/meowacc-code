// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub type ParameterSchemaEntry = (&'static str, ParamSchema);
pub type OpenAiToolSchema = Value;

/// Abstract contract for registered tool specifications.
pub trait IToolSpecification {
    fn spec_name(&self) -> &'static str;
    fn is_mutating_tool(&self) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    String,
    Number,
    Integer,
    Boolean,
    Array,
    Object,
}

impl ParamType {
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Number => "number",
            Self::Integer => "integer",
            Self::Boolean => "boolean",
            Self::Array => "array",
            Self::Object => "object",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamSchema {
    pub r#type: ParamType,
    pub required: bool,
    pub description: &'static str,
}

impl ParamSchema {
    pub const fn req(r#type: ParamType, description: &'static str) -> Self {
        Self {
            r#type,
            required: true,
            description,
        }
    }

    pub const fn opt(r#type: ParamType, description: &'static str) -> Self {
        Self {
            r#type,
            required: false,
            description,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SchemaValidationResult {
    pub valid: bool,
    pub errors: Vec<String>,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub is_mutating: bool,
    pub is_core: bool,
    pub parameters: Vec<(&'static str, ParamSchema)>,
}

impl ToolSpec {
    pub fn to_openai_tool(&self) -> Value {
        let mut props = Map::new();
        let mut required = Vec::new();
        for &(pname, ref pschema) in &self.parameters {
            let mut prop = Map::new();
            match pschema.r#type {
                ParamType::Array => {
                    let desc_low = pschema.description.to_ascii_lowercase();
                    let items = if desc_low.contains('{') || desc_low.contains("object") {
                        json!({ "type": "object", "properties": {} })
                    } else if desc_low.contains("[x, y]")
                        || desc_low.contains("coordinate")
                        || desc_low.contains("number")
                    {
                        json!({ "type": "number" })
                    } else {
                        json!({ "type": "string" })
                    };
                    prop.insert("type".to_string(), Value::String("array".to_string()));
                    if !pschema.description.is_empty() {
                        prop.insert("description".to_string(), Value::String(pschema.description.to_string()));
                    }
                    prop.insert("items".to_string(), items);
                }
                ParamType::Object => {
                    prop.insert("type".to_string(), Value::String("object".to_string()));
                    if !pschema.description.is_empty() {
                        prop.insert("description".to_string(), Value::String(pschema.description.to_string()));
                    }
                    prop.insert("properties".to_string(), json!({}));
                }
                _ => {
                    prop.insert("type".to_string(), Value::String(pschema.r#type.as_str().to_string()));
                    if !pschema.description.is_empty() {
                        prop.insert("description".to_string(), Value::String(pschema.description.to_string()));
                    }
                }
            }
            props.insert(pname.to_string(), Value::Object(prop));
            if pschema.required {
                required.push(Value::String(pname.to_string()));
            }
        }
        let mut params = Map::new();
        params.insert("type".to_string(), Value::String("object".to_string()));
        params.insert("properties".to_string(), Value::Object(props));
        if !required.is_empty() {
            params.insert("required".to_string(), Value::Array(required));
        }
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": Value::Object(params)
            }
        })
    }
}
