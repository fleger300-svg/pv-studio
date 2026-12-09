//! The project assistant (copilot v1): answers technical questions from the project's
//! computed values and builds through tools that map onto the model's commands. Pure: the
//! application runs the agent loop (`src-tauri`), executes the tools and sends the requests.
//!
//! Request shape (Messages API, manual tool loop): tools and system prompt are frozen and
//! cached (top-level `cache_control`); the full assistant `content` of every response
//! (thinking blocks included) is appended back unchanged; tool results go back in one user
//! message. Forced tool choice is not used (refused by the model); the system prompt tells
//! the model when to call which tool.

use pv_model::command::keys;
use pv_model::CommandError;
use serde::Serialize;
use serde_json::{json, Value};
use specta::Type;

use crate::datasheet::{ApiCall, API_VERSION, BETA_FALLBACK, MODEL};

/// Turns of tool calls one question may take before the loop stops.
pub const MAX_TOOL_ROUNDS: usize = 12;

/// Price of the model [USD per million tokens]: input, output, cache read, cache write.
pub const PRICE_INPUT: f64 = 4.0;
pub const PRICE_OUTPUT: f64 = 20.0;
pub const PRICE_CACHE_READ: f64 = 0.20;
pub const PRICE_CACHE_WRITE: f64 = 5.0;

const SYSTEM: &str = "You are the assistant of PV Studio, a Swiss photovoltaic design tool \
(buildings and roofs, module layout, mounting systems with SIA 261 statics and ballast, bill of \
materials, inverters and strings, yield simulation). You help a professional installer.

Rules:
- Answer in the user's language (given with each question), briefly and precisely, with units.
- Every figure about the project comes from a tool result. Never invent or estimate a project \
value: call the tool that computes it (get_project, get_statics, get_bill_of_materials, \
check_wiring, get_project_health, simulate_yield). If no tool gives it, say so.
- General technical knowledge (standards, good practice) is fine, flagged as general.
- Questions about a component (module, inverter, mounting system): read its datasheet values \
with get_component rather than answering from general knowledge.
- To change the project, use the building tools (create_building, lay_out_face, \
lay_out_east_west, set_mounting_system, add_inverter, auto_string). An east-west ballasted \
field on a flat roof is made with lay_out_east_west and a ballasted system from search_library. \
Each call is one step the user can undo. \
Before a large change (deleting, re-laying out a whole roof) say what you will do in one \
sentence. After building, report what changed with the tools' numbers.
- Ballast of east-west / ballasted systems is computed by the statics: read it with get_statics.
- Prices are never sent to you; do not guess them.
- Coordinates: buildings are placed in metres on the site plan (x east, y north).";

fn string_prop(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn number_prop(description: &str) -> Value {
    json!({ "type": "number", "description": description })
}

/// Tool definitions (order fixed: part of the cached prefix).
#[must_use]
pub fn tools() -> Value {
    let empty = json!({ "type": "object", "properties": {}, "additionalProperties": false });
    json!([
        {
            "name": "get_project",
            "description": "Summary of the open project: location and weather, buildings, roof faces (name, tilt, azimuth, covering), fields (module, mounting system, module count, kWp), inverters. Call first when you need project facts.",
            "input_schema": empty
        },
        {
            "name": "get_statics",
            "description": "Statics results per field (SIA 261/260): status, maximum utilisation, fixation spacing per wind zone, ballast blocks for ballasted systems, and errors (missing site data…).",
            "input_schema": empty
        },
        {
            "name": "get_bill_of_materials",
            "description": "Bill of materials of the project (article number, label, quantity, packs) without prices.",
            "input_schema": empty
        },
        {
            "name": "check_wiring",
            "description": "Electrical checks of inverters and strings (voltages at design temperatures, MPP range, currents, DC/AC ratio) with every finding.",
            "input_schema": empty
        },
        {
            "name": "get_project_health",
            "description": "What is missing or wrong in the project, step by step (building and site, roof, layout, connection, consumption): each finding with its level (todo, warning, error) and i18n key with parameters. Call it for « what is left to do? » or « is the project complete? ».",
            "input_schema": empty
        },
        {
            "name": "simulate_yield",
            "description": "Hourly yield simulation over the project's typical weather year: annual AC energy, specific yield, performance ratio, monthly energy, loss balance.",
            "input_schema": empty
        },
        {
            "name": "get_component",
            "description": "Datasheet values of one component (module, inverter, mounting system, part…) by id: dimensions, electrical values, temperature coefficients, limits, statics data of mounting systems. The project's frozen copy if the project uses it, else the library's. Use it to answer questions about a component instead of general knowledge.",
            "input_schema": {
                "type": "object",
                "properties": { "id": string_prop("Component id from search_library or get_project") },
                "required": ["id"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "search_library",
            "description": "Search the component library (modules, inverters, mounting systems, batteries…). Returns ids to pass to other tools.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "family": { "type": "string", "enum": ["module", "inverter", "optimizer", "battery", "mountingSystem", "mountingPart", "equipment"] },
                    "text": string_prop("Words to match in manufacturer, model or label")
                },
                "required": ["family", "text"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "create_building",
            "description": "Creates a rectangular building with a generated roof. The roof faces get names from the building name; lay them out with lay_out_face.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "name": string_prop("Building name"),
                    "length_m": number_prop("Length of the long side [m]"),
                    "width_m": number_prop("Width [m]"),
                    "eave_height_m": number_prop("Eave height above ground [m]"),
                    "roof": { "type": "string", "enum": ["gable", "hipped", "monopitch", "flat"] },
                    "pitch_deg": number_prop("Roof pitch [°] (0 for flat)"),
                    "long_side_azimuth_deg": number_prop("Direction the long side runs to [°, 90 = east-west ridge]"),
                    "x_m": number_prop("Position of the building centre on the site plan, east [m]"),
                    "y_m": number_prop("Position of the building centre on the site plan, north [m]")
                },
                "required": ["name", "length_m", "width_m", "eave_height_m", "roof", "pitch_deg", "long_side_azimuth_deg", "x_m", "y_m"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "lay_out_face",
            "description": "Lays out modules on a roof face (automatic layout with the default module and mounting system, setbacks and joints). Returns the module count.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "face_name": string_prop("Roof face name as given by get_project"),
                    "orientation": { "type": "string", "enum": ["portrait", "landscape"] }
                },
                "required": ["face_name", "orientation"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "lay_out_east_west",
            "description": "Turns a (flat) roof face into one east-west ballasted field with the given ballasted mounting system (e.g. K2 D-Dome): the face's existing fields are replaced, modules face east and west in pairs at the system's tilt, ballast is then computed by the statics. Returns the number of pairs and modules.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "face_name": string_prop("Roof face name as given by get_project"),
                    "mounting_id": string_prop("Ballasted east-west mounting system id from search_library")
                },
                "required": ["face_name", "mounting_id"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "set_mounting_system",
            "description": "Sets the mounting system (library id) of the fields of a roof face and lays the face out again.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "face_name": string_prop("Roof face name"),
                    "mounting_id": string_prop("Mounting system id from search_library")
                },
                "required": ["face_name", "mounting_id"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "add_inverter",
            "description": "Adds an inverter (library id) to the project.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "inverter_id": string_prop("Inverter id from search_library"),
                    "count": { "type": "integer", "description": "How many of this inverter (1–20)" }
                },
                "required": ["inverter_id", "count"],
                "additionalProperties": false
            },
            "strict": true
        },
        {
            "name": "auto_string",
            "description": "Builds the strings automatically on the project's inverters (locked strings kept), then returns the electrical checks.",
            "input_schema": empty
        }
    ])
}

/// Which model answers: Claude through the Anthropic API (the user's key, billed per token),
/// a model run on the user's computer by Ollama (free), or a model of the user's Ollama Cloud
/// plan (their Ollama key, flat subscription).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Engine {
    Anthropic,
    /// `model`: an Ollama model name, e.g. `qwen3:8b`.
    Local {
        model: String,
    },
    /// `model`: an Ollama Cloud model name, e.g. `gpt-oss:120b`.
    OllamaCloud {
        model: String,
    },
}

impl Engine {
    /// Whether answers are billed per token (Claude); local is free, the cloud plan is flat.
    #[must_use]
    pub fn is_billed(&self) -> bool {
        matches!(self, Engine::Anthropic)
    }

    /// Path of the endpoint, after the server's base URL.
    #[must_use]
    pub fn path(&self) -> &'static str {
        match self {
            Engine::Anthropic => "/v1/messages",
            // Ollama's own chat API: unlike its Messages-compatible one, it takes the context
            // length and can turn the model's thinking off.
            Engine::Local { .. } | Engine::OllamaCloud { .. } => "/api/chat",
        }
    }
}

/// Context length asked of a local model [tokens]: the system prompt and tools alone take
/// about 4000, Ollama's default.
pub const LOCAL_CONTEXT_TOKENS: u32 = 16_384;

/// One request of the loop for `engine`. A local model gets the same system prompt, tools
/// and conversation, in Ollama's chat format, without thinking (minutes on a CPU).
#[must_use]
pub fn build_turn_for(messages: &[Value], engine: &Engine) -> ApiCall {
    match engine {
        Engine::Anthropic => build_turn(messages),
        Engine::Local { model } => ApiCall {
            headers: Vec::new(),
            body: json!({
                "model": model,
                "stream": false,
                "think": false,
                "keep_alive": "30m",
                "options": { "num_ctx": LOCAL_CONTEXT_TOKENS, "num_predict": 8000 },
                "tools": local_tools(),
                // `/no_think`: Qwen 3 ignores `think: false` on tool turns; other models
                // ignore the tag.
                "messages": local_messages(messages, &format!("{SYSTEM}\n/no_think")),
            }),
        },
        // Ollama's servers pick the context and thinking of each model.
        Engine::OllamaCloud { model } => ApiCall {
            headers: Vec::new(),
            body: json!({
                "model": model,
                "stream": false,
                "tools": local_tools(),
                "messages": local_messages(messages, SYSTEM),
            }),
        },
    }
}

fn local_tools() -> Value {
    let tools = tools();
    Value::Array(
        tools
            .as_array()
            .map(|ts| {
                ts.iter()
                    .map(|t| {
                        json!({
                            "type": "function",
                            "function": {
                                "name": t["name"],
                                "description": t["description"],
                                "parameters": t["input_schema"],
                            }
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// The conversation (Messages API form) in Ollama's chat form.
fn local_messages(messages: &[Value], system: &str) -> Vec<Value> {
    let mut out = vec![json!({ "role": "system", "content": system })];
    let mut names = std::collections::HashMap::new();
    for m in messages {
        let blocks = m["content"].as_array().cloned().unwrap_or_default();
        let text: Vec<&str> = blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        if m["role"] == "assistant" {
            let calls: Vec<Value> = blocks
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .map(|b| {
                    names.insert(
                        b["id"].as_str().unwrap_or_default().to_owned(),
                        b["name"].clone(),
                    );
                    json!({ "function": { "name": b["name"], "arguments": b["input"] } })
                })
                .collect();
            let mut msg = json!({ "role": "assistant", "content": text.join("
") });
            if !calls.is_empty() {
                msg["tool_calls"] = Value::Array(calls);
            }
            out.push(msg);
        } else {
            for b in blocks.iter().filter(|b| b["type"] == "tool_result") {
                let name = names
                    .get(b["tool_use_id"].as_str().unwrap_or_default())
                    .cloned()
                    .unwrap_or(Value::Null);
                out.push(json!({ "role": "tool", "tool_name": name, "content": b["content"] }));
            }
            if !text.is_empty() {
                out.push(json!({ "role": "user", "content": text.join("
") }));
            }
        }
    }
    out
}

/// Parses one response of `engine`; a local one is turned into the Messages API form, so the
/// conversation stays in one form whichever engine answered.
///
/// # Errors
/// As [`parse_turn`].
pub fn parse_turn_for(engine: &Engine, status: u16, body: &str) -> Result<Turn, CommandError> {
    if *engine == Engine::Anthropic {
        return parse_turn(status, body);
    }
    if status != 200 {
        return Err(CommandError::new(keys::COPILOT_HTTP).with_number("status", f64::from(status)));
    }
    let v: Value = serde_json::from_str(body)
        .map_err(|e| CommandError::new(keys::COPILOT_INVALID).with_text("detail", e.to_string()))?;
    if v["done_reason"] == "length" {
        return Err(CommandError::new(keys::COPILOT_TRUNCATED));
    }
    let m = &v["message"];
    let raw = m["content"].as_str().unwrap_or_default();
    // Reasoning some models still write in the answer, closed by `</think>`.
    let text = raw
        .rfind("</think>")
        .map_or(raw, |i| &raw[i + "</think>".len()..])
        .trim()
        .to_owned();
    let tool_calls: Vec<ToolCall> = m["tool_calls"]
        .as_array()
        .map(|cs| {
            cs.iter()
                .enumerate()
                .map(|(i, c)| ToolCall {
                    id: format!("local_{i}_{}", v["created_at"].as_str().unwrap_or_default()),
                    name: c["function"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    input: match &c["function"]["arguments"] {
                        // Some models send the arguments as a JSON string.
                        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
                        a => a.clone(),
                    },
                })
                .collect()
        })
        .unwrap_or_default();
    let mut content = Vec::new();
    if !text.is_empty() {
        content.push(json!({ "type": "text", "text": text }));
    }
    for c in &tool_calls {
        content.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": c.input }));
    }
    let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
    Ok(Turn {
        message: json!({ "role": "assistant", "content": content }),
        stop_reason: if tool_calls.is_empty() {
            "end_turn"
        } else {
            "tool_use"
        }
        .to_owned(),
        text,
        tool_calls,
        usage: Usage {
            input_tokens: n("prompt_eval_count"),
            output_tokens: n("eval_count"),
            ..Usage::default()
        },
    })
}

/// One request of the loop. `messages` is the whole conversation so far (user, assistant
/// contents as returned, tool results).
#[must_use]
pub fn build_turn(messages: &[Value]) -> ApiCall {
    let body = json!({
        "model": MODEL,
        "max_tokens": 16000,
        // Chat and tool orchestration: medium depth is enough and faster.
        "output_config": { "effort": "medium" },
        "fallbacks": "default",
        "cache_control": { "type": "ephemeral" },
        "system": SYSTEM,
        "tools": tools(),
        "messages": messages,
    });
    ApiCall {
        headers: vec![
            ("anthropic-version", API_VERSION),
            ("anthropic-beta", BETA_FALLBACK),
        ],
        body,
    }
}

/// The user's question, with the language to answer in.
#[must_use]
pub fn user_message(text: &str, language: &str) -> Value {
    json!({
        "role": "user",
        "content": [{ "type": "text", "text": format!("[language: {language}]\n{text}") }]
    })
}

/// Token usage of one response.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub cache_read_tokens: f64,
    pub cache_write_tokens: f64,
}

impl Usage {
    /// Cost in USD at the model's list prices.
    #[must_use]
    pub fn cost_usd(&self) -> f64 {
        (self.input_tokens * PRICE_INPUT
            + self.output_tokens * PRICE_OUTPUT
            + self.cache_read_tokens * PRICE_CACHE_READ
            + self.cache_write_tokens * PRICE_CACHE_WRITE)
            / 1e6
    }

    pub fn add(&mut self, o: &Usage) {
        self.input_tokens += o.input_tokens;
        self.output_tokens += o.output_tokens;
        self.cache_read_tokens += o.cache_read_tokens;
        self.cache_write_tokens += o.cache_write_tokens;
    }
}

/// A tool call of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// One response of the model.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// The assistant message to append, content unchanged.
    pub message: Value,
    pub stop_reason: String,
    /// Visible text of the response.
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Usage,
}

/// Parses one Messages API response.
///
/// # Errors
/// The datasheet extraction's errors: HTTP status, refusal, truncation.
pub fn parse_turn(status: u16, body: &str) -> Result<Turn, CommandError> {
    if status != 200 {
        return Err(CommandError::new(keys::COPILOT_HTTP).with_number("status", f64::from(status)));
    }
    let v: Value = serde_json::from_str(body)
        .map_err(|e| CommandError::new(keys::COPILOT_INVALID).with_text("detail", e.to_string()))?;
    let stop_reason = v["stop_reason"].as_str().unwrap_or_default().to_owned();
    if stop_reason == "refusal" {
        return Err(CommandError::new(keys::COPILOT_REFUSED));
    }
    if stop_reason == "max_tokens" {
        return Err(CommandError::new(keys::COPILOT_TRUNCATED));
    }
    let content = v["content"].as_array().cloned().unwrap_or_default();
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for block in &content {
        match block["type"].as_str() {
            Some("text") => {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(block["text"].as_str().unwrap_or_default());
            }
            Some("tool_use") => tool_calls.push(ToolCall {
                id: block["id"].as_str().unwrap_or_default().to_owned(),
                name: block["name"].as_str().unwrap_or_default().to_owned(),
                input: block["input"].clone(),
            }),
            _ => {}
        }
    }
    let u = &v["usage"];
    let n = |k: &str| u[k].as_f64().unwrap_or(0.0);
    Ok(Turn {
        message: json!({ "role": "assistant", "content": content }),
        stop_reason,
        text,
        tool_calls,
        usage: Usage {
            input_tokens: n("input_tokens"),
            output_tokens: n("output_tokens"),
            cache_read_tokens: n("cache_read_input_tokens"),
            cache_write_tokens: n("cache_creation_input_tokens"),
        },
    })
}

/// The user message carrying the results of every tool call of a turn.
#[must_use]
pub fn tool_results(results: &[(String, Value, bool)]) -> Value {
    let blocks: Vec<Value> = results
        .iter()
        .map(|(id, content, is_error)| {
            json!({
                "type": "tool_result",
                "tool_use_id": id,
                "content": content.to_string(),
                "is_error": is_error,
            })
        })
        .collect();
    json!({ "role": "user", "content": blocks })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_is_cached_and_never_forces_a_tool() {
        let call = build_turn(&[user_message("Combien de modules ?", "fr")]);
        let b = &call.body;
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["cache_control"]["type"], "ephemeral");
        assert!(b.get("tool_choice").is_none());
        assert!(b.get("thinking").is_none());
        let names: Vec<&str> = b["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"create_building") && names.contains(&"get_statics"));
        assert!(names.contains(&"lay_out_east_west") && names.contains(&"get_component"));
        // Strict tools must close their schema.
        for t in b["tools"].as_array().unwrap() {
            if t["strict"] == true {
                assert_eq!(
                    t["input_schema"]["additionalProperties"], false,
                    "{}",
                    t["name"]
                );
            }
        }
        assert!(b["system"].as_str().unwrap().contains("Never invent"));
    }

    #[test]
    fn local_engine_uses_ollama_chat_with_a_large_context() {
        let engine = Engine::Local {
            model: "qwen3:8b".into(),
        };
        let call = build_turn_for(&[user_message("Combien ?", "fr")], &engine);
        let b = &call.body;
        assert_eq!(engine.path(), "/api/chat");
        assert_eq!(b["model"], "qwen3:8b");
        assert_eq!(b["think"], false);
        assert_eq!(b["options"]["num_ctx"], LOCAL_CONTEXT_TOKENS);
        for k in ["fallbacks", "output_config", "cache_control", "system"] {
            assert!(b.get(k).is_none(), "{k}");
        }
        assert_eq!(b["messages"][0]["role"], "system");
        assert!(b["messages"][0]["content"]
            .as_str()
            .unwrap()
            .ends_with("/no_think"));
        assert_eq!(
            b["messages"][1]["content"],
            "[language: fr]
Combien ?"
        );
        assert_eq!(
            b["tools"].as_array().unwrap().len(),
            tools().as_array().unwrap().len()
        );
        assert_eq!(b["tools"][0]["type"], "function");
        assert!(!engine.is_billed() && Engine::Anthropic.is_billed());
    }

    #[test]
    fn cloud_engine_uses_the_same_chat_without_local_settings() {
        let engine = Engine::OllamaCloud {
            model: "gpt-oss:120b".into(),
        };
        let call = build_turn_for(&[user_message("Combien ?", "fr")], &engine);
        let b = &call.body;
        assert_eq!(engine.path(), "/api/chat");
        assert!(!engine.is_billed());
        for k in ["options", "think", "keep_alive"] {
            assert!(b.get(k).is_none(), "{k}");
        }
        assert_eq!(b["messages"][0]["content"], SYSTEM);
        let body = r#"{"created_at":"c","message":{"role":"assistant","content":"","thinking":"…","tool_calls":[{"function":{"name":"get_project","arguments":{}}}]},"done_reason":"stop"}"#;
        assert_eq!(
            parse_turn_for(&engine, 200, body).unwrap().tool_calls[0].name,
            "get_project"
        );
    }

    #[test]
    fn local_tool_round_trip() {
        let engine = Engine::Local {
            model: "qwen3:4b".into(),
        };
        let body = r#"{"created_at":"t1","message":{"role":"assistant","content":"","tool_calls":[{"function":{"name":"get_project","arguments":{}}}]},"done_reason":"stop","prompt_eval_count":4100,"eval_count":12}"#;
        let t = parse_turn_for(&engine, 200, body).unwrap();
        assert_eq!(t.stop_reason, "tool_use");
        assert_eq!(t.tool_calls[0].name, "get_project");
        let results = tool_results(&[(t.tool_calls[0].id.clone(), json!({"modules": 35}), false)]);
        let call = build_turn_for(
            &[user_message("Combien ?", "fr"), t.message, results],
            &engine,
        );
        let m = call.body["messages"].as_array().unwrap();
        assert_eq!(m[2]["tool_calls"][0]["function"]["name"], "get_project");
        assert_eq!(m[3]["role"], "tool");
        assert_eq!(m[3]["tool_name"], "get_project");
        assert_eq!(m[3]["content"], r#"{"modules":35}"#);
        // A text answer ends the turn; a cut one is an error.
        let done = r#"{"message":{"role":"assistant","content":"Okay, 6 × 168…\n</think>\n\n 35 modules. "},"done_reason":"stop"}"#;
        let t = parse_turn_for(&engine, 200, done).unwrap();
        assert_eq!(
            (t.stop_reason.as_str(), t.text.as_str()),
            ("end_turn", "35 modules.")
        );
        assert!(parse_turn_for(&engine, 200, r#"{"message":{},"done_reason":"length"}"#).is_err());
    }

    #[test]
    fn tool_use_turn_is_parsed_and_kept_whole() {
        let body = r#"{"content":[{"type":"thinking","thinking":"","signature":"s"},{"type":"text","text":"Je regarde."},{"type":"tool_use","id":"tu_1","name":"get_project","input":{}}],"stop_reason":"tool_use","usage":{"input_tokens":100,"output_tokens":50,"cache_read_input_tokens":4000,"cache_creation_input_tokens":0}}"#;
        let t = parse_turn(200, body).unwrap();
        assert_eq!(t.stop_reason, "tool_use");
        assert_eq!(t.tool_calls[0].name, "get_project");
        assert_eq!(
            t.message["content"].as_array().unwrap().len(),
            3,
            "thinking kept"
        );
        // 100 × 4 + 50 × 20 + 4000 × 0.2 = 2200 µ$.
        assert!((t.usage.cost_usd() - 0.0022).abs() < 1e-12);
        let r = tool_results(&[("tu_1".into(), json!({"modules": 35}), false)]);
        assert_eq!(r["content"][0]["tool_use_id"], "tu_1");
        assert_eq!(
            parse_turn(200, r#"{"stop_reason":"refusal","content":[]}"#)
                .unwrap_err()
                .key,
            keys::COPILOT_REFUSED
        );
    }
}
